//! fabric-dispatch as a native organelle (`de`, registry rows 49/50):
//! the durable effect log (reserve-before-effect, confirm-only exit
//! from UNKNOWN) and lease-based orphan recovery over the production
//! file store, behind the host membrane.
//!
//! State custody: the organelle owns no path choice. Composition
//! enrolls a state directory (beside the host-configured `pl` ledger,
//! itself under an approved write root); every call re-approves both
//! state files through the host write membrane and opens the stores
//! fresh, so a restart — or a second process — sees exactly the
//! durable state, never a cached view. Write ops are gated on
//! `de.write` in-manifest; reads are ungated but still receipted.

use crate::idem::{DurableEffectLog, EffectKind, EffectReceipt, IdempotencyKey, IdempotentOutcome};
use crate::orphan::{
    recover_orphans, AttemptRecord, DurableState, FileDurableState, RecoveryAction,
};
use fabric_types::TaskId;
use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
use organelle_manifest::{
    Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
    MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const EFFECT_LOG_FILE: &str = "fabric-effect-log.jsonl";
pub const ORPHAN_STATE_FILE: &str = "fabric-orphan-state.json";

fn contract(op: &str, description: &str, required: &[&str], write: bool) -> Contract {
    Contract {
        op: op.to_string(),
        description: description.to_string(),
        input_schema: json!({"type": "object", "required": required}),
        mutation_class: Some(if write {
            MutationClass::Write
        } else {
            MutationClass::ReadOnly
        }),
        required_capability: if write {
            Some("de.write".to_string())
        } else {
            None
        },
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        index: 0,
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "fabric-dispatch".to_string(),
        codon: "de".to_string(),
        version: "0.1.0".to_string(),
        description: "durable effect idempotency (reserve/confirm/check, fsync'd, confirm-only exit from UNKNOWN; row 49) + lease-based orphan recovery over the atomic file store (row 50)".to_string(),
        contracts: vec![
            contract("reserve", "durably reserve effect intent before acting; FirstTime only when new, ReservedUnknown on re-reserve, AlreadyPerformed with receipt; optional generation fences stale holders", &["key", "effect", "task_id", "attempt", "reserved_ms"], true),
            contract("confirm", "reconcile a reserved effect with its receipt; refuses unreserved keys and conflicting digests; optional generation/provider_id", &["key", "effect", "task_id", "attempt", "performed_ms", "result_digest"], true),
            contract("check", "consult durable effect state without mutating: first_time | reserved_unknown | already_performed", &["key"], false),
            contract("orphan_put", "write one attempt record into the durable orphan store (blind write, new attempts)", &["record"], true),
            contract("orphan_get", "read one attempt record by task_id+attempt", &["task_id", "attempt"], false),
            contract("orphan_recover", "scan RUNNING attempts; expired leases cancel+requeue atomically, live leases untouched, overflow refused per-record", &["now_ms"], true),
            contract("status", "durable state census: effect keys recorded, RUNNING attempts awaiting recovery scan", &[], false),
        ],
        authority: Authority {
            mutation_class: MutationClass::ReadOnly,
            declared_valence: Valence::Candidate,
            required_capability: None,
            granted_capabilities: vec![],
        },
        transports: Transport::all().to_vec(),
        receipt_policy: ReceiptPolicy {
            content_addressed: true,
            algorithm: RECEIPT_ALGORITHM.to_string(),
            chain: true,
        },
    }
}

pub struct FabricDispatchOrganelle {
    manifest: OrganelleManifest,
    state_dir: PathBuf,
}

/// Enroll the organelle on a composition-chosen state directory. The
/// directory itself is not created here; each call approves the two
/// state files through the host write membrane, which canonicalizes
/// under an approved root or denies.
pub fn organelle_with_state_dir(state_dir: PathBuf) -> Arc<dyn Organelle> {
    Arc::new(FabricDispatchOrganelle {
        manifest: manifest(),
        state_dir,
    })
}

fn failed<E: std::fmt::Display>(e: E) -> OrganelleError {
    OrganelleError::failed(e.to_string())
}

fn req_str<'a>(input: &'a Value, field: &str) -> Result<&'a str, OrganelleError> {
    input[field]
        .as_str()
        .ok_or_else(|| OrganelleError::failed(format!("{field} requires a string")))
}

