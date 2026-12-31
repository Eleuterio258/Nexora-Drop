use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FileOffer {
    pub transfer_id: Uuid,
    pub file_name: String,
    pub file_size: u64,
    pub chunk_size: u32,
    pub blake3_hex: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum TransferMessage {
    Offer(FileOffer),
    Accept {
        transfer_id: Uuid,
    },
    Reject {
        transfer_id: Uuid,
        reason: String,
    },
    Chunk {
        transfer_id: Uuid,
        index: u64,
        bytes: Vec<u8>,
    },
    Complete {
        transfer_id: Uuid,
        blake3_hex: String,
    },
    Cancel {
        transfer_id: Uuid,
    },
}
