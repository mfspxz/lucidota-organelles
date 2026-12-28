//! Transport-neutral command dispatch for the `lucid` production
//! binary (nim296 rows 38–41 wire/production-E2E tranche).
//!
//! One [`CommandHost::dispatch`] serves both transports — one-shot
//! argv (`lucid call --input JSON`) and stdin JSONL (`lucid serve`) —
//! so the same command yields the same output and the same stable
//! `receipt_hash` (sha256 over op + input + ok + output/error) on
//! either transport. Stateful legs: the correction store is durable
//! hash-chained JSONL (survives SIGKILL/restart, chain verified on
//! open); the fleet supervisor is in-process state for the serve
//! session (epoch fencing enforced, stale owners denied).
//!
//! Denials are first-class responses, never silent: gate Unknown,
//! blank-evidence handoff, and stale-epoch fleet ops all return
//! `ok:false` with a verdict and a receipt hash.

use crate::correction::CorrectionStore;
use crate::fleet::{DaemonState, Heartbeat, Role, Supervisor};
use crate::gate::{evaluate_resolved, Claim, EvidenceRef, FileEvidenceResolver, Verdict};
use crate::lint::lint_text;
use crate::receipt::WorkerReceipt;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::Path;

pub struct CommandHost {
    store: CorrectionStore,
    supervisor: Supervisor,
}

impl CommandHost {
    pub fn open(store_path: &Path) -> std::io::Result<Self> {
        Ok(Self {
            store: CorrectionStore::open(store_path)?,
            supervisor: Supervisor::new(60),
        })
    }

    /// Dispatch one request `{"op": "...", "input": {...}}`.
    pub fn dispatch(&mut self, req: &Value) -> Value {
        let op = req.get("op").and_then(Value::as_str).unwrap_or("");
        let input = req.get("input").cloned().unwrap_or_else(|| json!({}));
        let (ok, verdict, body) = self.execute(op, &input);
        let receipt_hash = receipt_hash(op, &input, ok, &body);
        let mut resp = json!({
            "ok": ok,
            "verdict": verdict,
            "op": op,
            "receipt_hash": receipt_hash,
        });
        if ok {
            resp["output"] = body;
        } else {
            resp["error"] = body;
        }
        resp
    }

    /// Dispatch one stdin JSONL line; malformed lines are Rejected,
    /// never fatal to the serve loop.
    pub fn dispatch_line(&mut self, line: &str) -> Value {
        match serde_json::from_str::<Value>(line) {
            Ok(req) if req.get("op").and_then(Value::as_str).is_some() => self.dispatch(&req),
            Ok(_) => json!({"ok": false, "verdict": "Rejected",
                            "error": "request requires string op"}),
            Err(e) => json!({"ok": false, "verdict": "Rejected",
                             "error": format!("malformed JSON line: {e}")}),
        }
    }

