//! Row51: durable receipt store adapter — evidence-gated attempt receipts.
//!
//! An attempt's effect is only *proven* when a receipt is committed, and a
//! receipt can only be committed against evidence that actually resolves:
//! at least one [`EvidenceRef`], each carrying a 64-hex sha256 digest that
//! the caller's [`EvidenceResolver`] resolves to bytes whose sha256 equals
//! the claimed digest. Zero refs, malformed digests, unresolvable digests,
//! and forged digests (bytes that hash to something else) are all refused
//! and write nothing.
//!
//! Lifecycle, bound to the `(attempt_id, effect_id)` pair throughout:
//! `begin_attempt` durably records the attempt as unfinished (fsync'd, so a
//! kill between begin and commit leaves it visible in
//! [`ReceiptStore::unfinished`] after reopen — UNKNOWN, never silently
//! dropped and never silently proven); `commit_attempt` moves it to a
//! committed [`Receipt`] in one atomic file replacement (tmp + fsync +
//! rename + directory fsync, under an `fs2` exclusive lock — the same
//! primitives as [`crate::orphan::FileDurableState`]).
//!
//! Rebinding is refused: an `attempt_id` begun (or committed) for one
//! `effect_id` cannot be begun or committed for another, and a committed
//! receipt cannot be replaced by different evidence. Re-committing the
//! identical receipt is idempotent.

use crate::orphan::{atomic_write, ensure_parent_dir, read_if_present, FileLock};
use fabric_types::{FabricError, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Caller seam for resolving evidence digests to the evidence bytes.
/// The store verifies `sha256(bytes) == digest` itself, so a resolver
/// cannot vouch for a forged digest — it can only supply (or fail to
/// supply) the bytes.
pub trait EvidenceResolver {
    /// Return the evidence bytes for `digest`, or `None` if the digest
    /// does not resolve to anything the caller holds.
    fn resolve(&self, digest: &str) -> Option<Vec<u8>>;
}

impl<F> EvidenceResolver for F
where
    F: Fn(&str) -> Option<Vec<u8>>,
{
    fn resolve(&self, digest: &str) -> Option<Vec<u8>> {
        self(digest)
    }
}

/// One piece of evidence backing a receipt: a 64-hex sha256 digest plus a
/// caller locator (path, URI, ledger key — opaque to the store).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvidenceRef {
    /// 64 hex chars: sha256 of the evidence bytes.
    pub digest: String,
    /// Opaque caller locator for the evidence.
    pub locator: String,
}

impl EvidenceRef {
    pub fn new(digest: impl Into<String>, locator: impl Into<String>) -> Self {
        Self {
            digest: digest.into(),
            locator: locator.into(),
        }
    }

    /// Reference the given bytes directly: digest computed, never claimed.
    pub fn of_bytes(bytes: &[u8], locator: impl Into<String>) -> Self {
        Self {
            digest: sha256_hex(bytes),
            locator: locator.into(),
        }
    }
}

/// A committed receipt: proof that `attempt_id`'s `effect_id` happened,
/// backed by `evidence` (always non-empty; enforced at commit).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Receipt {
    pub attempt_id: String,
    pub effect_id: String,
    pub evidence: Vec<EvidenceRef>,
}

/// An attempt that was begun but never committed: its outcome is UNKNOWN.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnfinishedAttempt {
    pub attempt_id: String,
    pub effect_id: String,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct FileState {
    /// attempt_id -> effect_id, begun but not committed.
    unfinished: BTreeMap<String, String>,
    /// attempt_id -> committed receipt.
    receipts: BTreeMap<String, Receipt>,
}

/// File-backed receipt store: one JSON document, mutated under an
/// exclusive file lock with atomic replacement. Every mutation reloads
/// under the lock, applies to a clone, persists (fsync'd), and only then
/// swaps the cache — a refused or failed mutation writes nothing.
#[derive(Debug)]
pub struct ReceiptStore {
    path: PathBuf,
    state: FileState,
}

