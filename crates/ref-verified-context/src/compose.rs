//! pt-compose — the pt crypto-infrastructure trio, composed.
//!
//! The three recovered crates were built for each other but never wired:
//!
//! - **pt-forged** produces `GateVerdict`s that "THE ORACLE consumes", and
//!   its provenance story is documentary — module headers asserting a forge
//!   chain and a PoUW ledger token. Nothing in the crate lets a consumer
//!   verify that a verdict is authentic, or detect one that was altered
//!   after the gate produced it.
//! - **pt-contracts**' VM trusts `ExecutionContext.kernel_signature_valid`,
//!   a bool the CALLER asserts. Its own design says the flag is sound only
//!   if the caller actually verified the kernel signature — but no caller
//!   existed in the recovered tree.
//! - **pt-keystore** is the estate's key custody: the natural signer for
//!   the first gap and the natural verifier for the second.
//!
//! This crate is that wiring. It changes none of the three crates' own
//! behaviour; it composes them:
//!
//! 1. `sign_verdict` / `verify_signed_verdict` — a gate verdict,
//!    canonically serialized, signed by a keystore role key. Verification
//!    re-checks the signature over the exact bytes and only then parses
//!    the verdict back out.
//! 2. `verified_context` — an `ExecutionContext` whose
//!    `kernel_signature_valid` is the outcome of a real Ed25519
//!    verification of the kernel signature against a keystore-held pubkey.
//!    The VM then executes exactly as designed — but the bool is earned.

use ed25519_dalek::{Signature, VerifyingKey};
use pt_contracts::ExecutionContext;
use pt_forged::{ClaimClass, GateVerdict, StatusClass};
use pt_keystore::{KeyRole, Keystore};
use serde::{Deserialize, Serialize};

#[derive(Debug, thiserror::Error)]
pub enum ComposeError {
    #[error("keystore: {0}")]
    Keystore(#[from] pt_keystore::KeystoreError),
    #[error("serde: {0}")]
    Serde(String),
    #[error("bad hex in signed artifact: {0}")]
    BadHex(String),
    #[error("bad key or signature encoding")]
    BadKeyMaterial,
    #[error("signature does not verify — artifact was altered or signed by another key")]
    SignatureInvalid,
    #[error("signer is not the pinned trust root for this role")]
    UnpinnedSigner,
}

/// A pt-forged gate verdict signed by a pt-keystore role key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SignedVerdict {
    /// Canonical JSON of the `GateVerdict` — the exact bytes that were signed.
    pub verdict_json: String,
    /// Which keystore role signed it.
    pub signer_role: KeyRole,
    /// The signer's public key, hex.
    pub signer_pubkey: String,
    /// Ed25519 signature over `verdict_json` bytes, hex.
    pub signature: String,
}

/// Run nothing, change nothing: take a verdict the gate already produced
/// and sign it with a keystore key.
///
/// DEPRECATED (Q10 consumer audit 2026-12-26): zero production
/// consumers estate-wide (only this crate's tests and frozen
/// snapshots of it). The legacy form binds no purpose/caller/op/
/// expiry, so a signature replays across contexts. Use
/// [`sign_verdict_bound`] + [`verify_signed_verdict_bound_pinned`].
#[deprecated(
    since = "1.0.0",
    note = "unbound verdict signature replays across contexts; use sign_verdict_bound"
)]
pub fn sign_verdict(
    ks: &Keystore,
    role: KeyRole,
    verdict: &GateVerdict,
) -> Result<SignedVerdict, ComposeError> {
    validate_verdict(verdict)?;
    let verdict_json =
        serde_json::to_string(verdict).map_err(|e| ComposeError::Serde(e.to_string()))?;
    if verdict_json.len() > MAX_VERDICT_JSON {
        return Err(ComposeError::Serde(
            "verdict_json exceeds 1000000 bytes".into(),
        ));
    }
    let sig = ks.sign(role, verdict_json.as_bytes())?;
    Ok(SignedVerdict {
        verdict_json,
        signer_role: role,
        signer_pubkey: hex::encode(ks.pubkey(role)?.to_bytes()),
        signature: hex::encode(sig.to_bytes()),
    })
}

