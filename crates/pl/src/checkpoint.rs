//! Authenticated checkpoints (Sun Eater Priority 4 — phase 8, landed).
//!
//! A checkpoint is a ledger record that names the chain head at a
//! moment in time: (`root`, `records`). Before this module, checkpoints
//! were written with `signed: false` and nothing authenticated them —
//! and the chain itself is *unkeyed* (RT-SWEEP-001: a write-capable
//! attacker can rewrite history, recompute every hash, re-anchor the
//! checkpoint's `root` to the rewritten head, and `verify_chain`
//! passes). A hash chain detects accidents; only a keyed checkpoint
//! detects a rewrite.
//!
//! Design:
//! * `sig` is `HS256:<hex>` — HMAC-SHA256 via the envelope module's
//!   audited construction ([`crate::envelope::sign_bytes`]), the same
//!   algorithm choice as receipt envelopes and for the same reason:
//!   sign and verify both live inside the host's custody boundary on
//!   this machine. This is a *host* key, NOT the operator-held wsig
//!   Ed25519 key (file signing, separate system, not available to
//!   lanes) and NOT the envelope authority key: whether one key should
//!   serve both envelopes and checkpoints is KEY-CUSTODY question 4,
//!   an open operator decision. Checkpoint signing therefore has its
//!   own key slot and never silently falls back to another key.
//! * Key slot: `$PL_CKPT_KEY` names a file holding 64 hex chars
//!   (32 bytes), mode 600 — the same discipline as `$PL_SIG_KEY`.
//!   When the variable is unset, checkpoint *creation* keeps its
//!   legacy unsigned shape (existing callers, the live ledger's
//!   history) and authenticated *verification* is not engaged. When
//!   the variable is set, creation signs, a configured-but-unreadable
//!   key fails closed, and verifiers that engage checkpoint
//!   authentication reject unsigned, forged, stale, or re-anchored
//!   checkpoints.
//! * The MAC covers a checkpoint *identity* string:
//!   `pl-checkpoint/1\n<root>\n<records>\n<prev_sig>` where `prev_sig`
//!   is the previous checkpoint's `sig` (or `GENESIS`). Checkpoints
//!   thus form their own authenticated chain: deleting, reordering,
//!   replaying, or splicing a checkpoint breaks the link even when
//!   each individual MAC was honestly minted for its own position.
//! * [`verify_checkpoints`] additionally binds each checkpoint to the
//!   chain it sits in: `records` must equal the number of records
//!   preceding the checkpoint in *this* chain and `root` must equal
//!   the preceding record's hash. A checkpoint honestly minted for a
//!   shorter chain (stale) or for a different history (re-anchored)
//!   fails by name. Callers must run `ledger::verify_chain` first;
//!   this function authenticates checkpoints, it does not re-verify
//!   record hashes.
//!
//! Ed25519 checkpoints (v2, below) close the one gap HS256 cannot: a
//! MAC verifier must hold the secret, so no third party can
//! authenticate a checkpoint from public material alone. A v2
//! checkpoint carries `signer_key_id` + `signature` (Ed25519 over a
//! canonical preimage binding root, record count, and the previous
//! checkpoint's chain hash) and verifies against a published public
//! key (`$PL_CHECKPOINT_PUBKEY`). The signing key is a *host*
//! checkpoint key provisioned as hex in `$PL_CHECKPOINT_KEY_HEX` —
//! the same shape as the dispatcher's grant key — never the
//! operator-held wsig key, and never written into any artifact.

use crate::envelope;
use crate::ledger::{GENESIS, LedgerError};
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::path::PathBuf;

/// Env var naming the checkpoint key file (64 hex chars, mode 600).
pub const CKPT_KEY_ENV: &str = "PL_CKPT_KEY";

/// Domain tag for the checkpoint identity string (versioned).
pub const CKPT_DOMAIN: &str = "pl-checkpoint/1";

/// The configured checkpoint key path, if the operator configured one.
pub fn key_path() -> Option<PathBuf> {
    match std::env::var(CKPT_KEY_ENV) {
        Ok(p) if !p.is_empty() => Some(PathBuf::from(p)),
        _ => None,
    }
}

/// Read the configured checkpoint key. Errors are deliberately generic:
/// key material and key paths never appear in error strings.
pub fn read_key() -> Result<[u8; 32], String> {
    let path = key_path().ok_or_else(|| "checkpoint: no checkpoint key configured".to_string())?;
    let t = std::fs::read_to_string(path)
        .map_err(|_| "checkpoint: checkpoint key unavailable".to_string())?;
    let t = t.trim();
    if t.len() != 64 || !t.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("checkpoint: checkpoint key malformed (want 64 hex chars)".into());
    }
    let mut k = [0u8; 32];
    for i in 0..32 {
        k[i] = u8::from_str_radix(&t[2 * i..2 * i + 2], 16)
            .map_err(|_| "checkpoint: checkpoint key malformed".to_string())?;
    }
    Ok(k)
}

/// The canonical identity string a checkpoint MAC covers: chain head
/// digest, record count at that head, and the previous checkpoint's
/// signature (checkpoint-chain link).
pub fn checkpoint_message(root: &str, records: u64, prev_sig: &str) -> String {
    format!("{CKPT_DOMAIN}\n{root}\n{records}\n{prev_sig}")
}

/// Mint a checkpoint signature (`HS256:<hex>`).
pub fn sign_checkpoint(key: &[u8; 32], root: &str, records: u64, prev_sig: &str) -> String {
    envelope::sign_bytes(key, &checkpoint_message(root, records, prev_sig))
}

