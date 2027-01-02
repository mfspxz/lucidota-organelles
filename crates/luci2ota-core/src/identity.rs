//! Principal identity & pinned cryptographic trust anchor.
//!
//! SECURITY INVARIANT (closes M1 self-asserted trust):
//! Verification NEVER trusts a public key embedded inside an untrusted envelope.
//! Every `DeviceId` maps to a pinned `VerifyingKey` and `PrincipalKind` inside
//! `KeyRegistry`. An agent running on the same host cannot spoof `HumanDevice`
//! unless it possesses the human device's private signing key.

use crate::clock::DeviceId;
use ed25519_dalek::{Signature, Verifier, VerifyingKey};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use thiserror::Error;

/// Cryptographically attested actor category for a registered key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PrincipalKind {
    /// Physical operator-held key (OS keychain / hardware-backed).
    Operator,
    /// Autonomous or tool-calling delegated agent key (strictly separated from operator keys).
    DelegatedAgent,
    /// Deterministic system service (intake daemon, watcher, scheduler, ETL).
    SystemService,
    /// External webhook, peer, or unauthenticated import (lowest trust tier).
    UntrustedOrigin,
}

/// Format/bidi/separator characters that mint lookalike identities
/// without being `char::is_control` (Wave164: completed with the
/// variation selectors supplement U+E0100..=U+E01EF).
pub(crate) fn is_invisible(c: char) -> bool {
    matches!(c,
        '\u{00ad}' | '\u{034f}' | '\u{061c}' | '\u{115f}' | '\u{1160}'
        | '\u{17b4}' | '\u{17b5}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
        | '\u{2028}' | '\u{2029}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}'
        | '\u{2800}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}'
        | '\u{e0001}' | '\u{e0020}'..='\u{e007f}' | '\u{e0100}'..='\u{e01ef}')
}

/// Canonical identity: non-blank, unpadded, bounded, no
/// control/invisible characters. Padded/invisible spellings are
/// distinct map keys, so they must never enter a registry.
pub(crate) fn is_canonical_id(s: &str) -> bool {
    !s.is_empty()
        && s.chars().count() <= 256
        && s.trim() == s
        && !s.chars().any(|c| c.is_control() || is_invisible(c))
}

/// Speaker identifier (UUID string or opaque principal handle).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct SpeakerId(pub String);

impl SpeakerId {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }
}

/// Origin metadata recorded on every sealed evidence box.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OriginMeta {
    pub speaker_id: SpeakerId,
    /// Network address or local transport tag (e.g., `"127.0.0.1"`, `"tailscale:100.64.0.4"`, `"offline"`).
    pub source_ip: String,
    /// Free-form capture channel (e.g., `"chat-ui"`, `"voice-drop"`, `"watcher-email"`).
    pub channel: String,
}

/// Errors produced during trust-anchor lookup or signature verification.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum IdentityError {
    #[error("device `{0}` is not registered in the pinned KeyRegistry")]
    UnknownDevice(DeviceId),
    #[error("device `{0}` key has been revoked")]
    RevokedDevice(DeviceId),
    #[error("missing signature for registered device `{0}`")]
    MissingSignature(DeviceId),
    #[error("malformed signature bytes: {0}")]
    MalformedSignature(String),
    #[error("Ed25519 signature verification failed for device `{0}`")]
    InvalidSignature(DeviceId),
    #[error("device `{0}` is already registered; re-registration is a governed operation, never a silent overwrite")]
    AlreadyRegistered(DeviceId),
    #[error(
        "device id is not canonical (blank, padded, oversize, or control/invisible characters)"
    )]
    InvalidDeviceId,
}

#[derive(Debug, Clone)]
struct RegisteredDevice {
    verifying_key: VerifyingKey,
    principal: PrincipalKind,
    revoked: bool,
}

/// Caller-pinned trust store mapping `DeviceId -> (VerifyingKey, PrincipalKind)`.
#[derive(Debug, Default, Clone)]
pub struct KeyRegistry {
    devices: BTreeMap<DeviceId, RegisteredDevice>,
}

