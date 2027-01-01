// IMPLEMENTS: DEVSTRAL_PULL_AUDIT.md Pull #10 (Willow — blind provenance)
//! Willow — Blind provenance tokens for the LUCIDOTA keystore.
//!
//! Cryptographic provenance for messages: proves a message was seen by a
//! specific signer without revealing message content to third parties.
//! Adapted for integration with pt-keystore's key hierarchy.

use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::time::{SystemTime, UNIX_EPOCH};

/// A provenanced message — content-hashed with an attestation signature.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProvenancedMessage {
    /// Hex-encoded Ed25519 signature (64 bytes → 128 hex chars).
    pub attestation_hex: String,
    /// Hex-encoded attester public key (32 bytes → 64 hex chars).
    pub attester_pubkey_hex: String,
    /// The message content itself (for simplicity — real Willow blinds this).
    pub message: Vec<u8>,
    /// Unix timestamp (seconds).
    pub timestamp: i64,
    /// Epoch number for key rotation.
    pub epoch: u64,
}

/// Willow provenance engine — issues and verifies provenance tokens.
pub struct WillowProvenance {
    /// Current signing key.
    signing_key: SigningKey,
    /// Epoch keys for rotation (epoch → key).
    epoch_keys: HashMap<u64, SigningKey>,
    /// Current epoch.
    current_epoch: u64,
}

impl WillowProvenance {
    /// Create a new Willow provenance engine with a fresh key.
    pub fn new() -> Self {
        let signing_key = SigningKey::generate(&mut rand_core::OsRng);
        let mut epoch_keys = HashMap::new();
        epoch_keys.insert(0, signing_key.clone());
        Self {
            signing_key,
            epoch_keys,
            current_epoch: 0,
        }
    }

    /// Create from an existing 32-byte seed.
    pub fn from_seed(seed: [u8; 32]) -> Self {
        let signing_key = SigningKey::from_bytes(&seed);
        let mut epoch_keys = HashMap::new();
        epoch_keys.insert(0, signing_key.clone());
        Self {
            signing_key,
            epoch_keys,
            current_epoch: 0,
        }
    }

    /// Get the current public key as hex.
    pub fn pubkey_hex(&self) -> String {
        hex::encode(self.signing_key.verifying_key().to_bytes())
    }

    /// Issue a provenance token for a message.
    /// The token proves the message was seen by this engine. The
    /// signature binds epoch and timestamp as well as the message
    /// (row 5): neither field can be rewritten after issuance.
    pub fn issue(&self, message: &[u8]) -> ProvenancedMessage {
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;
        let sig = self
            .signing_key
            .sign(&signing_payload(self.current_epoch, timestamp, message));

        ProvenancedMessage {
            attestation_hex: hex::encode(sig.to_bytes()),
            attester_pubkey_hex: self.pubkey_hex(),
            message: message.to_vec(),
            timestamp,
            epoch: self.current_epoch,
        }
    }

    /// This engine's epoch public keys as a trust-root set, for
    /// verifiers that pin this engine out-of-band. Production
    /// enrollment of those roots is a custody decision (Zack);
    /// nothing here enrolls a key by itself.
    pub fn trust_roots(&self) -> WillowTrust {
        let mut trust = WillowTrust::new();
        for (epoch, key) in &self.epoch_keys {
            trust.roots.insert(*epoch, key.verifying_key().to_bytes());
        }
        trust
    }