/// Verify a signed verdict: the signature must check out against the
/// enclosed pubkey over the exact enclosed bytes; only then is the
/// verdict parsed and returned. A tampered verdict fails here, not at
/// some later consumer.
///
/// DEPRECATED (Q10): self-asserted signer pubkey, no pinned trust
/// root, no binding/freshness check — a widened-scope verdict minted
/// anywhere verifies here. Authorization must use
/// [`verify_signed_verdict_bound_pinned`] (host form: the `vc`
/// organelle's `verify_signed_verdict_bound` op). Zero production
/// consumers found estate-wide 2026-12-26.
#[deprecated(
    since = "1.0.0",
    note = "unpinned, unbound verification; use verify_signed_verdict_bound_pinned"
)]
pub fn verify_signed_verdict(sv: &SignedVerdict) -> Result<GateVerdict, ComposeError> {
    check_packet(&sv.signer_pubkey, &sv.signature, &sv.verdict_json)?;
    let pk_bytes: [u8; 32] = hex::decode(&sv.signer_pubkey)
        .map_err(|e| ComposeError::BadHex(e.to_string()))?
        .as_slice()
        .try_into()
        .map_err(|_| ComposeError::BadKeyMaterial)?;
    let sig_bytes: [u8; 64] = hex::decode(&sv.signature)
        .map_err(|e| ComposeError::BadHex(e.to_string()))?
        .as_slice()
        .try_into()
        .map_err(|_| ComposeError::BadKeyMaterial)?;
    let vk = check_strong_key(&pk_bytes)?;
    let sig = Signature::from_bytes(&sig_bytes);
    vk.verify_strict(sv.verdict_json.as_bytes(), &sig)
        .map_err(|_| ComposeError::SignatureInvalid)?;
    parse_verdict_strict(&sv.verdict_json)
}

/// Build an `ExecutionContext` for pt-contracts whose
/// `kernel_signature_valid` is EARNED: the kernel signature is verified
/// against the keystore pubkey for `role` over `kernel_msg`. If the
/// signature is wrong, the context honestly carries `false` and the VM
/// will refuse signature-gated scripts — the caller never gets to just
/// assert the flag.
pub fn verified_context(
    ks: &Keystore,
    role: KeyRole,
    kernel_msg: &[u8],
    kernel_sig: &[u8; 64],
    block_height: u64,
    block_timestamp: u64,
    confirmations: u64,
) -> Result<ExecutionContext, ComposeError> {
    let vk = ks.pubkey(role)?;
    let sig = Signature::from_bytes(kernel_sig);
    let valid = !vk.is_weak() && vk.verify_strict(kernel_msg, &sig).is_ok();
    Ok(ExecutionContext {
        block_height,
        block_timestamp,
        caller: vk.to_bytes(),
        tx_fee: 0,
        kernel_signature_valid: valid,
        confirmations,
    })
}

// ---------------------------------------------------------------------------
// Domain-separated bound verdicts (Wave 2 row 30)
//
// Legacy `sign_verdict` signs verdict bytes only: no purpose, epoch,
// freshness, caller, operation, or state digest — a valid signature
// replays across contexts. The bound form signs a domain-separated,
// length-prefixed payload binding all of those; verification checks
// the expected context and expiry BEFORE parsing the verdict.
// Legacy functions are #[deprecated] (Q10: zero production consumers
// estate-wide); new callers use
// the bound form. Signer enrollment pinning is rows 5/47/295.
// ---------------------------------------------------------------------------

pub const BOUND_DOMAIN: &str = "lucidota/verified-context/v1";

/// Wave57 caps: a signed verdict is a gate record, not a blob store;
/// the validity window is bounded so a binding cannot be effectively
/// never-expiring.
const MAX_VERDICT_JSON: usize = 1_000_000;
const MAX_BINDING_WINDOW_SECS: u64 = 366 * 24 * 3600;

