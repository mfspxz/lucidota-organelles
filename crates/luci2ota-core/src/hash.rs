//! Content-addressed cryptographic digest primitive (BLAKE3).

use serde::{Deserialize, Serialize};
use std::fmt;
use thiserror::Error;

/// Errors returned when parsing a content digest.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum DigestError {
    #[error("invalid hex digest: {0}")]
    InvalidHex(String),
    #[error("invalid digest length: expected 32 bytes, got {0}")]
    InvalidLength(usize),
}

/// 32-byte BLAKE3 content digest used to address immutable blobs and sealed envelopes.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ContentDigest([u8; 32]);

impl ContentDigest {
    /// Compute the BLAKE3 digest of raw bytes.
    pub fn hash_bytes(bytes: &[u8]) -> Self {
        Self(*blake3::hash(bytes).as_bytes())
    }

    /// Compute a domain-separated BLAKE3 digest (`domain || 0x00 || payload`).
    pub fn hash_domain(domain: &[u8], payload: &[u8]) -> Self {
        let mut hasher = blake3::Hasher::new();
        hasher.update(domain);
        hasher.update(&[0u8]);
        hasher.update(payload);
        Self(*hasher.finalize().as_bytes())
    }

    /// Compute an unambiguous, length-prefixed BLAKE3 keyed MAC over structured fields.
    ///
    /// Uses `blake3::Hasher::new_keyed` with a domain-derived 32-byte subkey and
    /// encodes `field_count` plus each field's `u64` byte length before its bytes,
    /// eliminating delimiter-collision attacks (e.g., embedded NUL bytes).
    pub fn keyed_mac(key: &[u8; 32], domain: &str, fields: &[&[u8]]) -> Self {
        let subkey = blake3::derive_key(domain, key);
        let mut hasher = blake3::Hasher::new_keyed(&subkey);
        hasher.update(&(fields.len() as u64).to_le_bytes());
        for field in fields {
            hasher.update(&(field.len() as u64).to_le_bytes());
            hasher.update(field);
        }
        Self(*hasher.finalize().as_bytes())
    }

    /// Constant-time digest equality via `blake3::Hash`'s audited `constant_time_eq`.
    pub fn ct_eq(&self, other: &Self) -> bool {
        blake3::Hash::from(self.0) == blake3::Hash::from(other.0)
    }

    /// Return the raw 32 bytes.
    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    /// Encode as lowercase 64-character hex.
    pub fn to_hex(&self) -> String {
        hex::encode(self.0)
    }

    /// Parse from a 64-character hex string.
    pub fn from_hex(s: &str) -> Result<Self, DigestError> {
        // Wave164: uppercase hex is a malleated spelling of the digest.
        if !s
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err(DigestError::InvalidHex(
                "digest must be lowercase hex".to_string(),
            ));
        }
        let bytes = hex::decode(s).map_err(|e| DigestError::InvalidHex(e.to_string()))?;
        let arr: [u8; 32] = bytes
            .try_into()
            .map_err(|v: Vec<u8>| DigestError::InvalidLength(v.len()))?;
        Ok(Self(arr))
    }
}

impl fmt::Debug for ContentDigest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "blake3:{}", self.to_hex())
    }
}

impl fmt::Display for ContentDigest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "blake3:{}", self.to_hex())
    }
}

impl Serialize for ContentDigest {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_hex())
    }
}

impl<'de> Deserialize<'de> for ContentDigest {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        Self::from_hex(&s).map_err(serde::de::Error::custom)
    }
}
