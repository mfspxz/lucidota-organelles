//! Membrane adapter (codon `fr`) over vendored fabric-records
//! (registry row 51): WAL ReceiptStore commit protocol, hash-chained
//! event log, content store, git policy check. Stateless per call:
//! receipt_commit exercises the real WAL in a fresh temp dir, reopens
//! it (replay), and only then reports the committed receipt; the temp
//! dir is removed. GitInspector (git CLI) and provenance capture
//! (repo filesystem) are deliberately NOT exposed.
use crate::{
    chain::EventLog,
    events::FabricEvent,
    gitpolicy::{GitOperation, GitPolicy},
    receipts::ReceiptStore,
    store::{digest_bytes, ContentStore},
};
use fabric_types::TaskId;
use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
use organelle_manifest::{
    Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
    MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

fn err(m: impl Into<String>) -> OrganelleError {
    OrganelleError::new("rejected", m)
}
static SEQ: AtomicU64 = AtomicU64::new(0);

fn receipt_commit(input: &Value) -> Result<Value, OrganelleError> {
    let task = TaskId::new(
        input["task_id"]
            .as_str()
            .ok_or_else(|| err("task_id required"))?,
    )
    .map_err(|e| err(e.to_string()))?;
    let attempt = input["attempt"].as_u64().unwrap_or(1) as u32;
    let evidence = input["evidence"]
        .as_array()
        .ok_or_else(|| err("evidence array required"))?;
    if evidence.len() > 64 {
        return Err(err("evidence capped at 64"));
    }
    let n = SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("fr-receipt-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let run = (|| -> Result<Value, OrganelleError> {
        let mut store = ReceiptStore::open(&dir).map_err(|e| err(e.to_string()))?;
        store
            .begin_attempt(&task, attempt)
            .map_err(|e| err(e.to_string()))?;
        for ev in evidence {
            store
                .record_evidence(
                    &task,
                    attempt,
                    ev["name"]
                        .as_str()
                        .ok_or_else(|| err("evidence[].name required"))?,
                    ev["digest"]
                        .as_str()
                        .ok_or_else(|| err("evidence[].digest required"))?,
                )
                .map_err(|e| err(e.to_string()))?;
        }
        // commit_attempt itself enforces >=1 evidence; empty evidence errors here.
        let digest = store
            .commit_attempt(&task, attempt)
            .map_err(|e| err(e.to_string()))?;
        drop(store);
        // Reopen: WAL replay must surface exactly this committed receipt.
        let reopened = ReceiptStore::open(&dir).map_err(|e| err(e.to_string()))?;
        let rec = reopened
            .get_receipt(&task, attempt)
            .ok_or_else(|| err("receipt invisible after WAL replay"))?;
        Ok(
            json!({"task_id": task.as_str(), "attempt": attempt, "status": "COMMITTED",
            "receipt_digest": digest, "replayed_digest": rec.receipt_digest,
            "evidence_count": rec.evidence.len(), "committed_total": reopened.committed().len()}),
        )
    })();
    let _ = std::fs::remove_dir_all(&dir);
    run
}

pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "receipt_commit" => receipt_commit(input),
        "event_chain" => {
            let events: Vec<FabricEvent> = serde_json::from_value(input["events"].clone())
                .map_err(|e| err(format!("events: {e}")))?;
            if events.len() > 256 {
                return Err(err("events capped at 256"));
            }
            let mut log = EventLog::new();
            for e in events {
                log.append(e);
            }
            log.verify().map_err(|e| err(e.to_string()))?;
            // Round-trip through from_records (untrusted-input choke point).
            let records = log.records().to_vec();
            let log2 = EventLog::from_records(records).map_err(|e| err(e.to_string()))?;
            Ok(
                json!({"records": log2.records().len(), "head_hash": log2.head_hash().0, "verified": true}),
            )
        }
        "content_store" => {
            let texts = input["texts"]
                .as_array()
                .ok_or_else(|| err("texts array required"))?;
            if texts.len() > 256 {
                return Err(err("texts capped at 256"));
            }
            let mut store = ContentStore::new();
            let mut digests = Vec::new();
            for t in texts {
                let s = t.as_str().ok_or_else(|| err("texts[] must be strings"))?;
                if s.len() > 262_144 {
                    return Err(err("text capped at 256KiB"));
                }
                let d = store.put(s.as_bytes());
                if store.get(&d) != Some(s.as_bytes()) {
                    return Err(err("content roundtrip mismatch"));
                }
                digests.push(d.0);
            }
            Ok(json!({"digests": digests, "stored": store.len(),
                "check_digest": digest_bytes(b"abc").0}))
        }
        "git_policy" => {
            let policy: GitPolicy = serde_json::from_value(input["policy"].clone())
                .map_err(|e| err(format!("policy: {e}")))?;
            let operation: GitOperation = serde_json::from_value(input["operation"].clone())
                .map_err(|e| err(format!("operation: {e}")))?;
            match policy.check_operation(&operation) {
                Ok(()) => Ok(json!({"permitted": true})),
                Err(e) => Ok(json!({"permitted": false, "reason": e.to_string()})),
            }
        }
        _ => Err(OrganelleError::not_found(format!("unknown op {op}"))),
    }
}
fn contract(op: &str, d: &str) -> Contract {
    Contract {
        op: op.into(),
        description: d.into(),
        input_schema: json!({"type":"object"}),
        mutation_class: Some(MutationClass::ReadOnly),
        required_capability: None,
    }
}
pub fn manifest() -> OrganelleManifest {
    OrganelleManifest { schema_version: MANIFEST_SCHEMA_VERSION.to_string(), name: "fabric-records".to_string(), codon: "fr".to_string(), version: "0.1.0".to_string(),
        description: "fabric-records WAL receipt commit (evidence-required, replay-verified), hash-chained event log, content store, git policy (registry row 51); git-CLI inspector not exposed".to_string(),
        contracts: vec![contract("receipt_commit","begin+evidence+commit in fresh WAL, reopen-replay, report receipt (commit without evidence rejected by library)"),
            contract("event_chain","append events to hash-chained log, verify, from_records round-trip"),
            contract("content_store","put/get content-addressed texts, digests"),
            contract("git_policy","check one git operation against policy (deny-by-default)")],
        authority: Authority { mutation_class: MutationClass::ReadOnly, declared_valence: Valence::Candidate, required_capability: None, granted_capabilities: vec![] },
        transports: Transport::all().to_vec(),
        receipt_policy: ReceiptPolicy { content_addressed: true, algorithm: RECEIPT_ALGORITHM.to_string(), chain: true } }
}
pub struct Wrapped {
    manifest: OrganelleManifest,
}
pub fn organelle() -> Arc<dyn Organelle> {
    Arc::new(Wrapped {
        manifest: manifest(),
    })
}
impl Organelle for Wrapped {
    fn manifest(&self) -> OrganelleManifest {
        self.manifest.clone()
    }
    fn handle(
        &self,
        _c: &CallContext,
        _h: &dyn HostRef,
        op: &str,
        input: Value,
    ) -> Result<Value, OrganelleError> {
        handle_op(op, &input)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn manifest_validates() {
        assert!(organelle_manifest::validate_manifest_json(
            &serde_json::to_value(manifest()).unwrap()
        )
        .is_ok());
    }
    #[test]
    fn receipt_commit_and_evidence_gate() {
        let ok = handle_op("receipt_commit", &json!({"task_id":"T051","attempt":1,"evidence":[{"name":"test","digest":"sha256:abc"}]})).unwrap();
        assert_eq!(ok["status"], "COMMITTED");
        assert_eq!(ok["receipt_digest"], ok["replayed_digest"]);
        assert!(handle_op(
            "receipt_commit",
            &json!({"task_id":"T051","attempt":1,"evidence":[]})
        )
        .is_err());
    }
    #[test]
    fn chain_store_policy() {
        let c = handle_op("event_chain", &json!({"events":[{"timestamp_ms":1,"task_id":"T051","attempt":1,"payload":{"op":"COMPILE","prompt_digest":"sha256:x"}}]})).unwrap();
        assert_eq!(c["verified"], true);
        assert_eq!(c["records"], 1);
        let s = handle_op("content_store", &json!({"texts":["abc","abc","d"]})).unwrap();
        assert_eq!(s["stored"], 2);
        let p = handle_op("git_policy", &json!({"policy":{"allowed_branch_patterns":["wt/*"],"protected_branches":["master"],"push_rules":[],"tags_require_review":true},
            "operation":{"Push":{"branch":"master","remote":"origin","identity":"w1"}}})).unwrap();
        assert_eq!(p["permitted"], false);
    }
}