impl ReceiptStore {
    /// Open (creating parent directories as needed) the store at `path`.
    /// A missing file is an empty store; a corrupt file is an error,
    /// never silently reset.
    pub fn open(path: impl Into<PathBuf>) -> Result<Self> {
        let path = path.into();
        ensure_parent_dir(&path)?;
        let _lock = FileLock::acquire(&path)?;
        let state = Self::load(&path)?;
        Ok(Self { path, state })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn load(path: &Path) -> Result<FileState> {
        match read_if_present(path)? {
            None => Ok(FileState::default()),
            Some(bytes) => serde_json::from_slice(&bytes)
                .map_err(|e| FabricError::MalformedOutput(format!("receipt store file: {e}"))),
        }
    }

    fn persist(path: &Path, state: &FileState) -> Result<()> {
        let bytes = serde_json::to_vec_pretty(state)
            .map_err(|e| FabricError::MalformedOutput(format!("serialize receipts: {e}")))?;
        atomic_write(path, &bytes)
    }

    /// Reload under lock, apply to a clone, persist + swap on success.
    /// An `Err` from `apply` writes nothing.
    fn mutate<T>(&mut self, apply: impl FnOnce(&mut FileState) -> Result<T>) -> Result<T> {
        let _lock = FileLock::acquire(&self.path)?;
        let mut next = Self::load(&self.path)?;
        let out = apply(&mut next)?;
        Self::persist(&self.path, &next)?;
        self.state = next;
        Ok(out)
    }

    /// Durably record `(attempt_id, effect_id)` as begun/unfinished.
    /// Idempotent for the same pair (including after commit: a committed
    /// attempt is not resurrected as unfinished). The same `attempt_id`
    /// bound to a different `effect_id` is a conflict.
    pub fn begin_attempt(&mut self, attempt_id: &str, effect_id: &str) -> Result<()> {
        validate_id("attempt_id", attempt_id)?;
        validate_id("effect_id", effect_id)?;
        let (attempt_id, effect_id) = (attempt_id.to_string(), effect_id.to_string());
        self.mutate(|state| {
            if let Some(receipt) = state.receipts.get(&attempt_id) {
                return check_binding(&attempt_id, &receipt.effect_id, &effect_id);
            }
            match state.unfinished.get(&attempt_id) {
                Some(bound) => check_binding(&attempt_id, bound, &effect_id),
                None => {
                    state.unfinished.insert(attempt_id, effect_id);
                    Ok(())
                }
            }
        })
    }

    /// Commit the receipt for a begun attempt. Requires at least one
    /// evidence ref; every ref's digest must be 64-hex and resolve via
    /// `resolver` to bytes whose sha256 equals the digest. Any refusal
    /// writes nothing and leaves the attempt unfinished. The commit is
    /// fsync'd before returning. Re-committing the identical receipt is
    /// idempotent; different evidence or effect for a committed attempt
    /// is a conflict.
    pub fn commit_attempt(
        &mut self,
        attempt_id: &str,
        effect_id: &str,
        evidence: Vec<EvidenceRef>,
        resolver: &dyn EvidenceResolver,
    ) -> Result<Receipt> {
        validate_id("attempt_id", attempt_id)?;
        validate_id("effect_id", effect_id)?;
        // Evidence gate runs before any state is touched.
        validate_evidence(&evidence, resolver)?;
        let receipt = Receipt {
            attempt_id: attempt_id.to_string(),
            effect_id: effect_id.to_string(),
            evidence,
        };
        self.mutate(|state| {
            if let Some(existing) = state.receipts.get(&receipt.attempt_id) {
                if existing == &receipt {
                    return Ok(existing.clone());
                }
                return Err(FabricError::Conflict(format!(
                    "attempt {} already committed with different effect/evidence",
                    receipt.attempt_id
                )));
            }
            match state.unfinished.get(&receipt.attempt_id) {
                None => Err(FabricError::Conflict(format!(
                    "attempt {} was never begun; refusing to commit",
                    receipt.attempt_id
                ))),
                Some(bound) => {
                    check_binding(&receipt.attempt_id, bound, &receipt.effect_id)?;
                    state.unfinished.remove(&receipt.attempt_id);
                    state
                        .receipts
                        .insert(receipt.attempt_id.clone(), receipt.clone());
                    Ok(receipt)
                }
            }
        })
    }

    /// The committed receipt for `attempt_id`, if any.
    pub fn get_receipt(&self, attempt_id: &str) -> Option<Receipt> {
        self.state.receipts.get(attempt_id).cloned()
    }

    /// Every begun-but-uncommitted attempt, sorted by `attempt_id`.
    /// These are UNKNOWN outcomes: the effect may or may not have happened.
    pub fn unfinished(&self) -> Vec<UnfinishedAttempt> {
        self.state
            .unfinished
            .iter()
            .map(|(attempt_id, effect_id)| UnfinishedAttempt {
                attempt_id: attempt_id.clone(),
                effect_id: effect_id.clone(),
            })
            .collect()
    }
}

fn validate_id(field: &'static str, value: &str) -> Result<()> {
    if value.trim().is_empty() {
        return Err(FabricError::InvalidInput {
            field,
            reason: "must be non-empty".to_string(),
        });
    }
    Ok(())
}

fn check_binding(attempt_id: &str, bound_effect: &str, claimed_effect: &str) -> Result<()> {
    if bound_effect == claimed_effect {
        Ok(())
    } else {
        Err(FabricError::Conflict(format!(
            "attempt {attempt_id} is bound to effect {bound_effect}, not {claimed_effect}"
        )))
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn is_64_hex(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

/// The evidence gate: >= 1 ref, every digest 64-hex, every digest
/// resolving to bytes that actually hash to it.
fn validate_evidence(evidence: &[EvidenceRef], resolver: &dyn EvidenceResolver) -> Result<()> {
    if evidence.is_empty() {
        return Err(FabricError::InvalidInput {
            field: "evidence",
            reason: "commit requires at least one evidence ref".to_string(),
        });
    }
    for ev in evidence {
        if !is_64_hex(&ev.digest) {
            return Err(FabricError::InvalidInput {
                field: "evidence.digest",
                reason: format!("digest {:?} is not 64 hex chars", ev.digest),
            });
        }
        let claimed = ev.digest.to_ascii_lowercase();
        match resolver.resolve(&claimed) {
            None => {
                return Err(FabricError::VerificationFailure(format!(
                    "evidence digest {claimed} does not resolve"
                )));
            }
            Some(bytes) if sha256_hex(&bytes) != claimed => {
                return Err(FabricError::VerificationFailure(format!(
                    "evidence bytes do not hash to claimed digest {claimed} (forged ref)"
                )));
            }
            Some(_) => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn temp_store_path(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "fabric-dispatch-receipts-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        dir.join("receipts.json")
    }

    /// Resolver backed by a digest -> bytes map, as a caller holding the
    /// evidence blobs would provide.
    fn resolver_for(blobs: &[&[u8]]) -> impl Fn(&str) -> Option<Vec<u8>> {
        let map: HashMap<String, Vec<u8>> =
            blobs.iter().map(|b| (sha256_hex(b), b.to_vec())).collect();
        move |digest: &str| map.get(digest).cloned()
    }

    #[test]
    fn commit_with_resolving_evidence_survives_restart_identical() {
        let path = temp_store_path("commit");
        let evidence = vec![EvidenceRef::of_bytes(b"effect output", "blob://out")];
        let resolver = resolver_for(&[b"effect output"]);
        let committed;
        {
            let mut s = ReceiptStore::open(&path).unwrap();
            s.begin_attempt("A1", "E1").unwrap();
            committed = s
                .commit_attempt("A1", "E1", evidence.clone(), &resolver)
                .unwrap();
            assert_eq!(committed.evidence, evidence);
            assert!(s.unfinished().is_empty());
        }
        {
            let s = ReceiptStore::open(&path).unwrap();
            assert_eq!(s.get_receipt("A1"), Some(committed));
            assert!(s.unfinished().is_empty());
        }
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn kill_between_begin_and_commit_leaves_unfinished_visible() {
        let path = temp_store_path("kill");
        {
            let mut s = ReceiptStore::open(&path).unwrap();
            s.begin_attempt("A2", "E2").unwrap();
        } // killed: no commit
        {
            let s = ReceiptStore::open(&path).unwrap();
            assert_eq!(
                s.unfinished(),
                vec![UnfinishedAttempt {
                    attempt_id: "A2".to_string(),
                    effect_id: "E2".to_string(),
                }]
            );
            assert!(s.get_receipt("A2").is_none());
        }
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn zero_evidence_refs_refused_and_attempt_stays_unfinished() {
        let path = temp_store_path("zero");
        let mut s = ReceiptStore::open(&path).unwrap();
        s.begin_attempt("A3", "E3").unwrap();
        let resolver = resolver_for(&[]);
        assert!(s.commit_attempt("A3", "E3", vec![], &resolver).is_err());
        assert_eq!(s.unfinished().len(), 1);
        assert!(s.get_receipt("A3").is_none());
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn forged_and_unresolvable_and_malformed_digests_refused() {
        let path = temp_store_path("forged");
        let mut s = ReceiptStore::open(&path).unwrap();
        s.begin_attempt("A4", "E4").unwrap();

        // Forged: digest claims one blob, resolver returns different bytes.
        let claimed = sha256_hex(b"real evidence");
        let forged_resolver = |_: &str| Some(b"attacker bytes".to_vec());
        let ev = vec![EvidenceRef::new(claimed.clone(), "blob://x")];
        assert!(s.commit_attempt("A4", "E4", ev, &forged_resolver).is_err());

        // Unresolvable: well-formed digest, resolver holds nothing.
        let empty_resolver = resolver_for(&[]);
        let ev = vec![EvidenceRef::new(claimed, "blob://x")];
        assert!(s.commit_attempt("A4", "E4", ev, &empty_resolver).is_err());

        // Malformed: not 64 hex.
        for bad in ["abc123", &"z".repeat(64), &"a".repeat(63)] {
            let ev = vec![EvidenceRef::new(bad, "blob://x")];
            assert!(
                s.commit_attempt("A4", "E4", ev, &empty_resolver).is_err(),
                "digest {bad:?} must be refused"
            );
        }

        // Nothing landed through any refusal; a genuine commit still works.
        assert_eq!(s.unfinished().len(), 1);
        assert!(s.get_receipt("A4").is_none());
        let resolver = resolver_for(&[b"real evidence"]);
        let ev = vec![EvidenceRef::of_bytes(b"real evidence", "blob://x")];
        s.commit_attempt("A4", "E4", ev, &resolver).unwrap();
        assert!(s.unfinished().is_empty());
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn attempt_effect_binding_is_enforced() {
        let path = temp_store_path("binding");
        let mut s = ReceiptStore::open(&path).unwrap();
        s.begin_attempt("A5", "E5").unwrap();
        // Re-begin same pair: idempotent. Different effect: conflict.
        s.begin_attempt("A5", "E5").unwrap();
        assert!(s.begin_attempt("A5", "OTHER").is_err());
        // Commit under a different effect: refused, still unfinished.
        let resolver = resolver_for(&[b"proof"]);
        let ev = vec![EvidenceRef::of_bytes(b"proof", "blob://p")];
        assert!(s
            .commit_attempt("A5", "OTHER", ev.clone(), &resolver)
            .is_err());
        assert_eq!(s.unfinished().len(), 1);
        // Commit never-begun attempt: refused.
        assert!(s
            .commit_attempt("NEVER", "E5", ev.clone(), &resolver)
            .is_err());
        // Correct binding commits; identical re-commit idempotent;
        // different evidence for the committed attempt conflicts;
        // re-begin does not resurrect it as unfinished.
        let receipt = s.commit_attempt("A5", "E5", ev.clone(), &resolver).unwrap();
        assert_eq!(
            s.commit_attempt("A5", "E5", ev, &resolver).unwrap(),
            receipt
        );
        let resolver2 = resolver_for(&[b"other proof"]);
        let ev2 = vec![EvidenceRef::of_bytes(b"other proof", "blob://q")];
        assert!(s.commit_attempt("A5", "E5", ev2, &resolver2).is_err());
        s.begin_attempt("A5", "E5").unwrap();
        assert!(s.unfinished().is_empty());
        assert_eq!(s.get_receipt("A5"), Some(receipt));
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn empty_ids_refused() {
        let path = temp_store_path("empty-ids");
        let mut s = ReceiptStore::open(&path).unwrap();
        assert!(s.begin_attempt("", "E6").is_err());
        assert!(s.begin_attempt("A6", "  ").is_err());
        assert!(s.unfinished().is_empty());
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }
}