fn strf<'a>(e: &'a Map<String, Value>, k: &str) -> Option<&'a str> {
    e.get(k).and_then(|v| v.as_str())
}

fn is_checkpoint(e: &Map<String, Value>) -> bool {
    strf(e, "kind") == Some("checkpoint")
}

/// The `sig` of the most recent checkpoint in `entries`, or GENESIS.
pub fn last_checkpoint_sig(entries: &[Map<String, Value>]) -> String {
    entries
        .iter()
        .rev()
        .find(|e| is_checkpoint(e))
        .and_then(|e| strf(e, "sig"))
        .unwrap_or(GENESIS)
        .to_string()
}

/// Build a signed checkpoint record over the current chain head.
/// The record is not yet appended — `ledger::append` stamps schema,
/// prev_hash, timestamps, and the record hash, which bind the `sig`
/// field like every other field.
pub fn build_signed_record(key: &[u8; 32], entries: &[Map<String, Value>]) -> Map<String, Value> {
    let root = entries
        .last()
        .and_then(|e| strf(e, "hash"))
        .unwrap_or(GENESIS)
        .to_string();
    let records = entries.len() as u64;
    let prev_sig = last_checkpoint_sig(entries);
    let sig = sign_checkpoint(key, &root, records, &prev_sig);
    let mut m = Map::new();
    m.insert("kind".into(), json!("checkpoint"));
    m.insert("root".into(), json!(root));
    m.insert("records".into(), json!(records));
    m.insert("algorithm".into(), json!("sha256"));
    m.insert("signed".into(), json!(true));
    m.insert("sig".into(), json!(sig));
    m.insert(
        "note".into(),
        json!("signed checkpoint (HS256, host checkpoint key); phase 8"),
    );
    m
}

/// Authenticate every checkpoint in a chain-verified entry list.
///
/// Fails closed, naming the checkpoint's line, on: an unsigned
/// checkpoint, a missing/malformed `records`/`root`/`sig`, a
/// `records` count that does not match the checkpoint's position in
/// this chain (stale or spliced), a `root` that is not the hash of
/// the record preceding the checkpoint (re-anchored after a rewrite),
/// a broken checkpoint-chain link, or a MAC that does not verify
/// (forged). Returns the number of checkpoints authenticated.
pub fn verify_checkpoints(
    entries: &[Map<String, Value>],
    key: &[u8; 32],
) -> Result<usize, LedgerError> {
    let mut prev_sig = GENESIS.to_string();
    let mut count = 0usize;
    for (i, e) in entries.iter().enumerate() {
        if !is_checkpoint(e) {
            continue;
        }
        let ln = i + 1;
        let fail = |msg: String| LedgerError::Chain { line: ln, msg };
        if e.get("signed").and_then(|v| v.as_bool()) != Some(true) {
            return Err(fail(
                "checkpoint unsigned — authenticated checkpoint required".into(),
            ));
        }
        let sig = strf(e, "sig").ok_or_else(|| {
            fail("checkpoint missing sig — authenticated checkpoint required".into())
        })?;
        let records = e
            .get("records")
            .and_then(|v| v.as_u64())
            .ok_or_else(|| fail("checkpoint missing/malformed records count".into()))?;
        if records != i as u64 {
            return Err(fail(format!(
                "checkpoint records mismatch: checkpoint claims {records} records \
                 but sits after {i} records in this chain (stale or spliced checkpoint)"
            )));
        }
        let root = strf(e, "root").ok_or_else(|| fail("checkpoint missing root".into()))?;
        let expected_root = if i == 0 {
            GENESIS.to_string()
        } else {
            strf(&entries[i - 1], "hash")
                .ok_or_else(|| fail("preceding record missing hash".into()))?
                .to_string()
        };
        if root != expected_root {
            return Err(fail(
                "checkpoint root mismatch: checkpoint does not name the chain head \
                 at its position (history rewritten or checkpoint re-anchored)"
                    .into(),
            ));
        }
        envelope::verify_sig_str(key, sig, &checkpoint_message(root, records, &prev_sig))
            .map_err(|e2| fail(format!("checkpoint sig invalid: {e2}")))?;
        prev_sig = sig.to_string();
        count += 1;
    }
    Ok(count)
}

// ---------------------------------------------------------------------
// Ed25519 checkpoints (v2) — publicly verifiable.
//
// Preimage (versioned domain, newline-joined):
//   pl-checkpoint-ed25519/1\n<root>\n<records>\n<prev_checkpoint_hash>\n<signer_key_id>
// where `root` is the chain head hash the checkpoint names, `records`
// the number of records preceding it, and `prev_checkpoint_hash` the
// chain `hash` of the previous checkpoint record (GENESIS when none) —
// so checkpoints form an authenticated chain of their own and a
// checkpoint spliced from another ledger breaks on position, root, or
// link. The record format carries no ledger id, so no ledger-identity
// component exists to bind; (root, records, prev_checkpoint_hash) is
// the complete binding the format supports.
// ---------------------------------------------------------------------

/// Env var holding the host checkpoint key as 64 hex chars (the
/// 32-byte Ed25519 seed). Host-provisioned, like the dispatcher's
/// grant key; never the operator-held wsig key.
pub const CKPT_ED_KEY_ENV: &str = "PL_CHECKPOINT_KEY_HEX";
/// Env var holding the checkpoint verification key: 64 hex chars, or
/// a path to a file containing them. Public material — safe to
/// distribute to independent verifiers.
pub const CKPT_ED_PUBKEY_ENV: &str = "PL_CHECKPOINT_PUBKEY";
/// Domain tag for the v2 checkpoint preimage (versioned).
pub const CKPT_ED_DOMAIN: &str = "pl-checkpoint-ed25519/1";
/// `sig_alg` marker stamped on v2 checkpoint records.
pub const SIG_ALG_ED25519: &str = "ed25519";
/// Domain tag for the v3 checkpoint preimage (row 284): v2 fields
/// plus the genesis-bound ledger identity.
pub const CKPT_ED_DOMAIN_V3: &str = "pl-checkpoint-ed25519-v3/1";

