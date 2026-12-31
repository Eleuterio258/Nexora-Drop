//! Integrity primitives. Transport encryption and authenticated key exchange
//! are deliberately not implemented in this MVP.
pub fn digest(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().to_string()
}
