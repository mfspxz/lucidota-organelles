//! The "Evidence Box" — immutable, content-addressed, provenance-chained envelope.
//!
//! Rule #1 of System 1: EVERY inbound utterance/file and EVERY outbound system
//! or LLM reply is sealed as an `EvidenceBox` before any downstream model or
//! workflow touches it.

use crate::canon::{to_canonical_bytes, CanonError};
use crate::clock::{EvidenceId, HlcTimestamp};
use crate::hash::ContentDigest;
use crate::identity::{
    is_canonical_id, is_invisible, IdentityError, KeyRegistry, OriginMeta, PrincipalKind,
};
use ed25519_dalek::{Signer, SigningKey};
use serde::{Deserialize, Serialize};
use thiserror::Error;

const EVIDENCE_SIG_DOMAIN: &[u8] = b"luci2ota.evidence.v1";

/// Direction of an evidence box across the System 1 boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    /// Human, device, attachment, or external artifact entering the system.
    Inbound,
    /// Deterministic DB fact, watcher notice, template reply, or LLM reply leaving the system.
    Outbound,
}

/// Deterministic content classification produced in microseconds at intake.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MediaKind {
    Text,
    Audio,
    Video,
    Image,
    Pdf,
    StructuredJson,
    BinaryBlob,
}

impl MediaKind {
    /// Fast magic-byte and UTF-8 content sniffer used for microsecond intake ACKs
    /// ("a video! an audio file! a database bit!").
    pub fn sniff(bytes: &[u8], mime_hint: Option<&str>) -> Self {
        if bytes.starts_with(b"%PDF-") {
            return Self::Pdf;
        }
        if bytes.len() >= 12 && &bytes[4..8] == b"ftyp" {
            return Self::Video;
        }
        if bytes.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]) {
            return Self::Video; // Matroska / WebM
        }
        if bytes.starts_with(b"ID3")
            || bytes.starts_with(b"fLaC")
            || bytes.starts_with(b"OggS")
            || (bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WAVE")
        {
            return Self::Audio;
        }
        if bytes.starts_with(&[0x89, b'P', b'N', b'G'])
            || bytes.starts_with(&[0xFF, 0xD8, 0xFF])
            || bytes.starts_with(b"GIF8")
        {
            return Self::Image;
        }
        if let Some(hint) = mime_hint {
            let h = hint.to_ascii_lowercase();
            if h.starts_with("video/") {
                return Self::Video;
            }
            if h.starts_with("audio/") {
                return Self::Audio;
            }
            if h.starts_with("image/") {
                return Self::Image;
            }
            if h == "application/pdf" {
                return Self::Pdf;
            }
            if h.contains("json") {
                return Self::StructuredJson;
            }
        }
        if let Ok(text) = std::str::from_utf8(bytes) {
            let trimmed = text.trim();
            let looks_like_json = (trimmed.starts_with('{') && trimmed.ends_with('}'))
                || (trimmed.starts_with('[') && trimmed.ends_with(']'));
            if looks_like_json && serde_json::from_str::<serde_json::Value>(trimmed).is_ok() {
                return Self::StructuredJson;
            }
            return Self::Text;
        }
        Self::BinaryBlob
    }

    pub fn ack_label(self) -> &'static str {
        match self {
            Self::Text => "text message",
            Self::Audio => "audio file",
            Self::Video => "video file",
            Self::Image => "image",
            Self::Pdf => "PDF document",
            Self::StructuredJson => "structured record",
            Self::BinaryBlob => "binary artifact",
        }
    }
}

/// The signable canonical payload of an `EvidenceBox`.
///
/// NOTE: `claimed_principal` is recorded for audit visibility, but verification
/// ALWAYS returns the registry-attested `PrincipalKind` from `KeyRegistry` and
/// rejects any mismatch between claimed and attested principal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvidenceHeader {
    pub schema_version: u16,
    pub id: EvidenceId,
    pub hlc: HlcTimestamp,
    pub direction: Direction,
    pub media_kind: MediaKind,
    pub origin: OriginMeta,
    pub claimed_principal: PrincipalKind,
    /// BLAKE3 digest of the exact raw payload bytes stored in Cold CAS.
    pub payload_digest: ContentDigest,
    /// Exact byte length of the raw payload in Cold CAS.
    pub payload_bytes: u64,
    /// Hash of the immediately preceding `EvidenceBox` on this device's log (`None` for seq 1).
    pub prev_box_digest: Option<ContentDigest>,
    /// Causal parent evidence IDs (e.g., which inbound boxes an outbound reply read).
    pub parent_ids: Vec<EvidenceId>,
    /// Optional human-readable filename for attachments.
    pub filename: Option<String>,
}

/// Immutable, tamper-evident Evidence Box.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvidenceBox {
    pub header: EvidenceHeader,
    /// BLAKE3 digest of `domain || 0x00 || canonical_json(header)`.
    pub box_digest: ContentDigest,
    /// Hex-encoded Ed25519 signature over `box_digest.as_bytes()`, signed by the
    /// originating device/actor key (verified strictly against pinned `KeyRegistry`).
    pub signature_hex: Option<String>,
}