/// Genesis-bound ledger identity: SHA-256 over the first record's
/// chain hash (GENESIS for an empty ledger). Two ledgers with
/// different genesis records have different identities even when a
/// later root/records pair coincides; identical genesis = same
/// ledger origin by definition.
pub fn ledger_id_of(entries: &[Map<String, Value>]) -> String {
    let genesis = entries
        .first()
        .and_then(|e| strf(e, "hash"))
        .unwrap_or(GENESIS);
    hex_encode(&Sha256::digest(
        format!("pl-ledger-id/1\n{genesis}").as_bytes(),
    ))
}

/// The canonical preimage a v3 checkpoint signature covers.
pub fn checkpoint_message_v3(
    root: &str,
    records: u64,
    prev_checkpoint_hash: &str,
    signer_key_id: &str,
    ledger_id: &str,
) -> String {
    format!(
        "{CKPT_ED_DOMAIN_V3}\n{root}\n{records}\n{prev_checkpoint_hash}\n{signer_key_id}\n{ledger_id}"
    )
}

fn hex_encode(b: &[u8]) -> String {
    b.iter().map(|x| format!("{:02x}", x)).collect()
}

fn hex_decode(s: &str) -> Result<Vec<u8>, String> {
    let s = s.trim();
    if !s.len().is_multiple_of(2) || !s.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("not hex".into());
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).map_err(|e| e.to_string()))
        .collect()
}

/// Whether a host checkpoint key is configured via
/// [`CKPT_ED_KEY_ENV`]. Configured-but-malformed fails closed at read
/// time, never falls back to unsigned or to another key slot.
pub fn ed_key_configured() -> bool {
    matches!(std::env::var(CKPT_ED_KEY_ENV), Ok(v) if !v.trim().is_empty())
}

/// Read the configured host checkpoint key. Errors are deliberately
/// generic: key material never appears in error strings.
pub fn read_ed_key() -> Result<SigningKey, String> {
    let raw = std::env::var(CKPT_ED_KEY_ENV)
        .map_err(|_| "checkpoint: no Ed25519 checkpoint key configured".to_string())?;
    let bytes = hex_decode(&raw).map_err(|_| {
        "checkpoint: Ed25519 checkpoint key malformed (want 64 hex chars)".to_string()
    })?;
    if bytes.len() != 32 {
        return Err("checkpoint: Ed25519 checkpoint key malformed (want 64 hex chars)".into());
    }
    let mut seed = [0u8; 32];
    seed.copy_from_slice(&bytes);
    Ok(SigningKey::from_bytes(&seed))
}

/// Whether a checkpoint verification key is configured via
/// [`CKPT_ED_PUBKEY_ENV`].
pub fn ed_pubkey_configured() -> bool {
    matches!(std::env::var(CKPT_ED_PUBKEY_ENV), Ok(v) if !v.trim().is_empty())
}

/// Read the configured verification key (public material only): the
/// env value is either 64 hex chars or a path to a file holding them.
pub fn read_ed_pubkey() -> Result<VerifyingKey, String> {
    let raw = std::env::var(CKPT_ED_PUBKEY_ENV)
        .map_err(|_| "checkpoint: no checkpoint verification key configured".to_string())?;
    let t = raw.trim();
    let hex = if t.len() == 64 && t.chars().all(|c| c.is_ascii_hexdigit()) {
        t.to_string()
    } else {
        std::fs::read_to_string(t)
            .map_err(|_| "checkpoint: checkpoint verification key unavailable".to_string())?
    };
    let bytes = hex_decode(&hex)
        .map_err(|_| "checkpoint: verification key malformed (want 64 hex chars)".to_string())?;
    if bytes.len() != 32 {
        return Err("checkpoint: verification key malformed (want 64 hex chars)".into());
    }
    let mut b = [0u8; 32];
    b.copy_from_slice(&bytes);
    VerifyingKey::from_bytes(&b)
        .map_err(|_| "checkpoint: verification key is not a valid Ed25519 point".to_string())
}

/// key_id for a checkpoint verifying key: first 16 hex of
/// SHA-256(public key bytes) — the estate idiom (`wsign::key_id`).
pub fn ed_key_id(vk: &VerifyingKey) -> String {
    hex_encode(&Sha256::digest(vk.as_bytes())[..8])
}

/// The canonical preimage a v2 checkpoint signature covers.
pub fn checkpoint_message_v2(
    root: &str,
    records: u64,
    prev_checkpoint_hash: &str,
    signer_key_id: &str,
) -> String {
    format!("{CKPT_ED_DOMAIN}\n{root}\n{records}\n{prev_checkpoint_hash}\n{signer_key_id}")
}

/// The chain `hash` of the most recent checkpoint record in
/// `entries`, or GENESIS when there is none.
pub fn prev_checkpoint_hash(entries: &[Map<String, Value>]) -> String {
    entries
        .iter()
        .rev()
        .find(|e| is_checkpoint(e))
        .and_then(|e| strf(e, "hash"))
        .unwrap_or(GENESIS)
        .to_string()
}