    /// Verify a provenance token against pinned trust roots (row 5).
    ///
    /// The previous shape took the attester public key from the token
    /// itself, so any self-attested token verified — that is not
    /// provenance. Now: the token's epoch must be pinned in `trust`
    /// and not revoked, the token's claimed attester must equal the
    /// pinned key for that epoch, the timestamp must be inside the
    /// accepted window around `now`, and the signature must verify
    /// under the *pinned* key over the epoch/timestamp/message-bound
    /// payload. Token-carried key material is never trusted.
    pub fn verify(
        token: &ProvenancedMessage,
        trust: &WillowTrust,
        now: i64,
    ) -> Result<(), WillowError> {
        // Wave123: canonical lowercase hex only, bounded message,
        // no pre-epoch timestamps.
        fn canonical_hex(s: &str, hex_len: usize) -> bool {
            s.len() == hex_len
                && s.bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        }
        if !canonical_hex(&token.attester_pubkey_hex, 64) {
            return Err(WillowError::BadKey);
        }
        if !canonical_hex(&token.attestation_hex, 128) || token.message.len() > 1_000_000 {
            return Err(WillowError::BadSignature);
        }
        if token.timestamp < 0 || now < 0 {
            return Err(WillowError::StaleTimestamp);
        }
        let pinned = trust
            .roots
            .get(&token.epoch)
            .ok_or(WillowError::UnpinnedEpoch)?;
        if trust.revoked_epochs.contains(&token.epoch) {
            return Err(WillowError::RevokedEpoch);
        }
        let claimed: [u8; 32] = hex::decode(&token.attester_pubkey_hex)
            .map_err(|_| WillowError::BadKey)?
            .as_slice()
            .try_into()
            .map_err(|_| WillowError::BadKey)?;
        if &claimed != pinned {
            return Err(WillowError::AttesterMismatch);
        }
        if token.timestamp > now.saturating_add(trust.max_future_skew_secs) {
            return Err(WillowError::FutureTimestamp);
        }
        if let Some(max_age) = trust.max_age_secs {
            if token.timestamp < now.saturating_sub(max_age) {
                return Err(WillowError::StaleTimestamp);
            }
        }
        let sig_bytes: [u8; 64] = hex::decode(&token.attestation_hex)
            .map_err(|_| WillowError::BadSignature)?
            .as_slice()
            .try_into()
            .map_err(|_| WillowError::BadSignature)?;
        let vk = VerifyingKey::from_bytes(pinned).map_err(|_| WillowError::BadKey)?;
        let sig = Signature::from_bytes(&sig_bytes);
        if vk.is_weak() {
            return Err(WillowError::BadKey);
        }
        vk.verify_strict(
            &signing_payload(token.epoch, token.timestamp, &token.message),
            &sig,
        )
        .map_err(|_| WillowError::BadSignature)
    }

    /// Rotate to a new epoch key.
    pub fn rotate_epoch(&mut self) -> u64 {
        self.current_epoch = self.current_epoch.saturating_add(1);
        let new_key = SigningKey::generate(&mut rand_core::OsRng);
        self.epoch_keys.insert(self.current_epoch, new_key.clone());
        self.signing_key = new_key;
        self.current_epoch
    }
}

/// Domain-separated payload actually signed: epoch and timestamp are
/// inside the signature, so neither can be edited post-issuance.
/// (Pre-row-5 tokens signed the bare message and no longer verify —
/// an explicit break, not a silent one.)
fn signing_payload(epoch: u64, timestamp: i64, message: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(32 + message.len());
    out.extend_from_slice(b"lucidota-willow-v2\0");
    out.extend_from_slice(&epoch.to_be_bytes());
    out.extend_from_slice(&timestamp.to_be_bytes());
    out.extend_from_slice(&(message.len() as u64).to_be_bytes());
    out.extend_from_slice(message);
    out
}

/// Pinned trust roots for Willow verification: epoch → attester
/// public key, enrolled out-of-band by the operator (custody is
/// Zack's call; this type only carries the pins). Defaults: tokens
/// older than 7 days are stale, timestamps more than 300s in the
/// future are refused; both are caller-adjustable policy, and
/// `max_age_secs: None` accepts historical tokens of any age.
#[derive(Debug, Clone)]
pub struct WillowTrust {
    roots: HashMap<u64, [u8; 32]>,
    revoked_epochs: HashSet<u64>,
    pub max_age_secs: Option<i64>,
    pub max_future_skew_secs: i64,
}

