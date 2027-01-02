//! cutecity-shield: zero-custody receipt envelope, city-compliant edition.
//!
//! Composition, not a new stack: this module lives inside
//! `ref-epistemic-gate` so shield receipts share the gate's one
//! Ed25519 signing identity (`Oracle`), the host receipt log stays
//! the chain of record for invocations, and `ref-keystore` remains
//! the custody seam. It deliberately does NOT mint a second receipt
//! universe the way the standalone paste did.
//!
//! Paste defects fixed here (audit 2026-12-23):
//! - Self-asserted signer: paste `verify_receipt` trusted the pubkey
//!   embedded in the receipt, so anyone could mint PROVEN under
//!   their own key and verify clean. Here verification requires a
//!   pinned [`TrustedSigner`] (pubkey + epoch + validity window +
//!   revocation); embedded key material must match the pin exactly.
//! - `mint_receipt` accepted `GateStatus::Proven` from any caller
//!   with no evidence. Here PROVEN is unmintable without a
//!   [`ProofRef`] (verifier exit 0 + evidence digest), and the
//!   organelle surface refuses PROVEN outright (promotion is the
//!   quorum's job, `eg.promote`).
//! - `hmac_or_stub_used: bool` was a self-asserted flag an attacker
//!   sets to `false`. Here the field does not exist; the algorithm
//!   is a validated constant and unknown fields are rejected at
//!   parse (`deny_unknown_fields`), so an HMAC/stub receipt is
//!   unrepresentable, not merely flagged.
//! - Serde-JSON canonicalization was Rust-struct-order dependent
//!   and not cross-language canonical. Signing payload here is
//!   domain-separated, length-prefixed binary, same discipline as
//!   `gate::receipt_signing_payload`.
//! - No timestamp/seq/nonce/expiry/repo binding: paste receipts
//!   replayed forever and `prev_hash` was unchecked caller text.
//!   Here seq/prev form a verifiable chain ([`verify_chain`]),
//!   nonce uniqueness is enforced per chain, and `repo_head`
//!   binds the receipt to a git SHA or bundle digest.
//! - Commitment `SHA256(salt || raw)` had salt/raw boundary
//!   ambiguity and a hardcoded shared salt in `main`. Here the
//!   commitment is domain-separated and length-prefixed over
//!   building + salt + payload, and salts under 16 bytes reject.
//! - `Verifier::verify` accepted malleable signatures;
//!   `verify_strict` is used.
//! - Free-text building/jurisdiction/hex fields are validated
//!   (slug / tag / lowercase-hex shapes, bounded lengths).
//!
//! Honest limits (UNKNOWN, not claimed): key custody, enrollment,
//! rotation and revocation distribution live outside this module
//! (`ref-keystore` / host seam); a signature proves who bound the
//! payload, never that the payload is true; zero-custody of *user*
//! decryption keys is an architecture property of the composing
//! product, not something a receipt envelope can prove.

use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashSet;

pub const SHIELD_SCHEMA: &str = "cutecity.receipt.v1";
pub const SHIELD_ALG: &str = "ed25519";
pub const BUILDING_MANIFEST_SCHEMA: &str = "cutecity.building-manifest.v1";
const MAX_CLOCK_SKEW_SECS: u64 = 300;
const MAX_VALIDITY_SECS: u64 = 10 * 366 * 24 * 60 * 60;
const MIN_SALT_BYTES: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ShieldStatus {
    Proven,
    Disproven,
    Unknown,
    /// Auth/policy denial. NOT an epistemic state: it records that
    /// the gate could not run, never that the claim is false.
    BlockedAuth,
}

impl ShieldStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Proven => "PROVEN",
            Self::Disproven => "DISPROVEN",
            Self::Unknown => "UNKNOWN",
            Self::BlockedAuth => "BLOCKED_AUTH",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PolicyDecision {
    Allow,
    Deny,
    Quarantine,
    FailClosed,
}

impl PolicyDecision {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Allow => "ALLOW",
            Self::Deny => "DENY",
            Self::Quarantine => "QUARANTINE",
            Self::FailClosed => "FAIL_CLOSED",
        }
    }
}