/// Key material is canonical lowercase hex (as minted by hex::encode);
/// padded/uppercase forms are refused, never trimmed/case-folded into
/// acceptance.
fn canonical_hex(s: &str, hex_len: usize) -> bool {
    s.len() == hex_len
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Wave123: weak/small-order verifying keys never authenticate;
/// enrolling or accepting one as a trust root is a silent dead pin.
fn check_strong_key(pk: &[u8; 32]) -> Result<VerifyingKey, ComposeError> {
    let vk = VerifyingKey::from_bytes(pk).map_err(|_| ComposeError::BadKeyMaterial)?;
    if vk.is_weak() {
        return Err(ComposeError::BadKeyMaterial);
    }
    Ok(vk)
}

fn check_packet(
    sv_pubkey: &str,
    sv_signature: &str,
    verdict_json: &str,
) -> Result<(), ComposeError> {
    if verdict_json.len() > MAX_VERDICT_JSON {
        return Err(ComposeError::Serde(
            "verdict_json exceeds 1000000 bytes".into(),
        ));
    }
    if !canonical_hex(sv_pubkey, 64) || !canonical_hex(sv_signature, 128) {
        return Err(ComposeError::BadKeyMaterial);
    }
    Ok(())
}

/// Wave89: a verdict whose `admitted` contradicts its blockers, or
/// with an unbounded blocker list, is not a gate record — refuse at
/// mint and at verify, even under a valid signature.
fn validate_verdict(v: &GateVerdict) -> Result<(), ComposeError> {
    if v.admitted != v.blockers.is_empty() {
        return Err(ComposeError::Serde(
            "verdict admitted contradicts blockers".into(),
        ));
    }
    // Wave123: admitted must be semantically admissible — a signed
    // BroadMyth/Neutral or Partial/Upgrade "admitted" verdict is
    // not a gate record, however genuine the signature.
    if v.admitted
        && (matches!(v.claim_class, ClaimClass::BroadMyth | ClaimClass::Neutral)
            || v.status_class != StatusClass::Pass)
    {
        return Err(ComposeError::Serde(
            "admitted verdict must be scoped with terminal Pass status".into(),
        ));
    }
    let mut seen = std::collections::HashSet::new();
    if v.blockers.len() > 100
        || v.blockers.iter().any(|b| {
            b.trim().is_empty()
                || b.chars().count() > 4096
                || b.chars().any(|c| {
                    c.is_control()
                        || matches!(c,
                            '\u{00ad}' | '\u{034f}' | '\u{061c}' | '\u{115f}' | '\u{1160}'
                            | '\u{17b4}' | '\u{17b5}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
                            | '\u{2028}' | '\u{2029}' | '\u{202a}'..='\u{202e}'
                            | '\u{2060}'..='\u{206f}' | '\u{2800}' | '\u{3164}'
                            | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}' | '\u{e0001}'
                            | '\u{e0020}'..='\u{e007f}' | '\u{e0100}'..='\u{e01ef}')
                })
                || !seen.insert(b.as_str())
        })
    {
        return Err(ComposeError::Serde(
            "verdict blockers exceed budget or are blank/duplicate/control".into(),
        ));
    }
    Ok(())
}

/// Wave89: signed verdict bytes must be the canonical serialization
/// of exactly the GateVerdict fields — unknown fields, duplicate
/// keys (serde last-wins), and non-canonical spacing/order refuse,
/// even when the signature over those bytes is genuine.
fn parse_verdict_strict(verdict_json: &str) -> Result<GateVerdict, ComposeError> {
    let value: serde_json::Value =
        serde_json::from_str(verdict_json).map_err(|e| ComposeError::Serde(e.to_string()))?;
    let obj = value
        .as_object()
        .ok_or_else(|| ComposeError::Serde("verdict_json must be an object".into()))?;
    let mut keys: Vec<&str> = obj.keys().map(|k| k.as_str()).collect();
    keys.sort_unstable();
    if keys != ["admitted", "blockers", "claim_class", "status_class"] {
        return Err(ComposeError::Serde(
            "verdict_json must have exactly the GateVerdict fields".into(),
        ));
    }
    let verdict: GateVerdict =
        serde_json::from_value(value).map_err(|e| ComposeError::Serde(e.to_string()))?;
    let canonical =
        serde_json::to_string(&verdict).map_err(|e| ComposeError::Serde(e.to_string()))?;
    if canonical != verdict_json {
        return Err(ComposeError::Serde(
            "verdict_json is not canonical GateVerdict serialization".into(),
        ));
    }
    validate_verdict(&verdict)?;
    Ok(verdict)
}

/// Context a bound verdict is issued for. Every field is inside the
/// signature; changing any of them invalidates it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VerdictBinding {
    pub purpose: String,
    pub epoch: u64,
    pub issued_at: u64,
    pub expires_at: u64,
    pub caller: String,
    pub operation: String,
    /// Hex digest of the state the verdict was issued against.
    pub state_digest: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SignedVerdictBound {
    pub binding: VerdictBinding,
    pub verdict_json: String,
    pub signer_role: KeyRole,
    pub signer_pubkey: String,
    pub signature: String,
}

fn bound_payload(binding: &VerdictBinding, role: KeyRole, verdict_json: &str) -> Vec<u8> {
    fn field(out: &mut Vec<u8>, bytes: &[u8]) {
        out.extend_from_slice(&(bytes.len() as u64).to_be_bytes());
        out.extend_from_slice(bytes);
    }
    let mut out = Vec::new();
    field(&mut out, BOUND_DOMAIN.as_bytes());
    field(&mut out, binding.purpose.as_bytes());
    field(&mut out, &binding.epoch.to_be_bytes());
    field(&mut out, &binding.issued_at.to_be_bytes());
    field(&mut out, &binding.expires_at.to_be_bytes());
    field(&mut out, binding.caller.as_bytes());
    field(&mut out, binding.operation.as_bytes());
    field(&mut out, binding.state_digest.as_bytes());
    field(&mut out, format!("{role:?}").as_bytes());
    field(&mut out, verdict_json.as_bytes());
    out
}