fn req_u64(input: &Value, field: &str) -> Result<u64, OrganelleError> {
    input[field]
        .as_u64()
        .ok_or_else(|| OrganelleError::failed(format!("{field} requires an unsigned integer")))
}

fn req_u32(input: &Value, field: &str) -> Result<u32, OrganelleError> {
    u32::try_from(req_u64(input, field)?)
        .map_err(|_| OrganelleError::failed(format!("{field} exceeds u32")))
}

fn opt_u32(input: &Value, field: &str) -> Result<Option<u32>, OrganelleError> {
    match input.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(_) => req_u32(input, field).map(Some),
    }
}

fn key_of(input: &Value) -> Result<IdempotencyKey, OrganelleError> {
    IdempotencyKey::new(req_str(input, "key")?).map_err(failed)
}

fn effect_of(input: &Value) -> Result<EffectKind, OrganelleError> {
    serde_json::from_value(json!(req_str(input, "effect")?)).map_err(|_| {
        OrganelleError::failed(
            "effect must be INFERENCE_CALL|ARTIFACT_WRITE|EXTERNAL_POST|LEDGER_APPEND",
        )
    })
}

fn task_of(input: &Value) -> Result<TaskId, OrganelleError> {
    TaskId::new(req_str(input, "task_id")?).map_err(failed)
}

fn outcome_json(outcome: &IdempotentOutcome) -> Value {
    match outcome {
        IdempotentOutcome::FirstTime => json!({"outcome": "first_time"}),
        IdempotentOutcome::ReservedUnknown { reserved_ms } => {
            json!({"outcome": "reserved_unknown", "reserved_ms": reserved_ms})
        }
        IdempotentOutcome::AlreadyPerformed(receipt) => json!({
            "outcome": "already_performed",
            "receipt": serde_json::to_value(receipt).unwrap_or(Value::Null),
        }),
    }
}

impl FabricDispatchOrganelle {
    fn approved(&self, host: &dyn HostRef, file: &str) -> Result<PathBuf, OrganelleError> {
        let raw = self.state_dir.join(file);
        let raw = raw
            .to_str()
            .ok_or_else(|| OrganelleError::failed("fabric state path is not UTF-8"))?;
        host.approve_write_path(raw)
    }

    fn effect_log(&self, host: &dyn HostRef) -> Result<DurableEffectLog, OrganelleError> {
        let path = self.approved(host, EFFECT_LOG_FILE)?;
        DurableEffectLog::open(&path).map_err(failed)
    }

    fn orphan_store(&self, host: &dyn HostRef) -> Result<FileDurableState, OrganelleError> {
        let path = self.approved(host, ORPHAN_STATE_FILE)?;
        FileDurableState::open(path).map_err(failed)
    }
}

impl Organelle for FabricDispatchOrganelle {
    fn manifest(&self) -> OrganelleManifest {
        self.manifest.clone()
    }