impl WillowTrust {
    pub fn new() -> Self {
        Self {
            roots: HashMap::new(),
            revoked_epochs: HashSet::new(),
            max_age_secs: Some(7 * 24 * 3600),
            max_future_skew_secs: 300,
        }
    }

    /// Pin `pubkey_hex` as the attester key for `epoch`.
    pub fn pin(&mut self, epoch: u64, pubkey_hex: &str) -> Result<(), WillowError> {
        // Wave123: canonical lowercase hex, strong keys only.
        if pubkey_hex.len() != 64
            || !pubkey_hex
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err(WillowError::BadKey);
        }
        let key: [u8; 32] = hex::decode(pubkey_hex)
            .map_err(|_| WillowError::BadKey)?
            .as_slice()
            .try_into()
            .map_err(|_| WillowError::BadKey)?;
        // Reject non-curve/weak points at enrollment, not verify.
        let vk = VerifyingKey::from_bytes(&key).map_err(|_| WillowError::BadKey)?;
        if vk.is_weak() {
            return Err(WillowError::BadKey);
        }
        self.roots.insert(epoch, key);
        Ok(())
    }

    /// Revoke an epoch: its tokens refuse even if pinned and signed.
    pub fn revoke_epoch(&mut self, epoch: u64) {
        self.revoked_epochs.insert(epoch);
    }
}

impl Default for WillowTrust {
    fn default() -> Self {
        Self::new()
    }
}

impl Default for WillowProvenance {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum WillowError {
    #[error("bad public key")]
    BadKey,
    #[error("signature verification failed")]
    BadSignature,
    #[error("invalid epoch")]
    InvalidEpoch,
    #[error("epoch not pinned in trust roots")]
    UnpinnedEpoch,
    #[error("epoch revoked")]
    RevokedEpoch,
    #[error("attester does not match pinned trust root")]
    AttesterMismatch,
    #[error("timestamp outside accepted window (stale)")]
    StaleTimestamp,
    #[error("timestamp outside accepted window (future)")]
    FutureTimestamp,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now() -> i64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64
    }

    #[test]
    fn provenance_token_verifies_against_pinned_root() {
        let willow = WillowProvenance::from_seed([0xAA; 32]);
        let token = willow.issue(b"anchor this receipt at block 847321");
        assert!(WillowProvenance::verify(&token, &willow.trust_roots(), now()).is_ok());
    }

    /// Row 5 exit: a forged self-attested token fails closed. An
    /// attacker engine signs with its own key and carries its own
    /// pubkey in the token; against the real pinned root it refuses,
    /// and against an empty trust set it refuses too.
    #[test]
    fn forged_self_attested_token_fails_closed() {
        let real = WillowProvenance::from_seed([0xAA; 32]);
        let attacker = WillowProvenance::from_seed([0xBB; 32]);
        let forged = attacker.issue(b"anchor this receipt at block 847321");
        assert_eq!(
            WillowProvenance::verify(&forged, &real.trust_roots(), now()),
            Err(WillowError::AttesterMismatch)
        );
        assert_eq!(
            WillowProvenance::verify(&forged, &WillowTrust::new(), now()),
            Err(WillowError::UnpinnedEpoch)
        );
        // Negative control: the real token verifies under the same roots.
        let genuine = real.issue(b"anchor this receipt at block 847321");
        assert!(WillowProvenance::verify(&genuine, &real.trust_roots(), now()).is_ok());
    }

    #[test]
    fn tampered_message_epoch_and_timestamp_fail() {
        let willow = WillowProvenance::from_seed([0xAA; 32]);
        let trust = willow.trust_roots();
        let token = willow.issue(b"original message");
        let mut t = token.clone();
        t.message = b"EVIL MESSAGE".to_vec();
        assert!(WillowProvenance::verify(&t, &trust, now()).is_err());
        // Epoch is inside the signature and must be pinned.
        let mut t = token.clone();
        t.epoch = 99;
        assert_eq!(
            WillowProvenance::verify(&t, &trust, now()),
            Err(WillowError::UnpinnedEpoch)
        );
        // Timestamp is inside the signature: editing it breaks the sig
        // even inside the accepted window.
        let mut t = token.clone();
        t.timestamp -= 60;
        assert_eq!(
            WillowProvenance::verify(&t, &trust, now()),
            Err(WillowError::BadSignature)
        );
    }

