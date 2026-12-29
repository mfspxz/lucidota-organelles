//! Signed revision lineage for CANON stores (M07).
//!
//! The store's hash chain (store::verify_chain) proves a kind file was
//! not edited *without* rewriting the chain — but a full chain rewrite
//! (recompute every hash, repair every prev_hash) defeats it, because
//! hashes are public. A lineage is *signed* when every record carries
//! an ed25519 signature, made by the store writer's key, over the
//! record's canonical bytes — the same canonical form the chain hash
//! covers, with the record's `hash` included and the system fields
//! `sig`/`key_id` excluded. A rewrite attacker can repair hashes; they
//! cannot repair signatures. Verification therefore runs in two
//! layers: the hash chain (store::verify_chain) and, here, per-record
//! signature verification plus supersession consistency (every
//! `supersedes` target must name a record of the lineage — a defeat
//! attributed to a record that does not exist is refused).
//!
//! Keys are the deployment keys of deploy.rs: `key_id` is the first
//! 16 hex chars of sha256(verifying-key bytes), the same derivation
//! deploy::issue_manifest stamps on manifests (and the wsign shape).
//! Unsigned records are the pre-M07 legacy state: they are counted in
//! the report, never silently treated as verified.

use crate::cjson;
use crate::store::StoreError;
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{:02x}", b)).collect()
}

fn unhex(s: &str) -> Result<Vec<u8>, LineageError> {
    if s.len() % 2 != 0 || !s.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(LineageError::Malformed(
            "signature is not even-length hex".into(),
        ));
    }
    (0..s.len())
        .step_by(2)
        .map(|i| {
            u8::from_str_radix(&s[i..i + 2], 16).map_err(|e| LineageError::Malformed(e.to_string()))
        })
        .collect()
}

/// The key id a verifying key answers to (deploy.rs derivation).
pub fn key_id(vk: &VerifyingKey) -> String {
    hex(&Sha256::digest(vk.to_bytes()))[..16].to_string()
}

/// The bytes a record's signature covers: canonical JSON of the record
/// including `hash`, excluding the signature system fields.
fn signing_bytes(entry: &Map<String, Value>) -> Result<Vec<u8>, LineageError> {
    let mut m = entry.clone();
    m.remove("sig");
    m.remove("key_id");
    cjson::canonical(&Value::Object(m))
        .map(|s| s.into_bytes())
        .map_err(LineageError::Canonical)
}

/// Sign a chained record (it must already carry its `hash`, i.e. be in
/// the form store::append writes). Returns (sig_hex, key_id).
pub fn sign_entry(
    key: &SigningKey,
    entry: &Map<String, Value>,
) -> Result<(String, String), LineageError> {
    if entry.get("hash").and_then(|v| v.as_str()).is_none() {
        return Err(LineageError::Malformed(
            "record carries no hash — sign only chained records".into(),
        ));
    }
    let vk = key.verifying_key();
    let sig: Signature = key.sign(&signing_bytes(entry)?);
    Ok((hex(&sig.to_bytes()), key_id(&vk)))
}

#[derive(Debug, PartialEq)]
pub enum LineageError {
    /// A signed record's signature does not verify under the key.
    BadSignature {
        index: usize,
        id: String,
    },
    /// A record was signed under a different key than the one given.
    KeyMismatch {
        index: usize,
        id: String,
        found: String,
    },
    /// A record is malformed for lineage purposes.
    Malformed(String),
    /// A supersession names a record that is not in the lineage.
    DanglingSupersession {
        from: String,
        to: String,
    },
    Canonical(String),
}

impl std::fmt::Display for LineageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LineageError::BadSignature { index, id } => {
                write!(
                    f,
                    "lineage: record #{index} ({id}) signature does not verify"
                )
            }
            LineageError::KeyMismatch { index, id, found } => {
                write!(
                    f,
                    "lineage: record #{index} ({id}) signed under key {found}, not the verifying key"
                )
            }
            LineageError::Malformed(m) => write!(f, "lineage: {m}"),
            LineageError::DanglingSupersession { from, to } => {
                write!(
                    f,
                    "lineage: supersession {from} -> {to} names a record outside the lineage"
                )
            }
            LineageError::Canonical(m) => write!(f, "lineage: canonicalization: {m}"),
        }
    }
}