/// Evidence binding required before PROVEN can be minted. The
/// digest points at verifier output held outside the chain; raw
/// payloads and PII never enter the receipt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProofRef {
    pub verifier_exit_code: i32,
    pub evidence_digest_hex: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MintRequest {
    pub building_id: String,
    pub prev_hash_hex: String,
    pub seq: u64,
    pub status: ShieldStatus,
    pub policy: PolicyDecision,
    pub payload_commitment_hex: String,
    pub jurisdiction: String,
    /// Git SHA (40 hex) or offline-bundle SHA-256 (64 hex).
    pub repo_head: String,
    pub issued_at: u64,
    pub expires_at: u64,
    /// 16 random bytes, hex. Uniqueness enforced per chain.
    pub nonce_hex: String,
    pub proof: Option<ProofRef>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShieldReceipt {
    pub schema_version: String,
    pub alg: String,
    pub building_id: String,
    pub prev_hash_hex: String,
    pub seq: u64,
    pub status: ShieldStatus,
    pub policy: PolicyDecision,
    pub payload_commitment_hex: String,
    pub jurisdiction: String,
    pub repo_head: String,
    pub issued_at: u64,
    pub expires_at: u64,
    pub nonce_hex: String,
    pub proof: Option<ProofRef>,
    pub signer_pubkey_hex: String,
    pub signer_key_id: String,
    pub signer_epoch: u64,
    pub signature_hex: String,
}

/// Pinned trust root for verification. Obtained out-of-band from
/// the building manifest / keystore, never from the receipt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrustedSigner {
    pub pubkey: [u8; 32],
    pub epoch: u64,
    pub valid_from: u64,
    pub valid_until: u64,
    pub revoked: bool,
}