    fn handle(
        &self,
        _ctx: &CallContext,
        host: &dyn HostRef,
        op: &str,
        input: Value,
    ) -> Result<Value, OrganelleError> {
        match op {
            "reserve" => {
                let mut log = self.effect_log(host)?;
                let (key, effect, task, attempt, reserved_ms) = (
                    key_of(&input)?,
                    effect_of(&input)?,
                    task_of(&input)?,
                    req_u32(&input, "attempt")?,
                    req_u64(&input, "reserved_ms")?,
                );
                let outcome = match opt_u32(&input, "generation")? {
                    Some(generation) => {
                        log.reserve_fenced(key, effect, task, attempt, reserved_ms, generation)
                    }
                    None => log.reserve(key, effect, task, attempt, reserved_ms),
                }
                .map_err(failed)?;
                Ok(outcome_json(&outcome))
            }
            "confirm" => {
                let mut log = self.effect_log(host)?;
                let receipt = EffectReceipt::new(
                    key_of(&input)?,
                    effect_of(&input)?,
                    task_of(&input)?,
                    req_u32(&input, "attempt")?,
                    req_u64(&input, "performed_ms")?,
                    req_str(&input, "result_digest")?,
                )
                .map_err(failed)?;
                let provider_id = match input.get("provider_id") {
                    None | Some(Value::Null) => None,
                    Some(v) => Some(
                        v.as_str()
                            .ok_or_else(|| OrganelleError::failed("provider_id requires a string"))?
                            .to_string(),
                    ),
                };
                match opt_u32(&input, "generation")? {
                    Some(generation) => log.confirm_fenced(receipt, provider_id, generation),
                    None => log.confirm(receipt, provider_id),
                }
                .map_err(failed)?;
                Ok(json!({"outcome": "confirmed", "key": input["key"]}))
            }
            "check" => {
                let log = self.effect_log(host)?;
                let key = key_of(&input)?;
                let mut out = outcome_json(&log.check(&key));
                out["reservation_generation"] = json!(log.reservation_generation(&key));
                out["fence_generation"] = json!(log.fence_generation(&key));
                Ok(out)
            }
            "orphan_put" => {
                let mut store = self.orphan_store(host)?;
                let record: AttemptRecord = serde_json::from_value(input["record"].clone())
                    .map_err(|e| OrganelleError::failed(format!("record invalid: {e}")))?;
                store.put_attempt(&record).map_err(failed)?;
                Ok(json!({
                    "task_id": record.task_id.as_str(),
                    "attempt": record.attempt,
                    "version": record.version,
                }))
            }
            "orphan_get" => {
                let store = self.orphan_store(host)?;
                let (task, attempt) = (task_of(&input)?, req_u32(&input, "attempt")?);
                match store.get_attempt(&task, attempt) {
                    Some(record) => Ok(json!({
                        "found": true,
                        "record": serde_json::to_value(record).unwrap_or(Value::Null),
                    })),
                    None => {
                        Ok(json!({"found": false, "task_id": task.as_str(), "attempt": attempt}))
                    }
                }
            }
            "orphan_recover" => {
                let mut store = self.orphan_store(host)?;
                let actions =
                    recover_orphans(&mut store, req_u64(&input, "now_ms")?).map_err(failed)?;
                let actions: Vec<Value> = actions
                    .iter()
                    .map(|a| match a {
                        RecoveryAction::Requeued {
                            task_id,
                            from_attempt,
                            to_attempt,
                        } => json!({"action": "requeued", "task_id": task_id.as_str(),
                                    "from_attempt": from_attempt, "to_attempt": to_attempt}),
                        RecoveryAction::LeaseLive { task_id, attempt } => {
                            json!({"action": "lease_live", "task_id": task_id.as_str(), "attempt": attempt})
                        }
                        RecoveryAction::AlreadySettled { task_id, attempt } => {
                            json!({"action": "already_settled", "task_id": task_id.as_str(), "attempt": attempt})
                        }
                        RecoveryAction::OverflowRefused { task_id, attempt } => {
                            json!({"action": "overflow_refused", "task_id": task_id.as_str(), "attempt": attempt})
                        }
                    })
                    .collect();
                Ok(json!({"actions": actions}))
            }
            "status" => {
                let log = self.effect_log(host)?;
                let store = self.orphan_store(host)?;
                Ok(json!({
                    "effect_keys": log.len(),
                    "running_attempts": store.running_attempts().len(),
                    "state_dir": self.state_dir.display().to_string(),
                }))
            }
            _ => Err(OrganelleError::not_found(format!("unknown op {op}"))),
        }
    }
}

/// State directory for a composition whose durable host state lives
/// beside `anchor_file` (the host-configured `pl` ledger): the fabric
/// stores sit in the same approved directory, never a caller path.
pub fn state_dir_beside(anchor_file: &Path) -> PathBuf {
    anchor_file
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."))
}

#[cfg(test)]
mod tests {
    use super::*;
    use organelle_host::Host;

    fn host_in(dir: &Path) -> Arc<Host> {
        let host = Host::new();
        host.set_write_roots(vec![dir.to_path_buf()]).unwrap();
        host.register(organelle_with_state_dir(dir.to_path_buf()))
            .unwrap();
        host
    }

