use anyhow::{bail, ensure, Context, Result};
use protocol::FileOffer;
use serde::{Deserialize, Serialize};
use std::{
    io,
    net::SocketAddr,
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::{
    fs::{self, File, OpenOptions},
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::{mpsc, oneshot},
    time::timeout,
};
use uuid::Uuid;

pub const DEFAULT_PORT: u16 = 45_454;
pub const CHUNK_SIZE: usize = 256 * 1024;
const MAX_HEADER_SIZE: u32 = 64 * 1024;
const MAX_FILE_SIZE: u64 = 100 * 1024 * 1024 * 1024;
const APPROVAL_TIMEOUT: Duration = Duration::from_secs(120);
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(15);
const TRANSFER_IDLE_TIMEOUT: Duration = Duration::from_secs(45);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransferDirection {
    Sending,
    Receiving,
}

pub struct IncomingTransferOffer {
    pub offer: FileOffer,
    pub decision: oneshot::Sender<bool>,
}

pub enum TransferEvent {
    ListenerStarted {
        address: SocketAddr,
    },
    IncomingOffer(IncomingTransferOffer),
    Progress {
        transfer_id: Uuid,
        file_name: String,
        transferred: u64,
        total: u64,
        direction: TransferDirection,
    },
    Completed {
        transfer_id: Uuid,
        file_name: String,
        path: PathBuf,
        direction: TransferDirection,
    },
    Failed {
        message: String,
    },
}

pub type EventSender = mpsc::UnboundedSender<TransferEvent>;

#[derive(Serialize, Deserialize)]
struct OfferEnvelope {
    offer: FileOffer,
    auth_tag: String,
}

pub fn generate_pairing_code() -> String {
    Uuid::new_v4().simple().to_string()
}

fn normalize_pairing_code(code: &str) -> Result<String> {
    let parsed = Uuid::parse_str(code.trim()).context("código de emparelhamento inválido")?;
    Ok(parsed.simple().to_string())
}

fn validate_file_name(name: &str) -> Result<()> {
    ensure!(!name.is_empty(), "nome de ficheiro vazio");
    ensure!(name.len() <= 240, "nome de ficheiro demasiado longo");
    ensure!(name != "." && name != "..", "nome de ficheiro inválido");
    ensure!(
        !name.contains('/') && !name.contains('\\'),
        "o nome não pode conter caminhos"
    );
    ensure!(
        !name
            .chars()
            .any(|ch| ch.is_control() || "<>:|?*".contains(ch)),
        "o nome contém caracteres não permitidos"
    );
    ensure!(
        !name.ends_with('.') && !name.ends_with(' '),
        "o nome não pode terminar com ponto ou espaço"
    );

    let stem = Path::new(name)
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or(name)
        .to_ascii_uppercase();
    let reserved = ["CON", "PRN", "AUX", "NUL"];
    let numbered_reserved = (1..=9).any(|n| stem == format!("COM{n}") || stem == format!("LPT{n}"));
    ensure!(
        !reserved.contains(&stem.as_str()) && !numbered_reserved,
        "nome reservado pelo sistema operativo"
    );
    Ok(())
}

fn validate_offer(offer: &FileOffer) -> Result<()> {
    validate_file_name(&offer.file_name)?;
    ensure!(
        offer.file_size <= MAX_FILE_SIZE,
        "ficheiro excede o limite de 100 GiB"
    );
    ensure!(
        offer.chunk_size == CHUNK_SIZE as u32,
        "tamanho de bloco não suportado"
    );
    ensure!(
        offer.blake3_hex.len() == 64 && offer.blake3_hex.chars().all(|ch| ch.is_ascii_hexdigit()),
        "hash BLAKE3 inválido"
    );
    Ok(())
}

pub async fn send_file(
    address: SocketAddr,
    source: impl AsRef<Path>,
    pairing_code: &str,
    events: EventSender,
) -> Result<Uuid> {
    let result = send_file_inner(address, source.as_ref(), pairing_code, &events).await;
    if let Err(error) = &result {
        let _ = events.send(TransferEvent::Failed {
            message: format!("Envio falhou: {error:#}"),
        });
    }
    result
}

async fn send_file_inner(
    address: SocketAddr,
    source: &Path,
    pairing_code: &str,
    events: &EventSender,
) -> Result<Uuid> {
    let code = normalize_pairing_code(pairing_code)?;
    let metadata = fs::metadata(source)
        .await
        .context("não foi possível ler o ficheiro")?;
    ensure!(
        metadata.is_file(),
        "o caminho seleccionado não é um ficheiro"
    );
    ensure!(
        metadata.len() <= MAX_FILE_SIZE,
        "ficheiro excede o limite de 100 GiB"
    );

    let file_name = source
        .file_name()
        .and_then(|value| value.to_str())
        .context("nome de ficheiro não suportado")?
        .to_owned();
    validate_file_name(&file_name)?;

    let hash_path = source.to_path_buf();
    let digest = tokio::task::spawn_blocking(move || chunk_manager::hash_file(hash_path))
        .await
        .context("a tarefa de hash terminou inesperadamente")?
        .context("não foi possível calcular BLAKE3")?;
    let transfer_id = Uuid::new_v4();
    let offer = FileOffer {
        transfer_id,
        file_name: file_name.clone(),
        file_size: metadata.len(),
        chunk_size: CHUNK_SIZE as u32,
        blake3_hex: digest,
    };
    let key = crypto_engine::derive_transfer_key(&code, &transfer_id);
    let offer_bytes = serde_json::to_vec(&offer)?;
    let auth_tag = crypto_engine::authenticate_payload(&key, &offer_bytes);
    let envelope = serde_json::to_vec(&OfferEnvelope {
        offer: offer.clone(),
        auth_tag,
    })?;
    ensure!(
        envelope.len() <= MAX_HEADER_SIZE as usize,
        "cabeçalho demasiado grande"
    );

    let mut stream = TcpStream::connect(address)
        .await
        .with_context(|| format!("não foi possível ligar a {address}"))?;
    stream.write_u32(envelope.len() as u32).await?;
    stream.write_all(&envelope).await?;

    match stream
        .read_u8()
        .await
        .context("o receptor encerrou a ligação")?
    {
        1 => {}
        _ => bail!("pedido rejeitado ou código de emparelhamento incorrecto"),
    }

    let mut file = File::open(source)
        .await
        .context("não foi possível abrir o ficheiro")?;
    let mut buffer = vec![0_u8; CHUNK_SIZE];
    let mut transferred = 0_u64;
    let mut chunk_index = 0_u64;

    while transferred < offer.file_size {
        let remaining = (offer.file_size - transferred) as usize;
        let read_limit = remaining.min(buffer.len());
        file.read_exact(&mut buffer[..read_limit])
            .await
            .context("o ficheiro foi alterado durante a transferência")?;
        let count = read_limit;

        let encrypted =
            crypto_engine::encrypt_chunk(&key, &transfer_id, chunk_index, &buffer[..count])?;
        stream.write_all(&encrypted).await?;
        transferred += count as u64;
        chunk_index += 1;
        let _ = events.send(TransferEvent::Progress {
            transfer_id,
            file_name: file_name.clone(),
            transferred,
            total: offer.file_size,
            direction: TransferDirection::Sending,
        });
    }

    let mut extra = [0_u8; 1];
    ensure!(
        file.read(&mut extra).await? == 0,
        "o ficheiro cresceu durante a transferência; tente novamente"
    );
    stream.flush().await?;

    match stream
        .read_u8()
        .await
        .context("não foi possível confirmar a recepção")?
    {
        1 => {
            let _ = events.send(TransferEvent::Completed {
                transfer_id,
                file_name,
                path: source.to_path_buf(),
                direction: TransferDirection::Sending,
            });
            Ok(transfer_id)
        }
        _ => bail!("o receptor não validou o ficheiro recebido"),
    }
}

pub async fn serve(
    listener: TcpListener,
    destination_dir: PathBuf,
    pairing_code: String,
    events: EventSender,
) -> Result<()> {
    let pairing_code = normalize_pairing_code(&pairing_code)?;
    fs::create_dir_all(&destination_dir)
        .await
        .context("não foi possível criar a pasta de recepção")?;
    let address = listener.local_addr()?;
    let _ = events.send(TransferEvent::ListenerStarted { address });

    loop {
        let (stream, peer) = listener.accept().await?;
        if let Err(error) = receive_one(stream, &destination_dir, &pairing_code, &events).await {
            let _ = events.send(TransferEvent::Failed {
                message: format!("Ligação de {peer} terminada: {error:#}"),
            });
        }
    }
}

async fn receive_one(
    mut stream: TcpStream,
    destination_dir: &Path,
    pairing_code: &str,
    events: &EventSender,
) -> Result<()> {
    let header_len = timeout(HANDSHAKE_TIMEOUT, stream.read_u32())
        .await
        .context("tempo limite à espera do cabeçalho")?
        .context("cabeçalho não recebido")?;
    ensure!(
        header_len > 0 && header_len <= MAX_HEADER_SIZE,
        "tamanho de cabeçalho inválido"
    );
    let mut header = vec![0_u8; header_len as usize];
    timeout(HANDSHAKE_TIMEOUT, stream.read_exact(&mut header))
        .await
        .context("tempo limite ao receber a oferta")??;

    let envelope: OfferEnvelope = serde_json::from_slice(&header).context("oferta inválida")?;
    validate_offer(&envelope.offer)?;
    let offer_bytes = serde_json::to_vec(&envelope.offer)?;
    let key = crypto_engine::derive_transfer_key(pairing_code, &envelope.offer.transfer_id);

    if !crypto_engine::verify_payload(&key, &offer_bytes, &envelope.auth_tag) {
        stream.write_u8(0).await?;
        bail!("código de emparelhamento incorrecto ou oferta adulterada");
    }

    let (decision_tx, decision_rx) = oneshot::channel();
    events
        .send(TransferEvent::IncomingOffer(IncomingTransferOffer {
            offer: envelope.offer.clone(),
            decision: decision_tx,
        }))
        .map_err(|_| anyhow::anyhow!("a interface deixou de receber pedidos"))?;

    let accepted = timeout(APPROVAL_TIMEOUT, decision_rx)
        .await
        .unwrap_or(Ok(false))
        .unwrap_or(false);

    if !accepted {
        stream.write_u8(0).await?;
        return Ok(());
    }
    stream.write_u8(1).await?;

    let part_path = destination_dir.join(format!(
        ".nexora-{}.part",
        envelope.offer.transfer_id.simple()
    ));
    let receive_result =
        receive_chunks(&mut stream, &part_path, &envelope.offer, &key, events).await;

    let received_hash = match receive_result {
        Ok(hash) => hash,
        Err(error) => {
            let _ = fs::remove_file(&part_path).await;
            let _ = stream.write_u8(0).await;
            return Err(error);
        }
    };

    if received_hash != envelope.offer.blake3_hex {
        let _ = fs::remove_file(&part_path).await;
        stream.write_u8(0).await?;
        bail!("a verificação BLAKE3 falhou; o ficheiro foi descartado");
    }

    let (final_path, mut final_file) =
        create_unique_destination(destination_dir, &envelope.offer.file_name).await?;
    let copy_result = async {
        let mut temporary_file = File::open(&part_path).await?;
        tokio::io::copy(&mut temporary_file, &mut final_file).await?;
        final_file.flush().await?;
        Ok::<(), io::Error>(())
    }
    .await;

    if let Err(error) = copy_result {
        let _ = fs::remove_file(&final_path).await;
        let _ = fs::remove_file(&part_path).await;
        let _ = stream.write_u8(0).await;
        return Err(error).context("não foi possível finalizar o ficheiro");
    }

    fs::remove_file(&part_path).await?;
    stream.write_u8(1).await?;
    let _ = events.send(TransferEvent::Completed {
        transfer_id: envelope.offer.transfer_id,
        file_name: envelope.offer.file_name,
        path: final_path,
        direction: TransferDirection::Receiving,
    });
    Ok(())
}

async fn receive_chunks(
    stream: &mut TcpStream,
    part_path: &Path,
    offer: &FileOffer,
    key: &[u8; 32],
    events: &EventSender,
) -> Result<String> {
    let mut output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(part_path)
        .await
        .context("não foi possível criar o ficheiro temporário")?;
    let mut remaining = offer.file_size;
    let mut transferred = 0_u64;
    let mut index = 0_u64;
    let mut hasher = blake3::Hasher::new();

    while remaining > 0 {
        let plain_len = remaining.min(CHUNK_SIZE as u64) as usize;
        let cipher_len = plain_len + 16;
        let mut ciphertext = vec![0_u8; cipher_len];
        timeout(TRANSFER_IDLE_TIMEOUT, stream.read_exact(&mut ciphertext))
            .await
            .context("a transferência ficou inactiva durante demasiado tempo")?
            .context("ligação interrompida durante a recepção")?;

        let plaintext = crypto_engine::decrypt_chunk(key, &offer.transfer_id, index, &ciphertext)
            .context("bloco não autenticado; possível adulteração")?;
        ensure!(plaintext.len() == plain_len, "tamanho de bloco inesperado");
        output.write_all(&plaintext).await?;
        hasher.update(&plaintext);

        transferred += plaintext.len() as u64;
        remaining -= plaintext.len() as u64;
        index += 1;
        let _ = events.send(TransferEvent::Progress {
            transfer_id: offer.transfer_id,
            file_name: offer.file_name.clone(),
            transferred,
            total: offer.file_size,
            direction: TransferDirection::Receiving,
        });
    }

    output.flush().await?;
    Ok(hasher.finalize().to_hex().to_string())
}

async fn create_unique_destination(
    destination_dir: &Path,
    original_name: &str,
) -> Result<(PathBuf, File)> {
    let path = Path::new(original_name);
    let stem = path
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or("ficheiro");
    let extension = path.extension().and_then(|value| value.to_str());

    for index in 0..10_000_u32 {
        let name = if index == 0 {
            original_name.to_owned()
        } else if let Some(extension) = extension {
            format!("{stem} ({index}).{extension}")
        } else {
            format!("{stem} ({index})")
        };
        let candidate = destination_dir.join(name);

        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
            .await
        {
            Ok(file) => return Ok((candidate, file)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error).context("não foi possível criar o ficheiro recebido"),
        }
    }

    bail!("não foi possível encontrar um nome de destino disponível")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pairing_code_is_a_uuid_and_unique() {
        let first = generate_pairing_code();
        let second = generate_pairing_code();
        assert_eq!(first.len(), 32);
        assert!(Uuid::parse_str(&first).is_ok());
        assert_ne!(first, second);
    }

    #[test]
    fn file_names_cannot_escape_destination_directory() {
        assert!(validate_file_name("relatorio.pdf").is_ok());
        assert!(validate_file_name("../secret.txt").is_err());
        assert!(validate_file_name("..").is_err());
        assert!(validate_file_name("CON.txt").is_err());
        assert!(validate_file_name("bad:name.txt").is_err());
    }

    #[tokio::test]
    async fn encrypted_transfer_requires_receiver_approval_and_preserves_file() {
        let unique = Uuid::new_v4().simple().to_string();
        let root = std::env::temp_dir().join(format!("nexora-tcp-test-{unique}"));
        let destination = root.join("received");
        fs::create_dir_all(&root).await.unwrap();

        let source = root.join("hello.txt");
        fs::write(&source, b"hello from Nexora Drop over encrypted TCP")
            .await
            .unwrap();

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let code = generate_pairing_code();
        let (event_tx, mut event_rx) = mpsc::unbounded_channel();

        let server = tokio::spawn(serve(
            listener,
            destination.clone(),
            code.clone(),
            event_tx.clone(),
        ));

        let sender_code = code.clone();
        let sender_events = event_tx.clone();
        let sender_source = source.clone();
        let sender = tokio::spawn(async move {
            send_file(address, sender_source, &sender_code, sender_events).await
        });

        let incoming = timeout(Duration::from_secs(20), async {
            loop {
                match event_rx.recv().await.unwrap() {
                    TransferEvent::IncomingOffer(offer) => break offer,
                    TransferEvent::Failed { message } => {
                        panic!("transfer failed before offer approval: {message}");
                    }
                    TransferEvent::ListenerStarted { .. }
                    | TransferEvent::Progress { .. }
                    | TransferEvent::Completed { .. } => {}
                }
            }
        })
        .await
        .expect("timed out waiting for the incoming offer");

        assert_eq!(incoming.offer.file_name, "hello.txt");
        incoming.decision.send(true).unwrap();

        timeout(Duration::from_secs(20), sender)
            .await
            .expect("timed out waiting for the sender")
            .unwrap()
            .unwrap();
        server.abort();

        let received = fs::read(destination.join("hello.txt")).await.unwrap();
        assert_eq!(received, b"hello from Nexora Drop over encrypted TCP");
        fs::remove_dir_all(root).await.unwrap();
    }
}
