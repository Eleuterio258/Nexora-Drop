use anyhow::{Context, Result};
use std::{
    fs::File,
    io::{Read, Write},
    path::Path,
};

pub const DEFAULT_CHUNK_SIZE: usize = 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CopyReport {
    pub bytes_copied: u64,
    pub chunks_copied: u64,
    pub blake3_hex: String,
}

pub fn hash_file(path: impl AsRef<Path>) -> Result<String> {
    let mut file = File::open(path.as_ref()).context("open source file")?;
    let mut hasher = blake3::Hasher::new();
    let mut buffer = vec![0_u8; DEFAULT_CHUNK_SIZE];

    loop {
        let n = file.read(&mut buffer).context("read source file")?;
        if n == 0 {
            break;
        }
        hasher.update(&buffer[..n]);
    }

    Ok(hasher.finalize().to_hex().to_string())
}

pub fn copy_chunked(
    source: impl AsRef<Path>,
    destination: impl AsRef<Path>,
    chunk_size: usize,
) -> Result<CopyReport> {
    anyhow::ensure!(chunk_size > 0, "chunk_size must be greater than zero");

    let mut input = File::open(source.as_ref()).context("open source file")?;
    let mut output = File::create(destination.as_ref()).context("create destination file")?;
    let mut buffer = vec![0_u8; chunk_size];
    let mut hasher = blake3::Hasher::new();
    let mut bytes_copied = 0_u64;
    let mut chunks_copied = 0_u64;

    loop {
        let n = input.read(&mut buffer).context("read source chunk")?;
        if n == 0 {
            break;
        }

        output
            .write_all(&buffer[..n])
            .context("write destination chunk")?;
        hasher.update(&buffer[..n]);
        bytes_copied += n as u64;
        chunks_copied += 1;
    }

    output.flush().context("flush destination")?;

    Ok(CopyReport {
        bytes_copied,
        chunks_copied,
        blake3_hex: hasher.finalize().to_hex().to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_file_has_valid_digest() {
        let dir = std::env::temp_dir();
        let source = dir.join(format!("nexora-empty-{}.bin", std::process::id()));
        std::fs::write(&source, []).unwrap();
        let digest = hash_file(&source).unwrap();
        assert_eq!(digest, blake3::hash(&[]).to_hex().to_string());
        let _ = std::fs::remove_file(source);
    }
}