    fn writer() -> CallContext {
        CallContext::new("test", vec!["de.write".to_string()])
    }

    #[test]
    fn reserve_confirm_check_and_orphan_recovery_through_host() {
        let dir = std::env::temp_dir().join(format!("de-organelle-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let host = host_in(&dir);

        // Write without de.write is denied by the host membrane.
        let bare = CallContext::new("test", vec![]);
        assert!(host
            .call(&bare, "de", "reserve", json!({"key": "k1", "effect": "EXTERNAL_POST", "task_id": "task-1", "attempt": 1, "reserved_ms": 100}))
            .is_err());

        let out = host
            .call(&writer(), "de", "reserve", json!({"key": "k1", "effect": "EXTERNAL_POST", "task_id": "task-1", "attempt": 1, "reserved_ms": 100}))
            .unwrap()
            .output;
        assert_eq!(out["outcome"], "first_time");

        // Re-reserve is UNKNOWN, never first_time again.
        let out = host
            .call(&writer(), "de", "reserve", json!({"key": "k1", "effect": "EXTERNAL_POST", "task_id": "task-1", "attempt": 1, "reserved_ms": 200}))
            .unwrap()
            .output;
        assert_eq!(out["outcome"], "reserved_unknown");
        assert_eq!(out["reserved_ms"], 100);

        // Confirming an unreserved key refuses.
        assert!(host
            .call(&writer(), "de", "confirm", json!({"key": "nope", "effect": "EXTERNAL_POST", "task_id": "task-1", "attempt": 1, "performed_ms": 300, "result_digest": "d1"}))
            .is_err());

        host.call(&writer(), "de", "confirm", json!({"key": "k1", "effect": "EXTERNAL_POST", "task_id": "task-1", "attempt": 1, "performed_ms": 300, "result_digest": "d1"}))
            .unwrap();
        let out = host
            .call(&bare, "de", "check", json!({"key": "k1"}))
            .unwrap()
            .output;
        assert_eq!(out["outcome"], "already_performed");
        assert_eq!(out["receipt"]["result_digest"], "d1");

        // Conflicting digest refuses; same digest is an idempotent no-op.
        assert!(host
            .call(&writer(), "de", "confirm", json!({"key": "k1", "effect": "EXTERNAL_POST", "task_id": "task-1", "attempt": 1, "performed_ms": 400, "result_digest": "d2"}))
            .is_err());

        // Orphan recovery: expired RUNNING requeues, live lease untouched.
        for (task, expires) in [("task-dead", 50u64), ("task-live", 10_000u64)] {
            host.call(
                &writer(),
                "de",
                "orphan_put",
                json!({"record": {
                    "task_id": task, "attempt": 1, "state": "RUNNING",
                    "lease_holder": "worker-a", "lease_expires_ms": expires,
                    "version": 3, "outcome_unknown": false,
                }}),
            )
            .unwrap();
        }
        let out = host
            .call(&writer(), "de", "orphan_recover", json!({"now_ms": 1000}))
            .unwrap()
            .output;
        let actions = out["actions"].as_array().unwrap();
        assert_eq!(actions.len(), 2);
        assert!(actions.iter().any(|a| a["action"] == "requeued"
            && a["task_id"] == "task-dead"
            && a["to_attempt"] == 2));
        assert!(actions
            .iter()
            .any(|a| a["action"] == "lease_live" && a["task_id"] == "task-live"));

        let out = host
            .call(
                &bare,
                "de",
                "orphan_get",
                json!({"task_id": "task-dead", "attempt": 2}),
            )
            .unwrap()
            .output;
        assert_eq!(out["found"], true);
        assert_eq!(out["record"]["state"], "READY");

        let out = host.call(&bare, "de", "status", json!({})).unwrap().output;
        assert_eq!(out["effect_keys"], 1);
        assert_eq!(out["running_attempts"], 1);

        // Restart: a fresh host over the same state dir sees the same
        // durable truth (no in-memory cache is load-bearing).
        let host2 = host_in(&dir);
        let out = host2
            .call(&bare, "de", "check", json!({"key": "k1"}))
            .unwrap()
            .output;
        assert_eq!(out["outcome"], "already_performed");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
