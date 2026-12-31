use flutter_rust_bridge::frb;

#[frb]
pub fn inspect_file(path: String) -> Result<FileInspection, String> {
    let (size_bytes, blake3_hex) =
        drop_core::inspect_file(path).map_err(|error| error.to_string())?;

    Ok(FileInspection {
        size_bytes,
        blake3_hex,
    })
}

#[frb]
pub fn copy_file(source: String, destination: String) -> Result<CopyResult, String> {
    let report =
        drop_core::copy_file(source, destination).map_err(|error| error.to_string())?;

    Ok(CopyResult {
        bytes_copied: report.bytes_copied,
        chunks_copied: report.chunks_copied,
        blake3_hex: report.blake3_hex,
    })
}

#[derive(Debug, Clone)]
pub struct FileInspection {
    pub size_bytes: u64,
    pub blake3_hex: String,
}

#[derive(Debug, Clone)]
pub struct CopyResult {
    pub bytes_copied: u64,
    pub chunks_copied: u64,
    pub blake3_hex: String,
}
