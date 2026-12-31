use crate::ProtocolError;
use serde::{Deserialize, Serialize};

/// Conteúdo de um bloco: cabe, já cifrado, em 64 KiB.
pub const CHUNK_BYTES: usize = 64 * 1024 - 64;
/// Máximo enviado e ainda não confirmado.
pub const WINDOW_BYTES: usize = 8 * 1024 * 1024;
pub const ACK_BYTES: usize = 256 * 1024;
const CONTROL_PART: usize = 60 * 1024;
const MAX_CONTROL: usize = 4 * 1024 * 1024;

const TYPE_CONTROL_PART: u8 = 0;
const TYPE_CONTROL_END: u8 = 1;
const TYPE_CHUNK: u8 = 2;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileMeta {
    /// Nome, com subpastas separadas por "/".
    pub path: String,
    pub size: u64,
    #[serde(rename = "type", default)]
    pub kind: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "kebab-case")]
pub enum Control {
    Offer {
        id: u32,
        files: Vec<FileMeta>,
    },
    Accept {
        id: u32,
    },
    Reject {
        id: u32,
    },
    File {
        id: u32,
        i: usize,
    },
    FileEnd {
        id: u32,
        i: usize,
        hash: String,
    },
    Saved {
        id: u32,
        i: usize,
    },
    Ack {
        id: u32,
        n: usize,
    },
    /// `by`: "sender" ou "receiver", conforme o papel de quem cancela.
    Cancel {
        id: u32,
        by: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },
}

pub fn encode_control(message: &Control) -> Vec<Vec<u8>> {
    let body = serde_json::to_vec(message).expect("mensagem serializável");
    let parts = body.chunks(CONTROL_PART);
    let last = parts.len() - 1;
    parts
        .enumerate()
        .map(|(index, part)| {
            let mut frame = Vec::with_capacity(part.len() + 1);
            frame.push(if index == last {
                TYPE_CONTROL_END
            } else {
                TYPE_CONTROL_PART
            });
            frame.extend_from_slice(part);
            frame
        })
        .collect()
}

pub fn encode_chunk(id: u32, data: &[u8]) -> Vec<u8> {
    let mut frame = Vec::with_capacity(data.len() + 5);
    frame.push(TYPE_CHUNK);
    frame.extend_from_slice(&id.to_be_bytes());
    frame.extend_from_slice(data);
    frame
}

#[derive(Debug, PartialEq, Eq)]
pub enum Frame {
    Control(Control),
    Chunk {
        id: u32,
        data: Vec<u8>,
    },
    /// Parte de uma mensagem, ou uma mensagem de uma versão mais recente.
    Nothing,
}

#[derive(Default)]
pub struct FrameDecoder {
    pending: Vec<u8>,
}

impl FrameDecoder {
    pub fn push(&mut self, mut frame: Vec<u8>) -> Result<Frame, ProtocolError> {
        match frame.first() {
            Some(&TYPE_CHUNK) if frame.len() > 5 => {
                let id = u32::from_be_bytes(frame[1..5].try_into().expect("4 bytes"));
                frame.drain(..5);
                Ok(Frame::Chunk { id, data: frame })
            }
            Some(&kind @ (TYPE_CONTROL_PART | TYPE_CONTROL_END)) => {
                if self.pending.len() + frame.len() > MAX_CONTROL {
                    return Err(ProtocolError::TooLarge);
                }
                self.pending.extend_from_slice(&frame[1..]);
                if kind == TYPE_CONTROL_PART {
                    return Ok(Frame::Nothing);
                }
                let body = std::mem::take(&mut self.pending);
                let value: serde_json::Value =
                    serde_json::from_slice(&body).map_err(|_| ProtocolError::InvalidFrame)?;
                Ok(serde_json::from_value(value).map_or(Frame::Nothing, Frame::Control))
            }
            _ => Err(ProtocolError::InvalidFrame),
        }
    }
}
