//! Protocolo da versão web e da app móvel, sem rede nem ecrãs.
//!
//! Tem de coincidir, byte a byte, com `apps/web/src/lib/{crypto,protocol}.ts` e
//! `apps/flutter_app/lib/core`. Os testes usam vectores gerados pelo código TypeScript.

mod frames;
mod names;
mod secure;

pub use frames::{
    encode_chunk, encode_control, Control, FileMeta, Frame, FrameDecoder, ACK_BYTES, CHUNK_BYTES,
    WINDOW_BYTES,
};
pub use names::{numbered, safe_path, validate_offer, MAX_FILES};
pub use secure::{commitment, random_hex, KeyPair, Opener, Sealer, SessionKeys};

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ProtocolError {
    #[error("bloco alterado, repetido ou fora de ordem")]
    Authentication,
    #[error("chave pública inválida")]
    InvalidKey,
    #[error("mensagem inválida")]
    InvalidFrame,
    #[error("mensagem demasiado grande")]
    TooLarge,
}
