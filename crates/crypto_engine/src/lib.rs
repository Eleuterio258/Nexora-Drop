use chacha20poly1305::{
    aead::{Aead, Payload},
    ChaCha20Poly1305, KeyInit, Nonce,
};
use subtle::ConstantTimeEq;
use thiserror::Error;
use uuid::Uuid;

#[derive(Debug, Error)]
pub enum CryptoError {
    #[error("failed to encrypt transfer chunk")]
    Encryption,
    #[error("failed to authenticate or decrypt transfer chunk")]
    Decryption,
}

/// Derives a unique 256-bit key for one transfer from a high-entropy pairing code
/// and a random transfer identifier. The pairing code is generated as a UUIDv4.
pub fn derive_transfer_key(pairing_code: &str, transfer_id: &Uuid) -> [u8; 32] {
    let mut input = Vec::with_capacity(pairing_code.len() + 16);
    input.extend_from_slice(pairing_code.as_bytes());
    input.extend_from_slice(transfer_id.as_bytes());
    blake3::derive_key("Nexora Drop LAN transfer key v1", &input)
}

/// Authenticates the public transfer offer without revealing the pairing code.
pub fn authenticate_payload(key: &[u8; 32], payload: &[u8]) -> String {
    blake3::keyed_hash(key, payload).to_hex().to_string()
}

pub fn verify_payload(key: &[u8; 32], payload: &[u8], supplied_tag: &str) -> bool {
    if supplied_tag.len() != 64 {
        return false;
    }

    let expected = authenticate_payload(key, payload);
    bool::from(expected.as_bytes().ct_eq(supplied_tag.as_bytes()))
}

fn chunk_nonce(index: u64) -> Nonce {
    let mut bytes = [0_u8; 12];
    bytes[4..].copy_from_slice(&index.to_be_bytes());
    Nonce::from(bytes)
}

fn chunk_aad(transfer_id: &Uuid, index: u64) -> Vec<u8> {
    let mut aad = Vec::with_capacity(24);
    aad.extend_from_slice(transfer_id.as_bytes());
    aad.extend_from_slice(&index.to_be_bytes());
    aad
}

pub fn encrypt_chunk(
    key: &[u8; 32],
    transfer_id: &Uuid,
    index: u64,
    plaintext: &[u8],
) -> Result<Vec<u8>, CryptoError> {
    let cipher = ChaCha20Poly1305::new_from_slice(key).map_err(|_| CryptoError::Encryption)?;
    let nonce = chunk_nonce(index);
    let aad = chunk_aad(transfer_id, index);

    cipher
        .encrypt(
            &nonce,
            Payload {
                msg: plaintext,
                aad: &aad,
            },
        )
        .map_err(|_| CryptoError::Encryption)
}

pub fn decrypt_chunk(
    key: &[u8; 32],
    transfer_id: &Uuid,
    index: u64,
    ciphertext: &[u8],
) -> Result<Vec<u8>, CryptoError> {
    let cipher = ChaCha20Poly1305::new_from_slice(key).map_err(|_| CryptoError::Decryption)?;
    let nonce = chunk_nonce(index);
    let aad = chunk_aad(transfer_id, index);

    cipher
        .decrypt(
            &nonce,
            Payload {
                msg: ciphertext,
                aad: &aad,
            },
        )
        .map_err(|_| CryptoError::Decryption)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encrypted_chunks_round_trip_and_reject_tampering() {
        let transfer_id = Uuid::new_v4();
        let key = derive_transfer_key("a-valid-high-entropy-pairing-code", &transfer_id);
        let plaintext = b"Nexora Drop encrypted payload";
        let ciphertext = encrypt_chunk(&key, &transfer_id, 7, plaintext).unwrap();

        assert_eq!(
            decrypt_chunk(&key, &transfer_id, 7, &ciphertext).unwrap(),
            plaintext
        );

        let mut tampered = ciphertext;
        tampered[0] ^= 0x01;
        assert!(decrypt_chunk(&key, &transfer_id, 7, &tampered).is_err());
        assert!(decrypt_chunk(&key, &transfer_id, 8, &tampered).is_err());
    }

    #[test]
    fn offer_authentication_uses_constant_time_tag_comparison() {
        let transfer_id = Uuid::new_v4();
        let key = derive_transfer_key("pairing-code", &transfer_id);
        let payload = b"authenticated offer";
        let tag = authenticate_payload(&key, payload);

        assert!(verify_payload(&key, payload, &tag));
        assert!(!verify_payload(&key, b"modified offer", &tag));
        assert!(!verify_payload(&key, payload, "short"));
    }
}