    fn execute(&mut self, op: &str, input: &Value) -> (bool, &'static str, Value) {
        let s = |k: &str| input.get(k).and_then(Value::as_str).map(str::to_string);
        match op {
            // Row 39: host-resolved evidence gate. Caller flags never
            // move the verdict; pointers must name real files.
            "gate" => {
                let Some(claim_text) = s("claim") else {
                    return rejected("gate requires input.claim");
                };
                let mut claim = Claim::new(&claim_text);
                if let Some(ev) = input.get("evidence").and_then(Value::as_array) {
                    for p in ev.iter().filter_map(Value::as_str) {
                        claim = claim.with_evidence(EvidenceRef::unverified(p));
                    }
                }
                let v = evaluate_resolved(
                    &claim,
                    &FileEvidenceResolver {
                        observer: "lucid-command".into(),
                    },
                );
                let verdict = match v.verdict {
                    Verdict::Proven => "Proven",
                    Verdict::Disproven => "Disproven",
                    Verdict::Unknown => "Unknown",
                };
                (
                    v.verdict == Verdict::Proven,
                    verdict,
                    json!({"claim_laundering_suspect": v.claim_laundering_suspect,
                           "notes": v.notes}),
                )
            }
            // Row 40: durable hash-chained correction memory.
            "correct.add" => {
                let (Some(rule), Some(category), Some(source)) =
                    (s("rule"), s("category"), s("source"))
                else {
                    return rejected("correct.add requires rule, category, source");
                };
                match self.store.add(&rule, &category, &source) {
                    Ok(c) => (true, "Ok", serde_json::to_value(c).unwrap()),
                    Err(e) => (false, "Failed", json!(e.to_string())),
                }
            }
            "correct.list" => {
                let category = s("category");
                let items: Vec<Value> = self
                    .store
                    .list()
                    .iter()
                    .filter(|c| category.as_deref().is_none_or(|cat| c.category == cat))
                    .map(|c| serde_json::to_value(c).unwrap())
                    .collect();
                (true, "Ok", json!({"corrections": items}))
            }
            "correct.find" => {
                let Some(query) = s("query") else {
                    return rejected("correct.find requires input.query");
                };
                let items: Vec<Value> = self
                    .store
                    .find(&query)
                    .iter()
                    .map(|c| serde_json::to_value(c).unwrap())
                    .collect();
                (true, "Ok", json!({"corrections": items}))
            }
            "correct.verify" => (
                self.store.verify_chain(),
                if self.store.verify_chain() {
                    "Ok"
                } else {
                    "Failed"
                },
                json!({"valid": self.store.verify_chain(), "len": self.store.len()}),
            ),
            "lint" => {
                let Some(text) = s("text") else {
                    return rejected("lint requires input.text");
                };
                let hits: Vec<Value> = lint_text(&text)
                    .iter()
                    .map(|h| {
                        json!({"phrase": h.phrase, "line": h.line,
                                    "replacement": h.replacement, "context": h.context})
                    })
                    .collect();
                (
                    hits.is_empty(),
                    if hits.is_empty() { "Ok" } else { "Denied" },
                    json!({"hits": hits}),
                )
            }
            // Row 38: fleet supervisor with epoch fencing.
            "fleet.register" => {
                let Some(daemon) = s("daemon") else {
                    return rejected("fleet.register requires input.daemon");
                };
                let epoch = self.supervisor.register(&daemon);
                (true, "Ok", json!({"daemon": daemon, "epoch": epoch}))
            }
            "fleet.enqueue" => {
                let (Some(id), Some(payload)) = (s("id"), s("payload")) else {
                    return rejected("fleet.enqueue requires id and payload");
                };
                self.supervisor.enqueue(&id, &payload);
                (
                    true,
                    "Ok",
                    json!({"queue_depth": self.supervisor.queue_depth()}),
                )
            }
            "fleet.claim" => {
                let Some(daemon) = s("daemon") else {
                    return rejected("fleet.claim requires input.daemon");
                };
                let epoch = input.get("epoch").and_then(Value::as_u64);
                match self.supervisor.claim(&daemon, epoch) {
                    Some(task) => (
                        true,
                        "Ok",
                        json!({"task": task.id, "payload": task.payload}),
                    ),
                    None => (
                        false,
                        "Denied",
                        json!("no claim: stale epoch, unregistered daemon, or empty queue"),
                    ),
                }
            }
            "fleet.complete" => {
                let (Some(daemon), Some(task)) = (s("daemon"), s("task")) else {
                    return rejected("fleet.complete requires daemon and task");
                };
                let epoch = input.get("epoch").and_then(Value::as_u64);
                if self.supervisor.complete(&daemon, epoch, &task) {
                    (true, "Ok", json!({"completed": task}))
                } else {
                    (
                        false,
                        "Denied",
                        json!("complete refused: stale epoch or task not held by daemon"),
                    )
                }
            }
            "fleet.heartbeat" => {
                let Some(daemon) = s("daemon") else {
                    return rejected("fleet.heartbeat requires input.daemon");
                };
                let seq = input.get("seq").and_then(Value::as_u64).unwrap_or(1);
                let mut hb = Heartbeat::now(&daemon, Role::Worker, DaemonState::Running, seq);
                if let Some(epoch) = input.get("epoch").and_then(Value::as_u64) {
                    hb = hb.with_owner(epoch);
                }
                match self.supervisor.heartbeat(hb) {
                    Ok(()) => (true, "Ok", json!({"daemon": daemon, "seq": seq})),
                    Err(e) => (false, "Denied", json!(e)),
                }
            }
            // Row 41: worker receipt handoff. Honestly unsigned — the
            // response says so; blank evidence is denied outright.
            "receipt.handoff" => {
                let (Some(worker), Some(task)) = (s("worker"), s("task")) else {
                    return rejected("receipt.handoff requires worker and task");
                };
                let mut receipt = WorkerReceipt::new(&worker, &task);
                if let Some(ev) = input.get("evidence").and_then(Value::as_array) {
                    for e in ev.iter().filter_map(Value::as_str) {
                        receipt.add_evidence(e);
                    }
                }
                match receipt.ready_for_audit() {
                    Ok(h) => (
                        true,
                        "Ok",
                        json!({
                            "worker_id": h.worker_id, "task": h.task,
                            "evidence": h.evidence, "signed": false,
                        }),
                    ),
                    Err(e) => (false, "Denied", json!(e.to_string())),
                }
            }
            _ => (false, "Rejected", json!(format!("unknown op '{op}'"))),
        }
    }
}

fn rejected(msg: &str) -> (bool, &'static str, Value) {
    (false, "Rejected", json!(msg))
}

/// Stable receipt hash over the exact command and its outcome.
/// Timestamps are excluded by construction (outputs carry none), so
/// the same command on either transport hashes identically; a mutated
/// command or outcome hashes differently.
fn receipt_hash(op: &str, input: &Value, ok: bool, body: &Value) -> String {
    let canonical = json!({"op": op, "input": input, "ok": ok, "body": body});
    let bytes = serde_json::to_vec(&canonical).expect("json serializes");
    let digest = Sha256::digest(&bytes);
    format!(
        "sha256:{}",
        digest
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>()
    )
}