/// A binding is an authorization scope, not a label (Lane C row 30):
/// empty purpose/caller/operation, a non-digest state binding, or an
/// empty validity window would silently widen what a signed verdict
/// can authorize. Enforced at mint AND verify AND host enrollment —
/// previously only enrollment checked, so a signer could mint (and
/// the unpinned verifier accept) a widened-scope verdict.
fn validate_binding(binding: &VerdictBinding) -> Result<(), ComposeError> {
    if binding.expires_at <= binding.issued_at {
        return Err(ComposeError::Serde(
            "binding expires_at must exceed issued_at".into(),
        ));
    }
    // Wave57: bounded window — an effectively never-expiring binding
    // silently widens the authorization scope in time.
    if binding.expires_at - binding.issued_at > MAX_BINDING_WINDOW_SECS {
        return Err(ComposeError::Serde(
            "binding validity window exceeds 366 days".into(),
        ));
    }
    for (field, value) in [
        ("purpose", &binding.purpose),
        ("caller", &binding.caller),
        ("operation", &binding.operation),
    ] {
        // Canonical identities: padded/control/overlong values would
        // never match the host-enrolled binding they claim to be.
        if value.trim().is_empty()
            || value.trim() != value
            || value.chars().count() > 256
            || value.chars().any(|c| {
                c.is_control()
                    || matches!(c,
                        '\u{00ad}' | '\u{034f}' | '\u{061c}' | '\u{115f}' | '\u{1160}'
                        | '\u{17b4}' | '\u{17b5}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
                        | '\u{2028}' | '\u{2029}' | '\u{202a}'..='\u{202e}'
                        | '\u{2060}'..='\u{206f}' | '\u{2800}' | '\u{3164}'
                        | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}' | '\u{e0001}'
                        | '\u{e0020}'..='\u{e007f}' | '\u{e0100}'..='\u{e01ef}')
            })
        {
            return Err(ComposeError::Serde(format!(
                "binding {field} must be canonical, 1..=256 chars"
            )));
        }
    }
    if !canonical_hex(&binding.state_digest, 64) {
        return Err(ComposeError::Serde(
            "binding state_digest must be 64 lowercase hex chars (32 bytes)".into(),
        ));
    }
    Ok(())
}

pub fn sign_verdict_bound(
    ks: &Keystore,
    role: KeyRole,
    binding: VerdictBinding,
    verdict: &GateVerdict,
) -> Result<SignedVerdictBound, ComposeError> {
    validate_verdict(verdict)?;
    validate_binding(&binding)?;
    let verdict_json =
        serde_json::to_string(verdict).map_err(|e| ComposeError::Serde(e.to_string()))?;
    if verdict_json.len() > MAX_VERDICT_JSON {
        return Err(ComposeError::Serde(
            "verdict_json exceeds 1000000 bytes".into(),
        ));
    }
    let sig = ks.sign(role, &bound_payload(&binding, role, &verdict_json))?;
    Ok(SignedVerdictBound {
        binding,
        verdict_json,
        signer_role: role,
        signer_pubkey: hex::encode(ks.pubkey(role)?.to_bytes()),
        signature: hex::encode(sig.to_bytes()),
    })
}

/// Verify a bound verdict for exactly `expected` context at `now`.
/// Wrong purpose/caller/operation/state/epoch, expiry, or a tampered
/// binding field all refuse before the verdict is parsed.
pub fn verify_signed_verdict_bound(
    sv: &SignedVerdictBound,
    expected: &VerdictBinding,
    now: u64,
) -> Result<GateVerdict, ComposeError> {
    check_packet(&sv.signer_pubkey, &sv.signature, &sv.verdict_json)?;
    validate_binding(&sv.binding)?;
    validate_binding(expected)?;
    if &sv.binding != expected {
        return Err(ComposeError::SignatureInvalid);
    }
    if now < sv.binding.issued_at || now >= sv.binding.expires_at {
        return Err(ComposeError::SignatureInvalid);
    }
    let pk_bytes: [u8; 32] = hex::decode(&sv.signer_pubkey)
        .map_err(|e| ComposeError::BadHex(e.to_string()))?
        .as_slice()
        .try_into()
        .map_err(|_| ComposeError::BadKeyMaterial)?;
    let sig_bytes: [u8; 64] = hex::decode(&sv.signature)
        .map_err(|e| ComposeError::BadHex(e.to_string()))?
        .as_slice()
        .try_into()
        .map_err(|_| ComposeError::BadKeyMaterial)?;
    let vk = check_strong_key(&pk_bytes)?;
    let sig = Signature::from_bytes(&sig_bytes);
    vk.verify_strict(
        &bound_payload(&sv.binding, sv.signer_role, &sv.verdict_json),
        &sig,
    )
    .map_err(|_| ComposeError::SignatureInvalid)?;
    parse_verdict_strict(&sv.verdict_json)
}