/// Build an Ed25519-signed (v2) checkpoint record over the current
/// chain head. Not yet appended — `ledger::append` stamps schema,
/// prev_hash, timestamps, and the record hash, which bind the
/// signature fields like every other field.
pub fn build_signed_record_v2(
    sk: &SigningKey,
    entries: &[Map<String, Value>],
) -> Map<String, Value> {
    let root = entries
        .last()
        .and_then(|e| strf(e, "hash"))
        .unwrap_or(GENESIS)
        .to_string();
    let records = entries.len() as u64;
    let vk = sk.verifying_key();
    let kid = ed_key_id(&vk);
    let prev_ck = prev_checkpoint_hash(entries);
    let sig = sk.sign(checkpoint_message_v2(&root, records, &prev_ck, &kid).as_bytes());
    let mut m = Map::new();
    m.insert("kind".into(), json!("checkpoint"));
    m.insert("root".into(), json!(root));
    m.insert("records".into(), json!(records));
    m.insert("algorithm".into(), json!("sha256"));
    m.insert("signed".into(), json!(true));
    m.insert("sig_alg".into(), json!(SIG_ALG_ED25519));
    m.insert("signer_key_id".into(), json!(kid));
    m.insert("signature".into(), json!(hex_encode(&sig.to_bytes())));
    m.insert("prev_checkpoint".into(), json!(prev_ck));
    m.insert(
        "note".into(),
        json!("signed checkpoint (Ed25519, host checkpoint key); phase 8 v2"),
    );
    m
}

/// Build an Ed25519-signed v3 checkpoint: v2 shape plus
/// `checkpoint_version: 3` and `ledger_id`, signature over
/// [`checkpoint_message_v3`]. Cross-ledger transplant fails even
/// when root/records/prev coincide. v2 records remain verifiable
/// read-only (reported legacy); no history is rewritten.
pub fn build_signed_record_v3(
    sk: &SigningKey,
    entries: &[Map<String, Value>],
) -> Map<String, Value> {
    let root = entries
        .last()
        .and_then(|e| strf(e, "hash"))
        .unwrap_or(GENESIS)
        .to_string();
    let records = entries.len() as u64;
    let vk = sk.verifying_key();
    let kid = ed_key_id(&vk);
    let prev_ck = prev_checkpoint_hash(entries);
    let ledger_id = ledger_id_of(entries);
    let sig = sk.sign(
        checkpoint_message_v3(&root, records, &prev_ck, &kid, &ledger_id).as_bytes(),
    );
    let mut m = Map::new();
    m.insert("kind".into(), json!("checkpoint"));
    m.insert("checkpoint_version".into(), json!(3));
    m.insert("ledger_id".into(), json!(ledger_id));
    m.insert("root".into(), json!(root));
    m.insert("records".into(), json!(records));
    m.insert("algorithm".into(), json!("sha256"));
    m.insert("signed".into(), json!(true));
    m.insert("sig_alg".into(), json!(SIG_ALG_ED25519));
    m.insert("signer_key_id".into(), json!(kid));
    m.insert("signature".into(), json!(hex_encode(&sig.to_bytes())));
    m.insert("prev_checkpoint".into(), json!(prev_ck));
    m.insert(
        "note".into(),
        json!("signed checkpoint (Ed25519 v3, ledger-bound); row 284"),
    );
    m
}

fn is_ed25519_checkpoint(e: &Map<String, Value>) -> bool {
    strf(e, "sig_alg") == Some(SIG_ALG_ED25519)
        || (e.contains_key("signature") && e.contains_key("signer_key_id"))
}

/// Whether the chain carries any Ed25519 (v2) checkpoint.
pub fn has_ed25519_checkpoints(entries: &[Map<String, Value>]) -> bool {
    entries
        .iter()
        .any(|e| is_checkpoint(e) && is_ed25519_checkpoint(e))
}

/// Line numbers (1-based) of checkpoints carrying no authentication
/// at all — the legacy unsigned shape.
pub fn unsigned_checkpoint_lines(entries: &[Map<String, Value>]) -> Vec<usize> {
    let mut out = Vec::new();
    for (i, e) in entries.iter().enumerate() {
        if !is_checkpoint(e) || is_ed25519_checkpoint(e) {
            continue;
        }
        let mac_signed = e.get("signed").and_then(|v| v.as_bool()) == Some(true)
            && strf(e, "sig")
                .map(|s| s.starts_with("HS256:"))
                .unwrap_or(false);
        if !mac_signed {
            out.push(i + 1);
        }
    }
    out
}

/// Outcome of [`verify_checkpoints_v2`]: how many checkpoints were
/// authenticated under the verification key, how many carry the v1
/// HS256 MAC (authenticated by [`verify_checkpoints`] when its key is
/// engaged, not by this public-key path), and the line numbers of
/// checkpoints with no authentication.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct CheckpointAuthReport {
    pub authenticated: usize,
    /// Authenticated v2 checkpoints (no ledger identity bound) —
    /// legacy, reported distinctly from v3.
    pub legacy_v2: usize,
    pub mac_signed: usize,
    pub unsigned: Vec<usize>,
}