    #[test]
    fn stale_future_and_revoked_refuse() {
        let willow = WillowProvenance::from_seed([0xAA; 32]);
        let token = willow.issue(b"msg");
        let trust = willow.trust_roots();
        // Stale: verify 8 days later under the default 7-day window.
        assert_eq!(
            WillowProvenance::verify(&token, &trust, token.timestamp + 8 * 24 * 3600),
            Err(WillowError::StaleTimestamp)
        );
        // Historical mode (max_age None) accepts the same old token.
        let mut historical = trust.clone();
        historical.max_age_secs = None;
        assert!(
            WillowProvenance::verify(&token, &historical, token.timestamp + 8 * 24 * 3600).is_ok()
        );
        // Future: verify an hour before issuance (> 300s skew).
        assert_eq!(
            WillowProvenance::verify(&token, &trust, token.timestamp - 3600),
            Err(WillowError::FutureTimestamp)
        );
        // Revoked epoch refuses despite valid pin + signature.
        let mut revoked = trust.clone();
        revoked.revoke_epoch(token.epoch);
        assert_eq!(
            WillowProvenance::verify(&token, &revoked, now()),
            Err(WillowError::RevokedEpoch)
        );
    }

    #[test]
    fn different_signer_claim_fails() {
        let a = WillowProvenance::from_seed([1u8; 32]);
        let b = WillowProvenance::from_seed([2u8; 32]);
        let token = a.issue(b"msg");
        let mut fake = token;
        fake.attester_pubkey_hex = b.pubkey_hex();
        assert!(WillowProvenance::verify(&fake, &a.trust_roots(), now()).is_err());
    }

    #[test]
    fn provenance_is_deterministic_for_fixed_message() {
        let w1 = WillowProvenance::from_seed([0x42; 32]);
        let w2 = WillowProvenance::from_seed([0x42; 32]);
        let t1 = w1.issue(b"test");
        let t2 = w2.issue(b"test");
        assert_eq!(t1.attester_pubkey_hex, t2.attester_pubkey_hex);
        // Same seed + message + second -> same attestation; across a
        // second boundary the bound timestamp legitimately differs.
        if t1.timestamp == t2.timestamp {
            assert_eq!(t1.attestation_hex, t2.attestation_hex);
        }
    }

    #[test]
    fn epoch_rotation_changes_key_and_old_epoch_still_verifies() {
        let mut w = WillowProvenance::from_seed([9u8; 32]);
        let pk0 = w.pubkey_hex();
        let old_token = w.issue(b"before rotation");
        w.rotate_epoch();
        let pk1 = w.pubkey_hex();
        assert_ne!(pk0, pk1, "epoch rotation must change the signing key");
        assert_eq!(w.current_epoch, 1);
        // Historical epoch-0 token verifies against the rotated
        // engine's full root set; new token is epoch 1.
        let trust = w.trust_roots();
        assert!(WillowProvenance::verify(&old_token, &trust, now()).is_ok());
        let new_token = w.issue(b"after rotation");
        assert_eq!(new_token.epoch, 1);
        assert!(WillowProvenance::verify(&new_token, &trust, now()).is_ok());
        // A root set pinned only for epoch 1 refuses the epoch-0 token.
        let mut only_new = WillowTrust::new();
        only_new.pin(1, &pk1).unwrap();
        assert_eq!(
            WillowProvenance::verify(&old_token, &only_new, now()),
            Err(WillowError::UnpinnedEpoch)
        );
    }
}