/// Authenticated bound verification (Wave 3 row 30): the enclosed
/// pubkey is NEVER trusted. The HOST pins the enrolled signer pubkey
/// (hex) + role out-of-band; a self-signed verdict from any other key
/// refuses as `UnpinnedSigner` before signature/context checks.
/// This is the only form consumers may use for authorization.
///
/// OP-BOUNDARY LAW (Wave 4 row 30): `expected`, `now`, `pinned_role`
/// and `pinned_pubkey_hex` are host trust decisions. They must come
/// from host config / trust store (see [`HostVerdictTrust`]), NEVER
/// from op/caller input — a caller who supplies the pin can self-pin
/// its own key, choose a binding matching its forgery, and pick a
/// `now` inside the validity window, and every check passes.
pub fn verify_signed_verdict_bound_pinned(
    sv: &SignedVerdictBound,
    expected: &VerdictBinding,
    now: u64,
    pinned_role: KeyRole,
    pinned_pubkey_hex: &str,
) -> Result<GateVerdict, ComposeError> {
    if sv.signer_role != pinned_role || sv.signer_pubkey != pinned_pubkey_hex {
        return Err(ComposeError::UnpinnedSigner);
    }
    verify_signed_verdict_bound(sv, expected, now)
}

/// Host-side trust store for bound-verdict verification (Wave 4
/// row 30 op boundary). Constructed by the HOST at wiring time from
/// its own config/enrollment — pinned role, pinned pubkey, expected
/// binding, and the clock all live here, so the op surface accepts
/// only the signed verdict itself and a caller has no field through
/// which to self-pin, rebind, or time-travel.
#[derive(Debug, Clone)]
pub struct HostVerdictTrust {
    pinned_role: KeyRole,
    pinned_pubkey_hex: String,
    expected_binding: VerdictBinding,
    clock: fn() -> u64,
}

fn system_now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

impl HostVerdictTrust {
    /// Enroll a trust root with the host system clock. The pubkey is
    /// validated as 32-byte hex and the binding window as non-empty
    /// at enrollment, not per call.
    pub fn new(
        pinned_role: KeyRole,
        pinned_pubkey_hex: impl Into<String>,
        expected_binding: VerdictBinding,
    ) -> Result<Self, ComposeError> {
        Self::with_clock(
            pinned_role,
            pinned_pubkey_hex,
            expected_binding,
            system_now_secs,
        )
    }

    /// As [`HostVerdictTrust::new`] with a host-supplied clock (the
    /// host's time source — still never caller input).
    pub fn with_clock(
        pinned_role: KeyRole,
        pinned_pubkey_hex: impl Into<String>,
        expected_binding: VerdictBinding,
        clock: fn() -> u64,
    ) -> Result<Self, ComposeError> {
        let pinned_pubkey_hex = pinned_pubkey_hex.into();
        if !canonical_hex(&pinned_pubkey_hex, 64) {
            return Err(ComposeError::BadKeyMaterial);
        }
        let pk: [u8; 32] = hex::decode(&pinned_pubkey_hex)
            .map_err(|e| ComposeError::BadHex(e.to_string()))?
            .as_slice()
            .try_into()
            .map_err(|_| ComposeError::BadKeyMaterial)?;
        check_strong_key(&pk)?;
        validate_binding(&expected_binding)?;
        Ok(Self {
            pinned_role,
            pinned_pubkey_hex,
            expected_binding,
            clock,
        })
    }

    pub fn expected_binding(&self) -> &VerdictBinding {
        &self.expected_binding
    }

    /// Verify against the enrolled pin/binding at host time.
    pub fn verify(&self, sv: &SignedVerdictBound) -> Result<GateVerdict, ComposeError> {
        verify_signed_verdict_bound_pinned(
            sv,
            &self.expected_binding,
            (self.clock)(),
            self.pinned_role,
            &self.pinned_pubkey_hex,
        )
    }
}
