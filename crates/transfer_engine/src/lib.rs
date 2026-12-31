use anyhow::Result;
use std::path::Path;

pub use chunk_manager::CopyReport;

pub fn transfer_local(
    source: impl AsRef<Path>,
    destination: impl AsRef<Path>,
) -> Result<CopyReport> {
    chunk_manager::copy_chunked(source, destination, chunk_manager::DEFAULT_CHUNK_SIZE)
}
