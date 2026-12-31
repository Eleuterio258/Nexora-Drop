use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionState {
    Pending,
    Active,
    Completed,
    Cancelled,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransferSession {
    pub id: Uuid,
    pub state: SessionState,
    pub bytes_transferred: u64,
}

impl TransferSession {
    pub fn new() -> Self {
        Self {
            id: Uuid::new_v4(),
            state: SessionState::Pending,
            bytes_transferred: 0,
        }
    }
}

impl Default for TransferSession {
    fn default() -> Self {
        Self::new()
    }
}