impl From<LineageError> for StoreError {
    fn from(e: LineageError) -> Self {
        StoreError::Semantic(e.to_string())
    }
}

/// Outcome of a lineage verification: how many records were
/// signature-verified, and how many carry no signature (legacy).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct LineageReport {
    pub verified_signed: usize,
    pub unsigned: usize,
}

/// Verify the signed lineage of one kind's entries under `vk`.
///
/// Every signed record must verify under `vk` and carry `vk`'s key id.
/// Every `supersedes` field must name an id in `known_ids` (the caller
/// passes the union of ids across kinds; in-kind targets are added
/// here). Hash-chain integrity is store::verify_chain's layer and is
/// NOT repeated — run both (api::Canon::open_verified does).
pub fn verify_lineage(
    entries: &[Map<String, Value>],
    vk: &VerifyingKey,
    known_ids: &BTreeSet<String>,
) -> Result<LineageReport, LineageError> {
    let want = key_id(vk);
    let mut ids: BTreeSet<String> = known_ids.clone();
    for e in entries {
        if let Some(id) = e.get("id").and_then(|v| v.as_str()) {
            ids.insert(id.to_string());
        }
    }
    let mut report = LineageReport::default();
    for (i, e) in entries.iter().enumerate() {
        let id = e
            .get("id")
            .and_then(|v| v.as_str())
            .unwrap_or("<no id>")
            .to_string();
        match (
            e.get("sig").and_then(|v| v.as_str()),
            e.get("key_id").and_then(|v| v.as_str()),
        ) {
            (Some(sig_hex), Some(kid)) => {
                if kid != want {
                    return Err(LineageError::KeyMismatch {
                        index: i,
                        id,
                        found: kid.to_string(),
                    });
                }
                let raw = unhex(sig_hex)?;
                let sig = Signature::from_slice(&raw).map_err(|_| {
                    LineageError::Malformed(format!("record #{i} ({id}) signature is not 64 bytes"))
                })?;
                vk.verify(&signing_bytes(e)?, &sig)
                    .map_err(|_| LineageError::BadSignature {
                        index: i,
                        id: id.clone(),
                    })?;
                report.verified_signed += 1;
            }
            (None, None) => report.unsigned += 1,
            _ => {
                return Err(LineageError::Malformed(format!(
                    "record #{i} ({id}) carries only one of sig/key_id — a half-signed record is refused"
                )));
            }
        }
        if let Some(to) = e.get("supersedes").and_then(|v| v.as_str()) {
            if !ids.contains(to) {
                return Err(LineageError::DanglingSupersession {
                    from: id,
                    to: to.to_string(),
                });
            }
        }
    }
    Ok(report)
}

