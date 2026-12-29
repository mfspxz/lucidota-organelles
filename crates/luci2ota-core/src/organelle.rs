//! Membrane adapter (codon `l1`) over the vendored luci2ota-core
//! library: ReadyQueue (registry row 170) + core primitives
//! evidence/HLC/lifecycle/working-set/canon/digest (row 191).
//! Ops call the real library types directly; stateless per call
//! (queue/cache are constructed from the input batch, drained, and
//! reported — no host state, no mint/secret surface).
use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
use organelle_manifest::{
    Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
    MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
};
use serde_json::{json, Value};
use std::sync::Arc;

use crate::clock::HlcTimestamp;
use crate::evidence::MediaKind;
use crate::hash::ContentDigest;
use crate::lifecycle::{LifecycleEvent, LifecycleState};
use crate::policy::{ChattinessDial, MultiplexFrame, ReadyQueue};
use crate::working_set::{HydrationSignals, WorkingSetCache};

fn err(m: impl Into<String>) -> OrganelleError {
    OrganelleError::new("rejected", m)
}
fn de<T: serde::de::DeserializeOwned>(v: &Value, k: &str) -> Result<T, OrganelleError> {
    serde_json::from_value(
        v.get(k)
            .cloned()
            .ok_or_else(|| err(format!("{k} required")))?,
    )
    .map_err(|e| err(format!("{k}: {e}")))
}

pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        // Row 170: bounded ReadyQueue push/evict + dial drain.
        "ready_queue" => {
            let max_items = input["max_items"].as_u64().unwrap_or(16).clamp(1, 1024) as usize;
            let frames: Vec<MultiplexFrame> = de(input, "frames")?;
            if frames.len() > 1024 {
                return Err(err("frames capped at 1024"));
            }
            let dial: ChattinessDial = match input.get("dial") {
                Some(d) => {
                    serde_json::from_value(d.clone()).map_err(|e| err(format!("dial: {e}")))?
                }
                None => ChattinessDial::Focused,
            };
            let mut q = ReadyQueue::new(max_items);
            let mut accepted = 0usize;
            for f in frames {
                if q.push(f) {
                    accepted += 1;
                }
            }
            let dropped = q.dropped_count();
            let drained = q.drain_allowed(dial);
            Ok(json!({
                "accepted": accepted, "dropped": dropped,
                "drained": serde_json::to_value(&drained).map_err(|e| err(e.to_string()))?,
                "remaining": q.len(),
            }))
        }
        // Row 191: HLC tick/observe (caller supplies wall time; no clock read).
        "hlc" => {
            let prev: HlcTimestamp = de(input, "prev")?;
            let now = input["now_wall_ms"]
                .as_u64()
                .ok_or_else(|| err("now_wall_ms required"))?;
            let out = match input.get("remote") {
                Some(r) => {
                    let remote: HlcTimestamp = serde_json::from_value(r.clone())
                        .map_err(|e| err(format!("remote: {e}")))?;
                    HlcTimestamp::observe(prev, remote, now)
                }
                None => HlcTimestamp::tick(prev, now),
            };
            Ok(serde_json::to_value(out).map_err(|e| err(e.to_string()))?)
        }
        // Row 191: lifecycle bookkeeping transition (cannot mint Done).
        "lifecycle" => {
            let state: LifecycleState = de(input, "state")?;
            let event: LifecycleEvent = de(input, "event")?;
            let next = state.transition(event).map_err(|e| err(e.to_string()))?;
            Ok(json!({
                "state": serde_json::to_value(&next).map_err(|e| err(e.to_string()))?,
                "is_terminal": next.is_terminal(),
                "is_verified_done": next.is_verified_done(),
                "is_accounted_for": next.is_accounted_for(),
            }))
        }
        // Row 191: content digest (plain or domain-separated).
        "digest" => {
            let text = input["text"].as_str().ok_or_else(|| err("text required"))?;
            if text.len() > 1_048_576 {
                return Err(err("text capped at 1MiB"));
            }
            let d = match input["domain"].as_str() {
                Some(dom) => ContentDigest::hash_domain(dom.as_bytes(), text.as_bytes()),
                None => ContentDigest::hash_bytes(text.as_bytes()),
            };
            Ok(json!({"digest_hex": d.to_hex()}))
        }
        // Row 191: canonical bytes of a JSON value + its digest.
        "canon" => {
            let v = input.get("value").ok_or_else(|| err("value required"))?;
            let bytes = crate::canon::to_canonical_bytes(v).map_err(|e| err(e.to_string()))?;
            Ok(json!({
                "canonical": String::from_utf8_lossy(&bytes),
                "byte_len": bytes.len(),
                "digest_hex": ContentDigest::hash_bytes(&bytes).to_hex(),
            }))
        }
        // Row 191: evidence media-kind sniff over caller-supplied text.
        "evidence_sniff" => {
            let text = input["text"].as_str().ok_or_else(|| err("text required"))?;
            let kind = MediaKind::sniff(text.as_bytes(), input["mime_hint"].as_str());
            Ok(json!({
                "kind": serde_json::to_value(kind).map_err(|e| err(e.to_string()))?,
                "ack_label": kind.ack_label(),
            }))
        }
        // Row 191: byte-bounded working-set hydrate/evict batch.
        "working_set" => {
            let max_bytes = input["max_bytes"]
                .as_u64()
                .unwrap_or(4096)
                .clamp(1, 1_048_576) as usize;
            let entries = input["entries"]
                .as_array()
                .ok_or_else(|| err("entries required"))?;
            if entries.len() > 256 {
                return Err(err("entries capped at 256"));
            }
            let mut cache = WorkingSetCache::new(max_bytes);
            let mut hydrated = 0usize;
            for e in entries {
                let text = e["text"]
                    .as_str()
                    .ok_or_else(|| err("entry.text required"))?;
                let signals: HydrationSignals = serde_json::from_value(
                    e.get("signals").cloned().unwrap_or_else(|| {
                        json!({"semantic_relevance":0.0,"recency":0.0,"deadline_urgency":0.0,"active_matter_match":0.0})
                    }),
                )
                .map_err(|x| err(format!("signals: {x}")))?;
                let digest = ContentDigest::hash_bytes(text.as_bytes());
                if cache.hydrate(
                    digest,
                    e["matter_id"].as_str().map(str::to_string),
                    signals,
                    text.as_bytes().to_vec(),
                ) {
                    hydrated += 1;
                }
            }
            let inventory: Vec<Value> = cache
                .inventory()
                .into_iter()
                .map(|(d, m, score, len)| json!({"digest_hex": d.to_hex(), "matter_id": m, "score": score, "byte_len": len}))
                .collect();
            Ok(
                json!({"hydrated": hydrated, "used_bytes": cache.used_bytes(), "inventory": inventory}),
            )
        }
        _ => Err(OrganelleError::not_found(format!("unknown op {op}"))),
    }
}