impl TrustedSigner {
    pub fn key_id(&self) -> String {
        key_id_of(&self.pubkey)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShieldError {
    InvalidField(&'static str),
    ProvenWithoutProof,
    AllowWithoutProven,
    BlockedAuthMustFailClosed,
    UntrustedSigner,
    RevokedSigner,
    SignerEpochMismatch,
    OutsideTrustWindow,
    Expired,
    FutureIssued,
    BadSignature,
    ChainBroken(&'static str),
    DuplicateNonce,
}

impl std::fmt::Display for ShieldError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidField(name) => write!(f, "invalid field: {name}"),
            Self::ProvenWithoutProof => {
                write!(
                    f,
                    "PROVEN requires proof (verifier exit 0 + evidence digest)"
                )
            }
            Self::AllowWithoutProven => write!(f, "policy ALLOW requires status PROVEN"),
            Self::BlockedAuthMustFailClosed => {
                write!(f, "BLOCKED_AUTH requires policy DENY or FAIL_CLOSED")
            }
            Self::UntrustedSigner => write!(f, "signer does not match pinned trust root"),
            Self::RevokedSigner => write!(f, "signer epoch revoked"),
            Self::SignerEpochMismatch => write!(f, "signer epoch mismatch"),
            Self::OutsideTrustWindow => write!(f, "issued outside signer trust window"),
            Self::Expired => write!(f, "receipt expired"),
            Self::FutureIssued => write!(f, "receipt issued in the future"),
            Self::BadSignature => write!(f, "signature invalid (strict)"),
            Self::ChainBroken(why) => write!(f, "chain broken: {why}"),
            Self::DuplicateNonce => write!(f, "duplicate nonce in chain"),
        }
    }
}
impl std::error::Error for ShieldError {}

fn key_id_of(pubkey: &[u8; 32]) -> String {
    let digest = Sha256::digest(pubkey);
    hex::encode(&digest[..8])
}

fn is_lower_hex(s: &str, bytes: usize) -> bool {
    s.len() == bytes * 2
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn is_slug(s: &str) -> bool {
    // Wave128: "a--b" was a slug; consecutive dashes are not.
    !s.is_empty()
        && s.len() <= 64
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !s.starts_with('-')
        && !s.ends_with('-')
        && !s.contains("--")
}

fn is_jurisdiction_tag(s: &str) -> bool {
    // Wave128: "--" and "-A" were jurisdiction tags.
    (2..=16).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'-')
        && s.bytes().next().is_some_and(|b| b.is_ascii_alphanumeric())
        && s.bytes().last().is_some_and(|b| b.is_ascii_alphanumeric())
        && !s.contains("--")
}

fn validate_fields(req: &MintRequest) -> Result<(), ShieldError> {
    let MintRequest {
        building_id,
        prev_hash_hex,
        seq,
        status,
        policy,
        payload_commitment_hex,
        jurisdiction,
        repo_head,
        issued_at,
        expires_at,
        nonce_hex,
        proof,
    } = req;
    let (seq, status, policy, issued_at, expires_at) =
        (*seq, *status, *policy, *issued_at, *expires_at);
    if !is_slug(building_id) {
        return Err(ShieldError::InvalidField("building_id"));
    }
    if !is_lower_hex(prev_hash_hex, 32) {
        return Err(ShieldError::InvalidField("prev_hash_hex"));
    }
    if seq == 0 && *prev_hash_hex != "0".repeat(64) {
        return Err(ShieldError::InvalidField("prev_hash_hex genesis"));
    }
    if seq > 0 && *prev_hash_hex == "0".repeat(64) {
        return Err(ShieldError::InvalidField(
            "prev_hash_hex zero after genesis",
        ));
    }
    if !is_lower_hex(payload_commitment_hex, 32) {
        return Err(ShieldError::InvalidField("payload_commitment_hex"));
    }
    if !is_jurisdiction_tag(jurisdiction) {
        return Err(ShieldError::InvalidField("jurisdiction"));
    }
    if !is_lower_hex(repo_head, 20) && !is_lower_hex(repo_head, 32) {
        return Err(ShieldError::InvalidField("repo_head"));
    }
    if expires_at <= issued_at || expires_at - issued_at > MAX_VALIDITY_SECS {
        return Err(ShieldError::InvalidField("validity window"));
    }
    if !is_lower_hex(nonce_hex, 16) {
        return Err(ShieldError::InvalidField("nonce_hex"));
    }
    if let Some(p) = proof {
        if p.verifier_exit_code != 0 {
            return Err(ShieldError::InvalidField("proof.verifier_exit_code"));
        }
        if !is_lower_hex(&p.evidence_digest_hex, 32) {
            return Err(ShieldError::InvalidField("proof.evidence_digest_hex"));
        }
    }
    if status == ShieldStatus::Proven && proof.is_none() {
        return Err(ShieldError::ProvenWithoutProof);
    }
    // Wave128: a verifier-exit-0 proof attached to a
    // non-PROVEN status is a contradictory receipt.
    if status != ShieldStatus::Proven && proof.is_some() {
        return Err(ShieldError::InvalidField("proof on non-PROVEN status"));
    }
    if policy == PolicyDecision::Allow && status != ShieldStatus::Proven {
        return Err(ShieldError::AllowWithoutProven);
    }
    if status == ShieldStatus::BlockedAuth
        && !matches!(policy, PolicyDecision::Deny | PolicyDecision::FailClosed)
    {
        return Err(ShieldError::BlockedAuthMustFailClosed);
    }
    Ok(())
}

fn push_field(buf: &mut Vec<u8>, bytes: &[u8]) {
    buf.extend_from_slice(&(bytes.len() as u64).to_le_bytes());
    buf.extend_from_slice(bytes);
}

/// Canonical signing payload: domain-separated, length-prefixed,
/// every receipt field bound including signer identity.
pub fn shield_signing_payload(r: &ShieldReceipt) -> Vec<u8> {
    let mut p = Vec::new();
    p.extend_from_slice(b"cutecity/shield-receipt/v1\0");
    push_field(&mut p, r.schema_version.as_bytes());
    push_field(&mut p, r.alg.as_bytes());
    push_field(&mut p, r.building_id.as_bytes());
    push_field(&mut p, r.prev_hash_hex.as_bytes());
    p.extend_from_slice(&r.seq.to_le_bytes());
    push_field(&mut p, r.status.as_str().as_bytes());
    push_field(&mut p, r.policy.as_str().as_bytes());
    push_field(&mut p, r.payload_commitment_hex.as_bytes());
    push_field(&mut p, r.jurisdiction.as_bytes());
    push_field(&mut p, r.repo_head.as_bytes());
    p.extend_from_slice(&r.issued_at.to_le_bytes());
    p.extend_from_slice(&r.expires_at.to_le_bytes());
    push_field(&mut p, r.nonce_hex.as_bytes());
    match &r.proof {
        None => p.push(0),
        Some(proof) => {
            p.push(1);
            p.extend_from_slice(&proof.verifier_exit_code.to_le_bytes());
            push_field(&mut p, proof.evidence_digest_hex.as_bytes());
        }
    }
    push_field(&mut p, r.signer_pubkey_hex.as_bytes());
    push_field(&mut p, r.signer_key_id.as_bytes());
    p.extend_from_slice(&r.signer_epoch.to_le_bytes());
    p
}

/// Content address of a receipt; the next receipt's `prev_hash_hex`.
pub fn receipt_id(r: &ShieldReceipt) -> String {
    let mut h = Sha256::new();
    h.update(b"cutecity/shield-receipt-id/v1\0");
    h.update(shield_signing_payload(r));
    h.update(r.signature_hex.as_bytes());
    hex::encode(h.finalize())
}

/// PII-segregated payload commitment. Salt must be per-record,
/// at least 16 bytes, held outside the chain; shredding the salt
/// unlinks the commitment without breaking chain verification.
/// Low-entropy payloads with a leaked salt remain dictionary-
/// attackable: that residual risk is documented, not hidden.
pub fn commit_payload(building_id: &str, salt: &[u8], raw: &[u8]) -> Result<String, ShieldError> {
    if !is_slug(building_id) {
        return Err(ShieldError::InvalidField("building_id"));
    }
    if salt.len() < MIN_SALT_BYTES {
        return Err(ShieldError::InvalidField("salt too short"));
    }
    let mut h = Sha256::new();
    h.update(b"cutecity/commitment/v1\0");
    let mut buf = Vec::new();
    push_field(&mut buf, building_id.as_bytes());
    push_field(&mut buf, salt);
    push_field(&mut buf, raw);
    h.update(&buf);
    Ok(hex::encode(h.finalize()))
}

/// Mint with a caller-held signing key. Holding the key IS signer
/// authority; custody is the caller's seam (`ref-keystore`).
/// Prefer `Oracle::mint_shield`, which shares the gate identity.
pub fn mint_with_key(
    signing_key: &SigningKey,
    epoch: u64,
    req: MintRequest,
) -> Result<ShieldReceipt, ShieldError> {
    validate_fields(&req)?;
    let pubkey = signing_key.verifying_key().to_bytes();
    let mut receipt = ShieldReceipt {
        schema_version: SHIELD_SCHEMA.to_string(),
        alg: SHIELD_ALG.to_string(),
        building_id: req.building_id,
        prev_hash_hex: req.prev_hash_hex,
        seq: req.seq,
        status: req.status,
        policy: req.policy,
        payload_commitment_hex: req.payload_commitment_hex,
        jurisdiction: req.jurisdiction,
        repo_head: req.repo_head,
        issued_at: req.issued_at,
        expires_at: req.expires_at,
        nonce_hex: req.nonce_hex,
        proof: req.proof,
        signer_pubkey_hex: hex::encode(pubkey),
        signer_key_id: key_id_of(&pubkey),
        signer_epoch: epoch,
        signature_hex: String::new(),
    };
    let sig = signing_key.sign(&shield_signing_payload(&receipt));
    receipt.signature_hex = hex::encode(sig.to_bytes());
    Ok(receipt)
}

/// Verify against a pinned trust root at time `now` (unix secs).
/// Embedded signer material that differs from the pin rejects,
/// however valid the self-signature is.
pub fn verify_shield(
    r: &ShieldReceipt,
    trust: &TrustedSigner,
    now: u64,
) -> Result<(), ShieldError> {
    if r.schema_version != SHIELD_SCHEMA {
        return Err(ShieldError::InvalidField("schema_version"));
    }
    if r.alg != SHIELD_ALG {
        return Err(ShieldError::InvalidField("alg"));
    }
    validate_fields(&MintRequest {
        building_id: r.building_id.clone(),
        prev_hash_hex: r.prev_hash_hex.clone(),
        seq: r.seq,
        status: r.status,
        policy: r.policy,
        payload_commitment_hex: r.payload_commitment_hex.clone(),
        jurisdiction: r.jurisdiction.clone(),
        repo_head: r.repo_head.clone(),
        issued_at: r.issued_at,
        expires_at: r.expires_at,
        nonce_hex: r.nonce_hex.clone(),
        proof: r.proof.clone(),
    })?;
    if trust.revoked {
        return Err(ShieldError::RevokedSigner);
    }
    if r.signer_epoch != trust.epoch {
        return Err(ShieldError::SignerEpochMismatch);
    }
    if r.signer_pubkey_hex != hex::encode(trust.pubkey) || r.signer_key_id != trust.key_id() {
        return Err(ShieldError::UntrustedSigner);
    }
    if r.issued_at < trust.valid_from || r.issued_at > trust.valid_until {
        return Err(ShieldError::OutsideTrustWindow);
    }
    if now > r.expires_at {
        return Err(ShieldError::Expired);
    }
    if r.issued_at > now.saturating_add(MAX_CLOCK_SKEW_SECS) {
        return Err(ShieldError::FutureIssued);
    }
    // Wave128: uppercase signature hex is a malleated encoding
    // (receipt_id binds the hex text, so it forks identity).
    if !is_lower_hex(&r.signature_hex, 64) {
        return Err(ShieldError::InvalidField("signature_hex"));
    }
    let sig_bytes: [u8; 64] = hex::decode(&r.signature_hex)
        .map_err(|_| ShieldError::InvalidField("signature_hex"))?
        .try_into()
        .map_err(|_| ShieldError::InvalidField("signature_hex"))?;
    let vk = VerifyingKey::from_bytes(&trust.pubkey)
        .map_err(|_| ShieldError::InvalidField("trusted pubkey"))?;
    vk.verify_strict(
        &shield_signing_payload(r),
        &Signature::from_bytes(&sig_bytes),
    )
    .map_err(|_| ShieldError::BadSignature)
}

/// Verify a whole chain: every receipt pinned-verified, seq
/// contiguous from the first receipt, prev links exact, one
/// building, nonces unique, issued_at non-decreasing. A truncated
/// prefix verifies as a chain; anchoring the head externally is
/// what detects truncation (documented, not solved here).
pub fn verify_chain(
    receipts: &[ShieldReceipt],
    trust: &TrustedSigner,
    now: u64,
) -> Result<String, ShieldError> {
    if receipts.is_empty() {
        return Err(ShieldError::ChainBroken("empty chain"));
    }
    let mut nonces = HashSet::new();
    let mut prev_id: Option<String> = None;
    let mut prev_issued = 0u64;
    for (i, r) in receipts.iter().enumerate() {
        verify_shield(r, trust, now)?;
        if r.building_id != receipts[0].building_id {
            return Err(ShieldError::ChainBroken("building changed mid-chain"));
        }
        if i > 0 {
            if receipts[i - 1].seq.checked_add(1) != Some(r.seq) {
                return Err(ShieldError::ChainBroken("seq not contiguous"));
            }
            if Some(&r.prev_hash_hex) != prev_id.as_ref() {
                return Err(ShieldError::ChainBroken("prev link mismatch"));
            }
            if r.issued_at < prev_issued {
                return Err(ShieldError::ChainBroken("issued_at went backwards"));
            }
        }
        if !nonces.insert(r.nonce_hex.clone()) {
            return Err(ShieldError::DuplicateNonce);
        }
        prev_issued = r.issued_at;
        prev_id = Some(receipt_id(r));
    }
    Ok(prev_id.expect("non-empty chain checked above"))
}

// ---------------------------------------------------------------------------
// Building manifest + compliance lint
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Building {
    pub building_id: String,
    /// `owner/name`, or `UNKNOWN` (lint fails a REGISTRY manifest
    /// that still says UNKNOWN; an EXAMPLE may carry it).
    pub repo: String,
    pub signer_epoch: Option<u64>,
    pub data_region: String,
    pub owner: String,
    pub receipt_schema: String,
    pub signer_alg: String,
    pub zero_custody_user_keys: bool,
    pub pii_in_receipts: bool,
    pub privacy_boundary_doc: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BuildingManifest {
    pub schema_version: String,
    /// `EXAMPLE_NOT_REGISTRY` or `REGISTRY`. An example must never
    /// be mistaken for the production registry of record.
    pub status: String,
    pub buildings: Vec<Building>,
}

/// Compliance lint: returns every violation found (empty = pass).
/// Mechanical rules only; legal sufficiency stays UNKNOWN and is
/// counsel's call, not the linter's.
pub fn lint_building_manifest(m: &BuildingManifest) -> Vec<String> {
    let mut v = Vec::new();
    if m.schema_version != BUILDING_MANIFEST_SCHEMA {
        v.push(format!("schema_version must be {BUILDING_MANIFEST_SCHEMA}"));
    }
    let registry = match m.status.as_str() {
        "REGISTRY" => true,
        "EXAMPLE_NOT_REGISTRY" => false,
        _ => {
            v.push("status must be REGISTRY or EXAMPLE_NOT_REGISTRY".to_string());
            false
        }
    };
    if m.buildings.is_empty() {
        v.push("buildings must be non-empty".to_string());
    }
    let mut ids = HashSet::new();
    for b in &m.buildings {
        let id = &b.building_id;
        if !is_slug(id) {
            v.push(format!("{id}: building_id must be a slug"));
        }
        if !ids.insert(id.clone()) {
            v.push(format!("{id}: duplicate building_id"));
        }
        if b.repo == "UNKNOWN" {
            if registry {
                v.push(format!("{id}: repo UNKNOWN in REGISTRY manifest"));
            }
        } else if !(b.repo.split('/').count() == 2
            && b.repo.split('/').all(|part| {
                // Wave164: traversal/control/invisible repo parts.
                !part.is_empty()
                    && part != "."
                    && part != ".."
                    && part.trim() == part
                    && !part.chars().any(|c| {
                        c.is_control()
                            || c.is_whitespace()
                            || matches!(c,
                                '\u{00ad}' | '\u{034f}' | '\u{061c}' | '\u{115f}' | '\u{1160}'
                                | '\u{17b4}' | '\u{17b5}' | '\u{180e}'
                                | '\u{200b}'..='\u{200f}' | '\u{2028}' | '\u{2029}'
                                | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}'
                                | '\u{2800}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}'
                                | '\u{feff}' | '\u{ffa0}' | '\u{e0001}'
                                | '\u{e0020}'..='\u{e007f}' | '\u{e0100}'..='\u{e01ef}')
                    })
            }))
        {
            v.push(format!("{id}: repo must be owner/name"));
        }
        if registry && b.signer_epoch.is_none() {
            v.push(format!("{id}: signer_epoch required in REGISTRY manifest"));
        }
        if b.signer_epoch == Some(0) {
            v.push(format!("{id}: signer_epoch must be >= 1"));
        }
        if !is_jurisdiction_tag(&b.data_region) {
            v.push(format!("{id}: data_region must be a jurisdiction tag"));
        }
        if b.owner.trim().is_empty()
            || b.owner.trim() != b.owner
            || (registry && b.owner == "UNKNOWN")
        {
            v.push(format!("{id}: owner missing or UNKNOWN"));
        }
        if b.receipt_schema != SHIELD_SCHEMA {
            v.push(format!("{id}: receipt_schema must be {SHIELD_SCHEMA}"));
        }
        if b.signer_alg != SHIELD_ALG {
            v.push(format!(
                "{id}: signer_alg must be {SHIELD_ALG} (no HMAC/stub signers)"
            ));
        }
        if !b.zero_custody_user_keys {
            v.push(format!("{id}: zero_custody_user_keys must be true"));
        }
        if b.pii_in_receipts {
            v.push(format!("{id}: pii_in_receipts must be false"));
        }
        if b.privacy_boundary_doc.trim().is_empty()
            || b.privacy_boundary_doc.trim() != b.privacy_boundary_doc
        {
            v.push(format!("{id}: privacy_boundary_doc required"));
        }
    }
    v
}

pub fn lint_building_manifest_json(text: &str) -> Result<Vec<String>, ShieldError> {
    let manifest: BuildingManifest =
        serde_json::from_str(text).map_err(|_| ShieldError::InvalidField("manifest json"))?;
    Ok(lint_building_manifest(&manifest))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(seed: u8) -> SigningKey {
        SigningKey::from_bytes(&[seed; 32])
    }

    fn trust(k: &SigningKey) -> TrustedSigner {
        TrustedSigner {
            pubkey: k.verifying_key().to_bytes(),
            epoch: 1,
            valid_from: 0,
            valid_until: 4_000_000_000,
            revoked: false,
        }
    }

    fn req(status: ShieldStatus, policy: PolicyDecision) -> MintRequest {
        MintRequest {
            building_id: "lucidota-gate".to_string(),
            prev_hash_hex: "0".repeat(64),
            seq: 0,
            status,
            policy,
            payload_commitment_hex: "a".repeat(64),
            jurisdiction: "CA-BC".to_string(),
            repo_head: "b".repeat(40),
            issued_at: 1_800_000_000,
            expires_at: 1_900_000_000,
            nonce_hex: "c".repeat(32),
            proof: None,
        }
    }

    fn proof() -> ProofRef {
        ProofRef {
            verifier_exit_code: 0,
            evidence_digest_hex: "d".repeat(64),
        }
    }

    #[test]
    fn unknown_round_trip_verifies_against_pin() {
        let k = key(7);
        let r = mint_with_key(
            &k,
            1,
            req(ShieldStatus::Unknown, PolicyDecision::Quarantine),
        )
        .unwrap();
        verify_shield(&r, &trust(&k), 1_800_000_100).unwrap();
    }

    #[test]
    fn self_signed_proven_rejected_by_pin() {
        // The paste's critical hole: attacker key, valid self-sig.
        let attacker = key(9);
        let gate = key(7);
        let mut q = req(ShieldStatus::Proven, PolicyDecision::Allow);
        q.proof = Some(proof());
        let r = mint_with_key(&attacker, 1, q).unwrap();
        assert_eq!(
            verify_shield(&r, &trust(&gate), 1_800_000_100),
            Err(ShieldError::UntrustedSigner)
        );
    }

    #[test]
    fn proven_without_proof_unmintable() {
        let k = key(7);
        assert_eq!(
            mint_with_key(&k, 1, req(ShieldStatus::Proven, PolicyDecision::Allow)),
            Err(ShieldError::ProvenWithoutProof)
        );
        let mut q = req(ShieldStatus::Proven, PolicyDecision::Allow);
        q.proof = Some(ProofRef {
            verifier_exit_code: 1,
            evidence_digest_hex: "d".repeat(64),
        });
        assert!(mint_with_key(&k, 1, q).is_err());
    }

    #[test]
    fn allow_requires_proven_blocked_auth_fails_closed() {
        let k = key(7);
        assert_eq!(
            mint_with_key(&k, 1, req(ShieldStatus::Unknown, PolicyDecision::Allow)),
            Err(ShieldError::AllowWithoutProven)
        );
        assert_eq!(
            mint_with_key(
                &k,
                1,
                req(ShieldStatus::BlockedAuth, PolicyDecision::Quarantine)
            ),
            Err(ShieldError::BlockedAuthMustFailClosed)
        );
        mint_with_key(
            &k,
            1,
            req(ShieldStatus::BlockedAuth, PolicyDecision::FailClosed),
        )
        .unwrap();
    }

    #[test]
    fn tamper_revocation_expiry_epoch_reject() {
        let k = key(7);
        let r = mint_with_key(&k, 1, req(ShieldStatus::Unknown, PolicyDecision::Deny)).unwrap();
        let mut t = r.clone();
        t.jurisdiction = "EU".to_string();
        assert_eq!(
            verify_shield(&t, &trust(&k), 1_800_000_100),
            Err(ShieldError::BadSignature)
        );
        let mut revoked = trust(&k);
        revoked.revoked = true;
        assert_eq!(
            verify_shield(&r, &revoked, 1_800_000_100),
            Err(ShieldError::RevokedSigner)
        );
        assert_eq!(
            verify_shield(&r, &trust(&k), 1_900_000_001),
            Err(ShieldError::Expired)
        );
        let mut epoch2 = trust(&k);
        epoch2.epoch = 2;
        assert_eq!(
            verify_shield(&r, &epoch2, 1_800_000_100),
            Err(ShieldError::SignerEpochMismatch)
        );
    }

    #[test]
    fn hmac_stub_field_unrepresentable() {
        let k = key(7);
        let r = mint_with_key(&k, 1, req(ShieldStatus::Unknown, PolicyDecision::Deny)).unwrap();
        let mut v = serde_json::to_value(&r).unwrap();
        v["hmac_or_stub_used"] = serde_json::json!(false);
        assert!(serde_json::from_value::<ShieldReceipt>(v).is_err());
    }

    #[test]
    fn chain_links_nonce_and_fork() {
        let k = key(7);
        let r0 = mint_with_key(&k, 1, req(ShieldStatus::Unknown, PolicyDecision::Deny)).unwrap();
        let mut q1 = req(ShieldStatus::Unknown, PolicyDecision::Deny);
        q1.seq = 1;
        q1.prev_hash_hex = receipt_id(&r0);
        q1.nonce_hex = "e".repeat(32);
        q1.issued_at += 10;
        let r1 = mint_with_key(&k, 1, q1.clone()).unwrap();
        verify_chain(&[r0.clone(), r1.clone()], &trust(&k), 1_800_000_100).unwrap();
        // Fork: wrong prev.
        let mut fork = q1.clone();
        fork.prev_hash_hex = "f".repeat(64);
        let rf = mint_with_key(&k, 1, fork).unwrap();
        assert!(matches!(
            verify_chain(&[r0.clone(), rf], &trust(&k), 1_800_000_100),
            Err(ShieldError::ChainBroken(_))
        ));
        // Replay: same nonce.
        let mut replay = q1;
        replay.nonce_hex = "c".repeat(32);
        let rr = mint_with_key(&k, 1, replay).unwrap();
        assert_eq!(
            verify_chain(&[r0, rr], &trust(&k), 1_800_000_100),
            Err(ShieldError::DuplicateNonce)
        );
        let _ = r1;
    }

    #[test]
    fn commitment_boundary_and_salt_floor() {
        let salt_a = [1u8; 16];
        let c1 = commit_payload("lucidota-gate", &salt_a, b"bc").unwrap();
        let mut salt_b = [1u8; 16];
        salt_b[15] = b'b';
        let c2 = commit_payload("lucidota-gate", &salt_b, b"c").unwrap();
        assert_ne!(c1, c2);
        assert!(commit_payload("lucidota-gate", b"short", b"x").is_err());
        // Cross-building replay: same salt+payload, other building.
        let c3 = commit_payload("other-building", &salt_a, b"bc").unwrap();
        assert_ne!(c1, c3);
    }

    #[test]
    fn field_validation_rejects_paste_shapes() {
        let k = key(7);
        let mut q = req(ShieldStatus::Unknown, PolicyDecision::Deny);
        q.building_id = "Lucidota Gate!".to_string();
        assert!(mint_with_key(&k, 1, q).is_err());
        let mut q = req(ShieldStatus::Unknown, PolicyDecision::Deny);
        q.prev_hash_hex = "not-hex".to_string();
        assert!(mint_with_key(&k, 1, q).is_err());
        let mut q = req(ShieldStatus::Unknown, PolicyDecision::Deny);
        q.jurisdiction = "ca-bc".to_string();
        assert!(mint_with_key(&k, 1, q).is_err());
    }

    #[test]
    fn manifest_lint_pass_and_violations() {
        let good = BuildingManifest {
            schema_version: BUILDING_MANIFEST_SCHEMA.to_string(),
            status: "EXAMPLE_NOT_REGISTRY".to_string(),
            buildings: vec![Building {
                building_id: "lucidota-gate".to_string(),
                repo: "mfspxz/lucidota-organelles".to_string(),
                signer_epoch: None,
                data_region: "CA-BC".to_string(),
                owner: "UNKNOWN".to_string(),
                receipt_schema: SHIELD_SCHEMA.to_string(),
                signer_alg: SHIELD_ALG.to_string(),
                zero_custody_user_keys: true,
                pii_in_receipts: false,
                privacy_boundary_doc: "docs/PRIVACY_BOUNDARY.md".to_string(),
            }],
        };
        assert!(lint_building_manifest(&good).is_empty());
        let mut bad = good.clone();
        bad.status = "REGISTRY".to_string();
        bad.buildings[0].signer_alg = "hmac-sha256".to_string();
        bad.buildings[0].pii_in_receipts = true;
        bad.buildings.push(bad.buildings[0].clone());
        let violations = lint_building_manifest(&bad);
        // REGISTRY owner UNKNOWN, epoch missing, alg, pii, duplicate id.
        assert!(violations.len() >= 5, "{violations:?}");
    }

    #[test]
    fn repo_building_manifest_lints_clean() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../docs/BUILDING_MANIFEST.json"
        );
        let text = std::fs::read_to_string(path).expect("building manifest present");
        let violations = lint_building_manifest_json(&text).unwrap();
        assert!(violations.is_empty(), "{violations:?}");
    }
}