/// Errors produced when sealing or verifying an `EvidenceBox`.
#[derive(Debug, Error)]
pub enum EvidenceError {
    #[error("canonical serialization error: {0}")]
    Canon(#[from] CanonError),
    #[error("box_digest mismatch: expected {expected}, recorded {recorded}")]
    DigestMismatch {
        expected: ContentDigest,
        recorded: ContentDigest,
    },
    #[error("raw payload digest mismatch: expected {expected}, actual {actual}")]
    PayloadTampered {
        expected: ContentDigest,
        actual: ContentDigest,
    },
    #[error("payload length mismatch: header claims {claimed} bytes, got {actual}")]
    PayloadLengthMismatch { claimed: u64, actual: u64 },
    #[error("identity verification error: {0}")]
    Identity(#[from] IdentityError),
    #[error(
        "principal escalation attempt: header claimed {claimed:?}, registry attests {attested:?}"
    )]
    PrincipalMismatch {
        claimed: PrincipalKind,
        attested: PrincipalKind,
    },
    #[error("invalid evidence header: {0}")]
    InvalidHeader(&'static str),
}

/// Wave164: header shape was bound by seal/verify whatever arrived
/// (seq 0, genesis with a predecessor, later box with none,
/// duplicate parents, unknown schema, path/control filenames,
/// blank origin identities).
fn validate_header(header: &EvidenceHeader) -> Result<(), EvidenceError> {
    if header.schema_version != 1 {
        return Err(EvidenceError::InvalidHeader("schema_version must be 1"));
    }
    if header.id.local_seq == 0 {
        return Err(EvidenceError::InvalidHeader("local_seq must be >= 1"));
    }
    if !is_canonical_id(&header.id.device_id.0) {
        return Err(EvidenceError::InvalidHeader("device_id not canonical"));
    }
    match (header.id.local_seq, &header.prev_box_digest) {
        (1, Some(_)) => {
            return Err(EvidenceError::InvalidHeader(
                "genesis box must not claim a predecessor",
            ))
        }
        (seq, None) if seq > 1 => {
            return Err(EvidenceError::InvalidHeader(
                "non-genesis box must bind prev_box_digest",
            ))
        }
        _ => {}
    }
    if header.parent_ids.len() > 1024 {
        return Err(EvidenceError::InvalidHeader("parent_ids cap 1024"));
    }
    let mut parents = std::collections::BTreeSet::new();
    for parent in &header.parent_ids {
        if parent.local_seq == 0 || !is_canonical_id(&parent.device_id.0) {
            return Err(EvidenceError::InvalidHeader("parent id not canonical"));
        }
        if !parents.insert((&parent.device_id.0, parent.local_seq)) {
            return Err(EvidenceError::InvalidHeader("duplicate parent id"));
        }
    }
    if !is_canonical_id(&header.origin.speaker_id.0)
        || !is_canonical_id(&header.origin.source_ip)
        || !is_canonical_id(&header.origin.channel)
    {
        return Err(EvidenceError::InvalidHeader(
            "origin identity not canonical",
        ));
    }
    if let Some(name) = &header.filename {
        if name.is_empty()
            || name.chars().count() > 256
            || name.trim() != name.as_str()
            || name.contains('/')
            || name.contains('\\')
            || name == "."
            || name == ".."
            || name.chars().any(|c| c.is_control() || is_invisible(c))
        {
            return Err(EvidenceError::InvalidHeader("filename not canonical"));
        }
    }
    Ok(())
}

impl EvidenceBox {
    /// Seal raw bytes into an immutable `EvidenceBox`, optionally signing with
    /// the device's Ed25519 private key.
    pub fn seal(
        header: EvidenceHeader,
        signing_key: Option<&SigningKey>,
    ) -> Result<Self, EvidenceError> {
        validate_header(&header)?;
        let canon = to_canonical_bytes(&header)?;
        let box_digest = ContentDigest::hash_domain(EVIDENCE_SIG_DOMAIN, &canon);
        let signature_hex = signing_key.map(|sk| {
            let sig = sk.sign(box_digest.as_bytes());
            hex::encode(sig.to_bytes())
        });
        Ok(Self {
            header,
            box_digest,
            signature_hex,
        })
    }

    /// Verify internal digest integrity, pinned Ed25519 signature, principal
    /// non-escalation, and (when provided) raw Cold CAS payload bytes.
    pub fn verify(
        &self,
        registry: &KeyRegistry,
        raw_payload: Option<&[u8]>,
    ) -> Result<PrincipalKind, EvidenceError> {
        validate_header(&self.header)?;
        let canon = to_canonical_bytes(&self.header)?;
        let expected_digest = ContentDigest::hash_domain(EVIDENCE_SIG_DOMAIN, &canon);
        if expected_digest != self.box_digest {
            return Err(EvidenceError::DigestMismatch {
                expected: expected_digest,
                recorded: self.box_digest,
            });
        }

        if let Some(bytes) = raw_payload {
            let actual_len = bytes.len() as u64;
            if actual_len != self.header.payload_bytes {
                return Err(EvidenceError::PayloadLengthMismatch {
                    claimed: self.header.payload_bytes,
                    actual: actual_len,
                });
            }
            let actual_digest = ContentDigest::hash_bytes(bytes);
            if actual_digest != self.header.payload_digest {
                return Err(EvidenceError::PayloadTampered {
                    expected: self.header.payload_digest,
                    actual: actual_digest,
                });
            }
        }

        let attested = registry.verify_device(
            &self.header.id.device_id,
            self.box_digest.as_bytes(),
            self.signature_hex.as_deref(),
        )?;

        if attested != self.header.claimed_principal {
            return Err(EvidenceError::PrincipalMismatch {
                claimed: self.header.claimed_principal,
                attested,
            });
        }

        Ok(attested)
    }
}