/// Authenticate every Ed25519 (v2) checkpoint in a chain-verified
/// entry list against `vk` (public material only), and classify the
/// rest. Unsigned checkpoints are *reported*, not failed: they are
/// never counted as authenticated, and callers surface them distinctly
/// (back-compat with pre-phase-8 ledgers). Fails closed, naming the
/// checkpoint's line, on: a v2 checkpoint when no verification key was
/// provided, a `signer_key_id` that does not match the verification
/// key (signed by a different key), missing/malformed fields, a
/// `records` count that does not match the checkpoint's position
/// (stale, spliced, or a chain truncated against its anchor), a `root`
/// that is not the preceding record's hash (re-anchored after a
/// rewrite), a broken `prev_checkpoint` link, or an invalid signature
/// (forged, or minted over a different history). Callers must run
/// `ledger::verify_chain` first.
pub fn verify_checkpoints_v2(
    entries: &[Map<String, Value>],
    vk: Option<&VerifyingKey>,
) -> Result<CheckpointAuthReport, LedgerError> {
    let mut rep = CheckpointAuthReport::default();
    let mut prev_ck = GENESIS.to_string();
    for (i, e) in entries.iter().enumerate() {
        if !is_checkpoint(e) {
            continue;
        }
        let ln = i + 1;
        let fail = |msg: String| LedgerError::Chain { line: ln, msg };
        if is_ed25519_checkpoint(e) {
            let vk = vk.ok_or_else(|| {
                fail(
                    "Ed25519-signed checkpoint cannot be authenticated: no \
                     verification key provided (set PL_CHECKPOINT_PUBKEY)"
                        .into(),
                )
            })?;
            let kid = strf(e, "signer_key_id")
                .ok_or_else(|| fail("checkpoint missing signer_key_id".into()))?;
            let expected_kid = ed_key_id(vk);
            if kid != expected_kid {
                return Err(fail(format!(
                    "checkpoint signer_key_id {kid} does not match verification \
                     key {expected_kid} (signed by a different key)"
                )));
            }
            let records = e
                .get("records")
                .and_then(|v| v.as_u64())
                .ok_or_else(|| fail("checkpoint missing/malformed records count".into()))?;
            if records != i as u64 {
                return Err(fail(format!(
                    "checkpoint records mismatch: checkpoint claims {records} records \
                     but sits after {i} records in this chain (stale, spliced, or \
                     truncated checkpoint)"
                )));
            }
            let root = strf(e, "root").ok_or_else(|| fail("checkpoint missing root".into()))?;
            let expected_root = if i == 0 {
                GENESIS.to_string()
            } else {
                strf(&entries[i - 1], "hash")
                    .ok_or_else(|| fail("preceding record missing hash".into()))?
                    .to_string()
            };
            if root != expected_root {
                return Err(fail(
                    "checkpoint root mismatch: checkpoint does not name the chain head \
                     at its position (history rewritten or checkpoint re-anchored)"
                        .into(),
                ));
            }
            let prev_field = strf(e, "prev_checkpoint")
                .ok_or_else(|| fail("checkpoint missing prev_checkpoint link".into()))?;
            if prev_field != prev_ck {
                return Err(fail(format!(
                    "checkpoint prev_checkpoint link broken: checkpoint names \
                     {prev_field} but the previous checkpoint in this chain is {prev_ck}"
                )));
            }
            let sig_hex =
                strf(e, "signature").ok_or_else(|| fail("checkpoint missing signature".into()))?;
            let sig_bytes = hex_decode(sig_hex)
                .map_err(|_| fail("checkpoint signature malformed (want 128 hex chars)".into()))?;
            if sig_bytes.len() != 64 {
                return Err(fail(
                    "checkpoint signature malformed (want 128 hex chars)".into(),
                ));
            }
            let mut sb = [0u8; 64];
            sb.copy_from_slice(&sig_bytes);
            let sig = Signature::from_bytes(&sb);
            let version = e.get("checkpoint_version").and_then(|v| v.as_u64());
            let message = if version == Some(3) {
                let claimed = strf(e, "ledger_id")
                    .ok_or_else(|| fail("v3 checkpoint missing ledger_id".into()))?;
                let actual = ledger_id_of(entries);
                if claimed != actual {
                    return Err(fail(format!(
                        "checkpoint ledger_id mismatch: checkpoint binds ledger \
                         {claimed} but this chain is {actual} (cross-ledger transplant)"
                    )));
                }
                checkpoint_message_v3(root, records, &prev_ck, kid, claimed)
            } else {
                rep.legacy_v2 += 1;
                checkpoint_message_v2(root, records, &prev_ck, kid)
            };
            vk.verify(message.as_bytes(), &sig).map_err(|_| {
                fail("checkpoint signature invalid (Ed25519 verification failed)".into())
            })?;
            rep.authenticated += 1;
        } else if e.get("signed").and_then(|v| v.as_bool()) == Some(true)
            && strf(e, "sig")
                .map(|s| s.starts_with("HS256:"))
                .unwrap_or(false)
        {
            rep.mac_signed += 1;
        } else {
            rep.unsigned.push(ln);
        }
        if let Some(h) = strf(e, "hash") {
            prev_ck = h.to_string();
        }
    }
    Ok(rep)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canon;
    use crate::ledger;

    const KEY: [u8; 32] = [0x42; 32];
    const WRONG: [u8; 32] = [0x24; 32];

    fn rec(kind: &str, seq: i64) -> Map<String, Value> {
        let mut m = Map::new();
        m.insert("kind".into(), json!(kind));
        m.insert("seq".into(), json!(seq));
        m
    }

    /// Build an in-memory chain exactly the way `ledger::append` does:
    /// schema, prev_hash, hash over the canonical record.
    fn chain(records: Vec<Map<String, Value>>) -> Vec<Map<String, Value>> {
        let mut prev = GENESIS.to_string();
        let mut out = Vec::new();
        for mut m in records {
            m.insert("schema".into(), json!(2));
            m.insert("prev_hash".into(), json!(prev));
            m.insert("recorded_at".into(), json!("2026-12-01T00:00:00Z"));
            let h = canon::hash_record(&Value::Object(m.clone())).unwrap();
            m.insert("hash".into(), json!(h.clone()));
            prev = h;
            out.push(m);
        }
        out
    }

    fn honest_checkpointed_chain() -> Vec<Map<String, Value>> {
        let base = chain(vec![rec("claim", 0), rec("claim", 1), rec("claim", 2)]);
        let ck = build_signed_record(&KEY, &base);
        let mut all = base;
        all.push(ck);
        // Re-stamp the checkpoint record's own chain fields the way
        // append would: prev_hash + hash covering the sig.
        let mut all = chain_tail_fix(all);
        all.extend(chain_tail(vec![rec("claim", 3)], &all));
        all
    }

    fn chain_tail_fix(mut v: Vec<Map<String, Value>>) -> Vec<Map<String, Value>> {
        // The checkpoint was built over `base`; appending it changes
        // nothing before it, so only its own prev_hash/hash need the
        // append treatment — rebuild the whole vec for simplicity.
        let recs: Vec<Map<String, Value>> = v
            .iter()
            .map(|e| {
                let mut m = e.clone();
                m.remove("hash");
                m.remove("prev_hash");
                m.remove("schema");
                m.remove("recorded_at");
                m
            })
            .collect();
        let _ = &mut v;
        chain(recs)
    }

    fn chain_tail(
        recs: Vec<Map<String, Value>>,
        existing: &[Map<String, Value>],
    ) -> Vec<Map<String, Value>> {
        let mut prev = existing
            .last()
            .and_then(|e| strf(e, "hash"))
            .unwrap_or(GENESIS)
            .to_string();
        let mut out = Vec::new();
        for mut m in recs {
            m.insert("schema".into(), json!(2));
            m.insert("prev_hash".into(), json!(prev));
            m.insert("recorded_at".into(), json!("2026-12-01T00:00:00Z"));
            let h = canon::hash_record(&Value::Object(m.clone())).unwrap();
            m.insert("hash".into(), json!(h.clone()));
            prev = h;
            out.push(m);
        }
        out
    }

    #[test]
    fn honest_checkpoints_authenticate() {
        let entries = honest_checkpointed_chain();
        ledger::verify_chain(&entries).unwrap();
        assert_eq!(verify_checkpoints(&entries, &KEY).unwrap(), 1);
    }

    #[test]
    fn rewrite_attack_with_reanchored_checkpoint_fails() {
        // RT-SWEEP-001 shape: rewrite a record, recompute every hash,
        // and re-anchor the checkpoint's root at the rewritten head.
        // The attacker has no key, so the checkpoint keeps its honest
        // sig — which no longer matches its (root, records, prev_sig).
        let entries = honest_checkpointed_chain();
        let mut evil: Vec<Map<String, Value>> = entries
            .iter()
            .map(|e| {
                let mut m = e.clone();
                if strf(&m, "kind") == Some("claim")
                    && m.get("seq").and_then(|v| v.as_i64()) == Some(1)
                {
                    m.insert("seq".into(), json!(999));
                }
                m
            })
            .collect();
        // Recompute the whole chain; re-anchor checkpoint root too.
        let ck_idx = evil.iter().position(is_checkpoint).unwrap();
        let recs: Vec<Map<String, Value>> = evil
            .iter()
            .map(|e| {
                let mut m = e.clone();
                m.remove("hash");
                m.remove("prev_hash");
                m.remove("schema");
                m.remove("recorded_at");
                m
            })
            .collect();
        evil = chain(recs);
        // Attacker re-anchors: point root at the rewritten head and
        // re-stamp the checkpoint's own chain hash so verify_chain
        // passes — the full RT-SWEEP-001 treatment on the tail too.
        let new_root = strf(&evil[ck_idx - 1], "hash").unwrap().to_string();
        evil[ck_idx].insert("root".into(), json!(new_root));
        let recs: Vec<Map<String, Value>> = evil
            .iter()
            .map(|e| {
                let mut m = e.clone();
                m.remove("hash");
                m.remove("prev_hash");
                m.remove("schema");
                m.remove("recorded_at");
                m
            })
            .collect();
        evil = chain(recs);
        // The unkeyed chain check passes — that is the vulnerability.
        ledger::verify_chain(&evil).unwrap();
        // Authenticated checkpoint verification refuses, naming it.
        let err = verify_checkpoints(&evil, &KEY).unwrap_err();
        assert!(format!("{err}").contains("checkpoint"), "{err}");
    }

    #[test]
    fn forged_checkpoint_sig_fails() {
        let mut entries = honest_checkpointed_chain();
        let ck_idx = entries.iter().position(is_checkpoint).unwrap();
        let forged = sign_checkpoint(&WRONG, "x", 0, GENESIS);
        entries[ck_idx].insert("sig".into(), json!(forged));
        let err = verify_checkpoints(&entries, &KEY).unwrap_err();
        assert!(format!("{err}").contains("checkpoint sig invalid"), "{err}");
    }

    #[test]
    fn unsigned_checkpoint_fails_closed() {
        let base = chain(vec![rec("claim", 0)]);
        let mut m = Map::new();
        m.insert("kind".into(), json!("checkpoint"));
        m.insert(
            "root".into(),
            json!(strf(base.last().unwrap(), "hash").unwrap()),
        );
        m.insert("signed".into(), json!(false));
        let mut all = base;
        all.push(m);
        let all = chain_tail_fix(all);
        let err = verify_checkpoints(&all, &KEY).unwrap_err();
        assert!(format!("{err}").contains("unsigned"), "{err}");
    }

    #[test]
    fn stale_checkpoint_replayed_on_longer_chain_fails() {
        // Honest checkpoint over a 1-record chain, replayed at the end
        // of a longer chain: its records count (1) no longer matches
        // its position — named as stale/spliced.
        let short = chain(vec![rec("claim", 0)]);
        let ck = build_signed_record(&KEY, &short);
        let mut longer = chain(vec![rec("claim", 0), rec("claim", 1), rec("claim", 2)]);
        longer.push(ck);
        let longer = chain_tail_fix(longer);
        let err = verify_checkpoints(&longer, &KEY).unwrap_err();
        assert!(format!("{err}").contains("records mismatch"), "{err}");
    }

    #[test]
    fn wrong_key_fails() {
        let entries = honest_checkpointed_chain();
        assert!(verify_checkpoints(&entries, &WRONG).is_err());
    }

    // ---- Ed25519 (v2) battery ----

    fn ed() -> SigningKey {
        SigningKey::from_bytes(&[0x37; 32])
    }

    fn ed_wrong() -> SigningKey {
        SigningKey::from_bytes(&[0x73; 32])
    }

    /// [claim0, claim1, claim2, ck1(ed), claim3, ck2(ed)] — ck2 binds
    /// ck1's chain hash via prev_checkpoint. Built in two phases
    /// because ck2's preimage needs ck1's stamped hash; the final
    /// deterministic restamp reproduces every intermediate hash.
    fn honest_v2_chain() -> Vec<Map<String, Value>> {
        let sk = ed();
        let base = chain(vec![rec("claim", 0), rec("claim", 1), rec("claim", 2)]);
        let ck1 = build_signed_record_v2(&sk, &base);
        let mut all = base;
        all.push(ck1);
        let stamped = chain_tail_fix(all);
        let tail = chain_tail(vec![rec("claim", 3)], &stamped);
        let mut prefix = stamped;
        prefix.extend(tail);
        let ck2 = build_signed_record_v2(&sk, &prefix);
        prefix.push(ck2);
        chain_tail_fix(prefix)
    }

    #[test]
    fn v2_key_id_matches_wsign_idiom() {
        let vk = ed().verifying_key();
        let kid = ed_key_id(&vk);
        assert_eq!(kid.len(), 16);
        assert!(kid.chars().all(|c| c.is_ascii_hexdigit()));
        assert_eq!(kid, hex_encode(&Sha256::digest(vk.as_bytes())[..8]));
    }

    /// Battery (d): valid checkpoints under the right key authenticate.
    #[test]
    fn v2_honest_checkpoints_authenticate() {
        let entries = honest_v2_chain();
        ledger::verify_chain(&entries).unwrap();
        let vk = ed().verifying_key();
        let rep = verify_checkpoints_v2(&entries, Some(&vk)).unwrap();
        assert_eq!(rep.authenticated, 2);
        assert_eq!(rep.mac_signed, 0);
        assert!(rep.unsigned.is_empty());
    }

    /// Battery (a): rewrite a historical record, recompute the whole
    /// unkeyed chain, re-anchor the checkpoint root at the rewritten
    /// head (the full RT-SWEEP-001 treatment). `verify_chain` passes —
    /// that is the vulnerability — and the Ed25519 checkpoint refuses:
    /// its signature no longer covers the re-anchored identity.
    #[test]
    fn v2_rewrite_attack_with_reanchored_checkpoint_fails() {
        let entries = honest_v2_chain();
        let mut evil: Vec<Map<String, Value>> = entries
            .iter()
            .map(|e| {
                let mut m = e.clone();
                if strf(&m, "kind") == Some("claim")
                    && m.get("seq").and_then(|v| v.as_i64()) == Some(1)
                {
                    m.insert("seq".into(), json!(999));
                }
                m
            })
            .collect();
        evil = chain_tail_fix(evil);
        let ck_idx = evil.iter().position(is_checkpoint).unwrap();
        let new_root = strf(&evil[ck_idx - 1], "hash").unwrap().to_string();
        evil[ck_idx].insert("root".into(), json!(new_root));
        let evil = chain_tail_fix(evil);
        ledger::verify_chain(&evil).unwrap();
        let vk = ed().verifying_key();
        let err = verify_checkpoints_v2(&evil, Some(&vk)).unwrap_err();
        assert!(format!("{err}").contains("checkpoint"), "{err}");
    }

    /// Battery (b): present a chain truncated against its anchor —
    /// the tail record is dropped but the final checkpoint (claiming
    /// 5 preceding records) is re-stamped onto the prefix. Position
    /// binding refuses it. The honest prefix ending at ck1 still
    /// authenticates: truncation strictly after the last checkpoint,
    /// with the anchor discarded, is undetectable from the file
    /// alone — publishing the anchor is what makes it detectable.
    #[test]
    fn v2_truncated_chain_against_anchor_fails() {
        let entries = honest_v2_chain();
        let vk = ed().verifying_key();
        let mut trunc = entries.clone();
        trunc.remove(4); // drop claim3, keep both checkpoints
        let trunc = chain_tail_fix(trunc);
        ledger::verify_chain(&trunc).unwrap();
        let err = verify_checkpoints_v2(&trunc, Some(&vk)).unwrap_err();
        assert!(format!("{err}").contains("records mismatch"), "{err}");
        let prefix = chain_tail_fix(entries[..4].to_vec());
        let rep = verify_checkpoints_v2(&prefix, Some(&vk)).unwrap();
        assert_eq!(rep.authenticated, 1);
    }

    /// Battery (c): a checkpoint honestly minted for ledger A,
    /// spliced into ledger B (same length, different history),
    /// re-stamped so the unkeyed chain verifies. The root it names is
    /// not B's head — refused.
    #[test]
    fn v2_spliced_checkpoint_from_other_ledger_fails() {
        let sk = ed();
        let a = chain(vec![rec("claim", 0), rec("claim", 1)]);
        let ck_a = build_signed_record_v2(&sk, &a);
        let mut b = chain(vec![rec("claim", 100), rec("claim", 200)]);
        b.push(ck_a);
        let b = chain_tail_fix(b);
        ledger::verify_chain(&b).unwrap();
        let vk = sk.verifying_key();
        let err = verify_checkpoints_v2(&b, Some(&vk)).unwrap_err();
        assert!(format!("{err}").contains("root mismatch"), "{err}");
    }

    /// Battery (e): verification under a different key refuses —
    /// the signer_key_id does not match the verification key.
    #[test]
    fn v2_wrong_key_fails() {
        let entries = honest_v2_chain();
        let wrong_vk = ed_wrong().verifying_key();
        let err = verify_checkpoints_v2(&entries, Some(&wrong_vk)).unwrap_err();
        assert!(format!("{err}").contains("different key"), "{err}");
    }

    #[test]
    fn v2_forged_signature_fails() {
        let mut entries = honest_v2_chain();
        let ck_idx = entries.iter().position(is_ed25519_checkpoint).unwrap();
        let sig = strf(&entries[ck_idx], "signature").unwrap().to_string();
        let mut chars: Vec<char> = sig.chars().collect();
        let last = chars.len() - 1;
        chars[last] = if chars[last] == '0' { '1' } else { '0' };
        entries[ck_idx].insert("signature".into(), json!(chars.iter().collect::<String>()));
        let entries = chain_tail_fix(entries);
        ledger::verify_chain(&entries).unwrap();
        let vk = ed().verifying_key();
        let err = verify_checkpoints_v2(&entries, Some(&vk)).unwrap_err();
        assert!(format!("{err}").contains("signature invalid"), "{err}");
    }

    #[test]
    fn v2_broken_prev_checkpoint_link_fails() {
        let mut entries = honest_v2_chain();
        let ck2_idx = entries.iter().rposition(is_ed25519_checkpoint).unwrap();
        entries[ck2_idx].insert("prev_checkpoint".into(), json!(GENESIS));
        let entries = chain_tail_fix(entries);
        ledger::verify_chain(&entries).unwrap();
        let vk = ed().verifying_key();
        let err = verify_checkpoints_v2(&entries, Some(&vk)).unwrap_err();
        assert!(format!("{err}").contains("link broken"), "{err}");
    }

    #[test]
    fn v2_signed_checkpoint_without_verification_key_fails() {
        let entries = honest_v2_chain();
        let err = verify_checkpoints_v2(&entries, None).unwrap_err();
        assert!(format!("{err}").contains("no verification key"), "{err}");
    }

    /// Battery (f): a legacy unsigned checkpoint (the live ledger's
    /// exact shape — no `records` field) is reported by line, never
    /// counted as authenticated, and never fails the chain; a v2
    /// checkpoint after it still authenticates.
    #[test]
    fn v2_unsigned_checkpoints_reported_not_failed() {
        let sk = ed();
        let base = chain(vec![rec("claim", 0), rec("claim", 1)]);
        let mut m = Map::new();
        m.insert("kind".into(), json!("checkpoint"));
        m.insert(
            "root".into(),
            json!(strf(base.last().unwrap(), "hash").unwrap()),
        );
        m.insert("algorithm".into(), json!("sha256"));
        m.insert("signed".into(), json!(false));
        let mut all = base;
        all.push(m);
        let stamped = chain_tail_fix(all);
        let ck = build_signed_record_v2(&sk, &stamped);
        let mut all2 = stamped.clone();
        all2.push(ck);
        let all2 = chain_tail_fix(all2);
        ledger::verify_chain(&all2).unwrap();
        let vk = sk.verifying_key();
        let rep = verify_checkpoints_v2(&all2, Some(&vk)).unwrap();
        assert_eq!(rep.authenticated, 1);
        assert_eq!(rep.unsigned, vec![3]);
        assert_eq!(unsigned_checkpoint_lines(&all2), vec![3]);
        // Unsigned-only prefix, no key provided: still just a report.
        let rep2 = verify_checkpoints_v2(&stamped, None).unwrap();
        assert_eq!(rep2.unsigned, vec![3]);
        assert_eq!(rep2.authenticated, 0);
    }

    #[test]
    fn v3_binds_ledger_identity_and_v2_stays_legacy_verifiable() {
        let sk = ed();
        let vk = sk.verifying_key();
        let base = chain(vec![rec("claim", 0), rec("claim", 1)]);
        // v3 honest: authenticates, not legacy.
        let ck3 = build_signed_record_v3(&sk, &base);
        let mut all = base.clone();
        all.push(ck3);
        let all = chain_tail_fix(all);
        let rep = verify_checkpoints_v2(&all, Some(&vk)).unwrap();
        assert_eq!(rep.authenticated, 1);
        assert_eq!(rep.legacy_v2, 0);
        // Cross-ledger transplant: same root/records/prev, different
        // genesis identity -> rejected by ledger_id.
        let mut evil = all.clone();
        evil[0].insert("hash".into(), json!("f".repeat(64)));
        assert!(verify_checkpoints_v2(&evil, Some(&vk)).is_err());
        // v2 legacy: still verifies, reported legacy.
        let ck2 = build_signed_record_v2(&sk, &base);
        let mut all2 = base;
        all2.push(ck2);
        let all2 = chain_tail_fix(all2);
        let rep2 = verify_checkpoints_v2(&all2, Some(&vk)).unwrap();
        assert_eq!(rep2.authenticated, 1);
        assert_eq!(rep2.legacy_v2, 1);
    }
}