/// Cross-kind supersession consistency: every supersessions record's
/// `from` and `to` must name records in `known_ids`.
pub fn check_supersessions(
    supersessions: &[Map<String, Value>],
    known_ids: &BTreeSet<String>,
) -> Result<(), LineageError> {
    for s in supersessions {
        let from = s.get("from").and_then(|v| v.as_str()).unwrap_or("");
        let to = s.get("to").and_then(|v| v.as_str()).unwrap_or("");
        if !known_ids.contains(from) {
            return Err(LineageError::DanglingSupersession {
                from: from.to_string(),
                to: to.to_string(),
            });
        }
        if !known_ids.contains(to) {
            return Err(LineageError::DanglingSupersession {
                from: from.to_string(),
                to: to.to_string(),
            });
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store;

    fn key() -> SigningKey {
        SigningKey::from_bytes(&[7u8; 32])
    }

    /// Build a chained, signed lineage in memory, exactly as
    /// store::append + append_signed write it.
    fn lineage() -> Vec<Map<String, Value>> {
        let k = key();
        let mut prev = store::GENESIS.to_string();
        let mut out = Vec::new();
        for (id, text, supersedes) in [
            ("D-1", "first decision", None),
            ("D-2", "second decision", Some("D-1")),
            ("D-3", "third decision", None),
        ] {
            let mut e = Map::new();
            e.insert("kind".into(), Value::String("decision".into()));
            e.insert("id".into(), Value::String(id.into()));
            e.insert("decision".into(), Value::String(text.into()));
            if let Some(s) = supersedes {
                e.insert("supersedes".into(), Value::String(s.into()));
            }
            e.insert("schema".into(), Value::Number(store::SCHEMA.into()));
            e.insert("prev_hash".into(), Value::String(prev.clone()));
            let h = cjson::hash_record(&Value::Object(e.clone())).unwrap();
            e.insert("hash".into(), Value::String(h.clone()));
            let (sig, kid) = sign_entry(&k, &e).unwrap();
            e.insert("sig".into(), Value::String(sig));
            e.insert("key_id".into(), Value::String(kid));
            prev = h;
            out.push(e);
        }
        out
    }

    #[test]
    fn signed_lineage_verifies() {
        let entries = lineage();
        // The hash layer still verifies with the signature fields present.
        store::verify_chain("decisions", &entries).unwrap();
        let r = verify_lineage(&entries, &key().verifying_key(), &BTreeSet::new()).unwrap();
        assert_eq!(
            r,
            LineageReport {
                verified_signed: 3,
                unsigned: 0
            }
        );
    }

    #[test]
    fn chain_rewrite_attack_fails_signature_verification() {
        // THE case that distinguishes signed lineage from hash lineage:
        // mutate a record, recompute its hash, repair every downstream
        // prev_hash/hash. The hash chain verifies clean — the signature
        // layer must refuse, because the attacker cannot re-sign.
        let mut entries = lineage();
        entries[1].insert("decision".into(), Value::String("forged decision".into()));
        let mut prev = entries[0]["hash"].as_str().unwrap().to_string();
        for e in entries.iter_mut().skip(1) {
            e.insert("prev_hash".into(), Value::String(prev.clone()));
            let mut no_hash = e.clone();
            no_hash.remove("hash");
            no_hash.remove("sig");
            no_hash.remove("key_id");
            let h = cjson::hash_record(&Value::Object(no_hash)).unwrap();
            e.insert("hash".into(), Value::String(h.clone()));
            prev = h;
        }
        store::verify_chain("decisions", &entries).unwrap(); // hash layer: fooled
        let err = verify_lineage(&entries, &key().verifying_key(), &BTreeSet::new()).unwrap_err();
        assert!(
            matches!(err, LineageError::BadSignature { .. }),
            "got {err:?}"
        );
    }

    #[test]
    fn wrong_key_and_dangling_supersession_are_refused() {
        let entries = lineage();
        let other = SigningKey::from_bytes(&[9u8; 32]);
        let err = verify_lineage(&entries, &other.verifying_key(), &BTreeSet::new()).unwrap_err();
        assert!(
            matches!(err, LineageError::KeyMismatch { .. }),
            "got {err:?}"
        );

        let mut dangling = lineage();
        dangling[2].insert("supersedes".into(), Value::String("D-GHOST".into()));
        // Re-sign the mutated record so ONLY the supersession dangles.
        let (sig, kid) = sign_entry(&key(), &dangling[2]).unwrap();
        dangling[2].insert("sig".into(), Value::String(sig));
        dangling[2].insert("key_id".into(), Value::String(kid));
        let err = verify_lineage(&dangling, &key().verifying_key(), &BTreeSet::new()).unwrap_err();
        assert!(
            matches!(err, LineageError::DanglingSupersession { .. }),
            "got {err:?}"
        );
    }
}
