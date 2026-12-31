use crate::ProtocolError;
use chacha20poly1305::{aead::Aead, ChaCha20Poly1305, Key, KeyInit, Nonce};
use hkdf::Hkdf;
use sha2::Sha256;
use x25519_dalek::{PublicKey, StaticSecret};

/// 64 palavras fáceis de distinguir em voz alta: 6 bits cada.
const WORDS: [&str; 64] = [
    "água", "amigo", "areia", "arroz", "avião", "azul", "banco", "barco", "bola", "bosque",
    "braço", "cabra", "caju", "café", "caneta", "carro", "casa", "chave", "chuva", "coco", "copo",
    "corda", "dado", "dente", "disco", "escada", "escola", "espelho", "estrela", "faca", "farol",
    "festa", "flor", "fogo", "folha", "gato", "gelo", "girafa", "igreja", "ilha", "janela",
    "jornal", "lago", "leão", "livro", "lua", "mala", "manga", "mapa", "mesa", "milho", "moeda",
    "navio", "ninho", "nuvem", "olho", "ovo", "pão", "pedra", "peixe", "ponte", "porta", "rádio",
    "sino",
];

fn random<const N: usize>() -> [u8; N] {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).expect("o sistema não forneceu números aleatórios");
    bytes
}

pub fn random_hex<const N: usize>() -> String {
    hex::encode(random::<N>())
}

pub struct KeyPair {
    secret: StaticSecret,
    public: [u8; 32],
}

impl KeyPair {
    pub fn generate() -> Self {
        Self::from_secret(random())
    }

    pub fn from_secret(secret: [u8; 32]) -> Self {
        let secret = StaticSecret::from(secret);
        let public = PublicKey::from(&secret).to_bytes();
        Self { secret, public }
    }

    pub fn public_hex(&self) -> String {
        hex::encode(self.public)
    }

    /// Deriva uma chave por sentido e as palavras que os dois ecrãs mostram.
    pub fn agree(
        &self,
        peer_hex: &str,
        initiator: bool,
        sid: &str,
    ) -> Result<SessionKeys, ProtocolError> {
        let peer = decode_key(peer_hex)?;
        let salt = hex::decode(sid).map_err(|_| ProtocolError::InvalidFrame)?;
        let shared = self.secret.diffie_hellman(&PublicKey::from(peer));
        if !shared.was_contributory() {
            return Err(ProtocolError::InvalidKey);
        }
        let (first, second) = if initiator {
            (&self.public, &peer)
        } else {
            (&peer, &self.public)
        };
        let mut okm = [0; 68];
        Hkdf::<Sha256>::new(Some(&salt), shared.as_bytes())
            .expand_multi_info(&[b"nexora-drop/web/1", first, second], &mut okm)
            .expect("68 bytes cabem no HKDF");
        let initiator_key: [u8; 32] = okm[..32].try_into().expect("32 bytes");
        let responder_key: [u8; 32] = okm[32..64].try_into().expect("32 bytes");
        let (send, receive) = if initiator {
            (initiator_key, responder_key)
        } else {
            (responder_key, initiator_key)
        };
        Ok(SessionKeys {
            send,
            receive,
            words: okm[64..]
                .iter()
                .map(|byte| WORDS[usize::from(byte & 63)])
                .collect(),
        })
    }
}

fn decode_key(value: &str) -> Result<[u8; 32], ProtocolError> {
    hex::decode(value)
        .ok()
        .and_then(|bytes| bytes.try_into().ok())
        .ok_or(ProtocolError::InvalidKey)
}

/// Quem inicia compromete-se com a sua chave antes de ver a do outro, para ninguém poder
/// procurar chaves que dêem as mesmas palavras.
pub fn commitment(public_hex: &str) -> Result<String, ProtocolError> {
    Ok(blake3::hash(&decode_key(public_hex)?).to_hex().to_string())
}

pub struct SessionKeys {
    pub send: [u8; 32],
    pub receive: [u8; 32],
    pub words: Vec<&'static str>,
}

/// Contador implícito: um bloco perdido, repetido ou trocado de ordem falha a autenticação.
fn nonce(counter: &mut u64) -> Nonce {
    let mut bytes = [0; 12];
    bytes[4..].copy_from_slice(&counter.to_be_bytes());
    *counter += 1;
    *Nonce::from_slice(&bytes)
}

pub struct Sealer {
    cipher: ChaCha20Poly1305,
    counter: u64,
}

impl Sealer {
    pub fn new(key: &[u8; 32]) -> Self {
        Self {
            cipher: ChaCha20Poly1305::new(Key::from_slice(key)),
            counter: 0,
        }
    }

    pub fn seal(&mut self, plain: &[u8]) -> Vec<u8> {
        self.cipher
            .encrypt(&nonce(&mut self.counter), plain)
            .expect("os blocos têm menos de 64 KiB")
    }
}

pub struct Opener {
    cipher: ChaCha20Poly1305,
    counter: u64,
}

impl Opener {
    pub fn new(key: &[u8; 32]) -> Self {
        Self {
            cipher: ChaCha20Poly1305::new(Key::from_slice(key)),
            counter: 0,
        }
    }

    pub fn open(&mut self, sealed: &[u8]) -> Result<Vec<u8>, ProtocolError> {
        self.cipher
            .decrypt(&nonce(&mut self.counter), sealed)
            .map_err(|_| ProtocolError::Authentication)
    }
}