fn contract(op: &str, description: &str) -> Contract {
    Contract {
        op: op.to_string(),
        description: description.to_string(),
        input_schema: json!({"type": "object"}),
        mutation_class: Some(MutationClass::ReadOnly),
        required_capability: None,
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "luci2ota-core".to_string(),
        codon: "l1".to_string(),
        version: "0.1.0".to_string(),
        description: "luci2ota core primitives: ready queue, HLC, lifecycle, digest, canon, evidence sniff, working set (registry rows 170/191)".to_string(),
        contracts: vec![
            contract("ready_queue", "bounded ReadyQueue push/evict + chattiness-dial drain over a frame batch"),
            contract("hlc", "hybrid logical clock tick/observe with caller-supplied wall time"),
            contract("lifecycle", "evidence lifecycle bookkeeping transition (cannot mint Done)"),
            contract("digest", "content digest of text, optionally domain-separated"),
            contract("canon", "canonical bytes + digest of a JSON value"),
            contract("evidence_sniff", "media-kind sniff + ack label for intake text"),
            contract("working_set", "byte-bounded working-set hydrate/evict batch with inventory"),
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
    fn ops_roundtrip_and_fail_closed() {
        let q = handle_op("ready_queue", &json!({"max_items": 1, "dial": "mute", "frames": [
            {"outbound_id": null, "hlc": {"wall_ms": 1, "logical": 0}, "source": "deterministic_db",
             "priority": "low", "derived_from": [], "structured": {}, "text": "lo"},
            {"outbound_id": null, "hlc": {"wall_ms": 2, "logical": 0}, "source": "deterministic_db",
             "priority": "critical", "derived_from": [], "structured": {}, "text": "hi"}
        ]})).unwrap();
        assert_eq!(q["drained"][0]["text"], "hi");
        assert_eq!(q["dropped"], 1);
        let h = handle_op(
            "hlc",
            &json!({"prev": {"wall_ms": 5, "logical": 2}, "now_wall_ms": 5}),
        )
        .unwrap();
        assert_eq!(h["logical"], 3);
        let l = handle_op(
            "lifecycle",
            &json!({"state": {"state": "unassigned"},
            "event": {"event": "assign_workflow", "workflow_id": "w1", "execution_id": "e1"}}),
        )
        .unwrap();
        assert_eq!(l["state"]["state"], "in_flight");
        assert_eq!(l["is_verified_done"], false);
        assert!(handle_op("digest", &json!({})).is_err());
        assert!(handle_op("nope", &json!({})).is_err());
    }
}
