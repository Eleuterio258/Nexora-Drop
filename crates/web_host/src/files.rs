//! Leitura das pastas a enviar e escrita do que chega.

use crate::engine::Internal;
use std::{
    fs, io,
    path::{Path, PathBuf},
};
use tokio::{io::AsyncWriteExt, sync::mpsc};
use web_protocol::{numbered, random_hex, FileMeta, ACK_BYTES};

#[derive(Debug, Clone)]
pub struct Source {
    pub file: PathBuf,
    pub meta: FileMeta,
}

/// Transforma ficheiros e pastas numa lista de ficheiros, conservando a estrutura das pastas.
/// Devolve também quantos não puderam ser lidos. Não segue atalhos dentro das pastas.
pub fn expand(paths: Vec<PathBuf>) -> (Vec<Source>, usize) {
    fn walk(path: &Path, name: String, out: &mut Vec<Source>, skipped: &mut usize) {
        let Ok(info) = fs::metadata(path) else {
            *skipped += 1;
            return;
        };
        if info.is_file() {
            out.push(Source {
                file: path.to_owned(),
                meta: FileMeta {
                    path: name,
                    size: info.len(),
                    kind: String::new(),
                },
            });
            return;
        }
        let Ok(entries) = fs::read_dir(path) else {
            *skipped += 1;
            return;
        };
        let mut entries: Vec<_> = entries.flatten().collect();
        entries.sort_by_key(fs::DirEntry::file_name);
        for entry in entries {
            if entry.file_type().is_ok_and(|kind| !kind.is_symlink()) {
                let child = format!("{name}/{}", entry.file_name().to_string_lossy());
                walk(&entry.path(), child, out, skipped);
            }
        }
    }
    let (mut out, mut skipped) = (Vec::new(), 0);
    for path in paths {
        let name = path.file_name().map_or_else(
            || "ficheiros".to_owned(),
            |n| n.to_string_lossy().into_owned(),
        );
        walk(&path, name, &mut out, &mut skipped);
    }
    (out, skipped)
}

pub enum Work {
    Begin(usize),
    Chunk(Vec<u8>),
    End(usize, String),
}

struct Part {
    index: usize,
    path: PathBuf,
    file: tokio::fs::File,
    hasher: blake3::Hasher,
    got: u64,
}

enum Failure {
    Corrupt,
    Disk,
}

impl From<io::Error> for Failure {
    fn from(_: io::Error) -> Self {
        Self::Disk
    }
}

/// Escreve cada ficheiro com um nome provisório e só lhe dá o nome final depois de verificado.
pub async fn write_all(
    key: u64,
    folder: PathBuf,
    metas: Vec<FileMeta>,
    mut inbox: mpsc::UnboundedReceiver<Work>,
    events: mpsc::UnboundedSender<Internal>,
) {
    let mut part: Option<Part> = None;
    let mut next = 0;
    let mut unacked = 0;
    let mut failure = None;
    while let Some(work) = inbox.recv().await {
        if inbox.is_closed() {
            break; // cancelada: não vale a pena escrever o que ainda está na fila
        }
        let result = step(
            key,
            &folder,
            &metas,
            &events,
            work,
            &mut part,
            &mut next,
            &mut unacked,
        )
        .await;
        if let Err(error) = result {
            failure = Some(error);
            break;
        }
    }
    if let Some(part) = part {
        drop(part.file);
        let _ = tokio::fs::remove_file(part.path).await;
    }
    if let Some(error) = failure {
        let corrupt = matches!(error, Failure::Corrupt);
        let _ = events.send(Internal::WriteFailed { key, corrupt });
    }
}

#[allow(clippy::too_many_arguments)]
async fn step(
    key: u64,
    folder: &Path,
    metas: &[FileMeta],
    events: &mpsc::UnboundedSender<Internal>,
    work: Work,
    part: &mut Option<Part>,
    next: &mut usize,
    unacked: &mut usize,
) -> Result<(), Failure> {
    match work {
        Work::Begin(index) => {
            if part.is_some() || index != *next || index >= metas.len() {
                return Err(Failure::Corrupt);
            }
            tokio::fs::create_dir_all(folder).await?;
            let path = folder.join(format!(".nexora-{}.part", random_hex::<8>()));
            let file = tokio::fs::File::create_new(&path).await?;
            *part = Some(Part {
                index,
                path,
                file,
                hasher: blake3::Hasher::new(),
                got: 0,
            });
        }
        Work::Chunk(data) => {
            let current = part.as_mut().ok_or(Failure::Corrupt)?;
            current.got += data.len() as u64;
            if current.got > metas[current.index].size {
                return Err(Failure::Corrupt);
            }
            current.hasher.update(&data);
            current.file.write_all(&data).await?;
            *unacked += data.len();
            if *unacked >= ACK_BYTES {
                let n = std::mem::take(unacked);
                let _ = events.send(Internal::Written { key, n });
            }
        }
        Work::End(index, hash) => {
            let current = part.as_mut().ok_or(Failure::Corrupt)?;
            let meta = &metas[current.index];
            let digest = current.hasher.finalize().to_hex();
            if index != current.index || current.got != meta.size || digest.as_str() != hash {
                return Err(Failure::Corrupt);
            }
            current.file.flush().await?;
            current.file.sync_all().await?;
            let done = part.take().expect("verificado acima");
            drop(done.file);
            let target = match place(&done.path, folder, &meta.path) {
                Ok(target) => target,
                Err(error) => {
                    let _ = fs::remove_file(&done.path);
                    return Err(error.into());
                }
            };
            *next += 1;
            if *unacked > 0 {
                let n = std::mem::take(unacked);
                let _ = events.send(Internal::Written { key, n });
            }
            let _ = events.send(Internal::Saved {
                key,
                i: index,
                path: target,
            });
        }
    }
    Ok(())
}

/// Dá o nome final sem nunca substituir um ficheiro existente.
fn place(temporary: &Path, folder: &Path, name: &str) -> io::Result<PathBuf> {
    let join = |name: &str| {
        name.split('/')
            .fold(folder.to_owned(), |path, part| path.join(part))
    };
    let mut target = join(name);
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut n = 2;
    loop {
        // Criar primeiro um ficheiro vazio reserva o nome, mesmo que haja outra transferência.
        match fs::File::create_new(&target) {
            Ok(_) => break,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists || target.exists() => {
                target = join(&numbered(name, n));
                n += 1;
            }
            Err(error) => return Err(error),
        }
    }
    if let Err(error) = fs::rename(temporary, &target) {
        let _ = fs::remove_file(&target);
        return Err(error);
    }
    Ok(target)
}