impl KeyRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Pin a device's public key and principal category in the trust store.
    ///
    /// Governed operation (formal-model finding F-2): registering an
    /// identity that is ALREADY present is rejected with
    /// [`IdentityError::AlreadyRegistered`] — a pinned key is never
    /// silently overwritten and a revocation is never silently cleared
    /// by re-registration. Key rotation means a new identity, or an
    /// operator ceremony outside this type.
    pub fn register(
        &mut self,
        device_id: DeviceId,
        verifying_key: VerifyingKey,
        principal: PrincipalKind,
    ) -> Result<(), IdentityError> {
        // Wave164: blank/padded/invisible device ids could be pinned.
        if !is_canonical_id(&device_id.0) {
            return Err(IdentityError::InvalidDeviceId);
        }
        if self.devices.contains_key(&device_id) {
            return Err(IdentityError::AlreadyRegistered(device_id));
        }
        self.devices.insert(
            device_id,
            RegisteredDevice {
                verifying_key,
                principal,
                revoked: false,
            },
        );
        Ok(())
    }

    /// Revoke a previously registered device (e.g., lost or compromised laptop/phone).
    pub fn revoke(&mut self, device_id: &DeviceId) -> bool {
        if let Some(entry) = self.devices.get_mut(device_id) {
            entry.revoked = true;
            true
        } else {
            false
        }
    }

    /// Verify a signature against the pinned key for `device_id` and return its
    /// registry-attested `PrincipalKind`.
    pub fn verify_device(
        &self,
        device_id: &DeviceId,
        message: &[u8],
        signature_hex: Option<&str>,
    ) -> Result<PrincipalKind, IdentityError> {
        let entry = self
            .devices
            .get(device_id)
            .ok_or_else(|| IdentityError::UnknownDevice(device_id.clone()))?;

        if entry.revoked {
            return Err(IdentityError::RevokedDevice(device_id.clone()));
        }

        let sig_hex =
            signature_hex.ok_or_else(|| IdentityError::MissingSignature(device_id.clone()))?;
        // Wave164: uppercase signature hex is a malleated spelling.
        if sig_hex.len() != 128
            || !sig_hex
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err(IdentityError::MalformedSignature(
                "signature must be 128 lowercase hex chars".to_string(),
            ));
        }
        let sig_bytes =
            hex::decode(sig_hex).map_err(|e| IdentityError::MalformedSignature(e.to_string()))?;
        let sig = Signature::from_slice(&sig_bytes)
            .map_err(|e| IdentityError::MalformedSignature(e.to_string()))?;

        entry
            .verifying_key
            .verify(message, &sig)
            .map_err(|_| IdentityError::InvalidSignature(device_id.clone()))?;

        Ok(entry.principal)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

    fn key(seed: u8) -> SigningKey {
        SigningKey::from_bytes(&[seed; 32])
    }

    /// Negative control (WAVE4-5 merge prep): re-registration must never
    /// overwrite a pinned key nor clear a revocation (F-2).
    #[test]
    fn reregister_after_revoke_is_rejected_and_revocation_sticks() {
        let dev = DeviceId("dev-1".into());
        let mut reg = KeyRegistry::new();
        reg.register(dev.clone(), key(1).verifying_key(), PrincipalKind::Operator)
            .unwrap();
        // Duplicate registration (attacker key, same id) rejected pre-revoke.
        assert_eq!(
            reg.register(dev.clone(), key(2).verifying_key(), PrincipalKind::Operator),
            Err(IdentityError::AlreadyRegistered(dev.clone()))
        );
        assert!(reg.revoke(&dev));
        // Re-register after revoke still rejected; revocation not cleared.
        assert_eq!(
            reg.register(dev.clone(), key(2).verifying_key(), PrincipalKind::Operator),
            Err(IdentityError::AlreadyRegistered(dev.clone()))
        );
        let sig = key(1).sign(b"msg");
        assert_eq!(
            reg.verify_device(&dev, b"msg", Some(&hex::encode(sig.to_bytes()))),
            Err(IdentityError::RevokedDevice(dev.clone()))
        );
        // Attacker key never became the pin: fresh registry sanity + unknown device.
        assert_eq!(
            reg.verify_device(&DeviceId("ghost".into()), b"msg", None),
            Err(IdentityError::UnknownDevice(DeviceId("ghost".into())))
        );
    }

    #[test]
    fn pinned_key_verifies_and_wrong_key_fails() {
        let dev = DeviceId("dev-2".into());
        let mut reg = KeyRegistry::new();
        reg.register(
            dev.clone(),
            key(3).verifying_key(),
            PrincipalKind::DelegatedAgent,
        )
        .unwrap();
        let good = hex::encode(key(3).sign(b"m").to_bytes());
        assert_eq!(
            reg.verify_device(&dev, b"m", Some(&good)),
            Ok(PrincipalKind::DelegatedAgent)
        );
        let bad = hex::encode(key(4).sign(b"m").to_bytes());
        assert_eq!(
            reg.verify_device(&dev, b"m", Some(&bad)),
            Err(IdentityError::InvalidSignature(dev))
        );
    }
}
