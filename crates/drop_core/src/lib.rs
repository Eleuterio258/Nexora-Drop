use anyhow::Result;
use std::path::Path;

pub fn inspect_file(path: impl AsRef<Path>) -> Result<(u64, String)> {
    let metadata = std::fs::metadata(path.as_ref())?;
    let digest = chunk_manager::hash_file(path)?;
    Ok((metadata.len(), digest))
}

pub fn copy_file(
    source: impl AsRef<Path>,
    destination: impl AsRef<Path>,
) -> Result<chunk_manager::CopyReport> {
    transfer_engine::transfer_local(source, destination)
}
