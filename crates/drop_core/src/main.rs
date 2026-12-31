use anyhow::Result;
use clap::{Parser, Subcommand};
use std::path::PathBuf;

#[derive(Parser)]
#[command(name = "nexora-drop", about = "Nexora Drop MVP CLI")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    Inspect {
        file: PathBuf,
    },
    Copy {
        source: PathBuf,
        destination: PathBuf,
    },
}

fn main() -> Result<()> {
    match Cli::parse().command {
        Command::Inspect { file } => {
            let (size, digest) = drop_core::inspect_file(&file)?;
            println!(
                "file: {}\nsize: {} bytes\nblake3: {}",
                file.display(),
                size,
                digest
            );
        }
        Command::Copy {
            source,
            destination,
        } => {
            let report = drop_core::copy_file(&source, &destination)?;
            println!(
                "copied: {} bytes\nchunks: {}\nblake3: {}",
                report.bytes_copied, report.chunks_copied, report.blake3_hex
            );
        }
    }
    Ok(())
}
