//! `wf` workflow organelle (Q4): the host-membrane fold-in of the
//! retired `organelle-mcp` island. That bin served two hardcoded
//! tools (`evaluate_preset`, `preset_list`) over its own stdio
//! JSON-RPC with no grants and no receipts, calling
//! workflow-organelle directly. The same two operations now live
//! behind the host: grant-verified, capability-scoped, receipted,
//! on every transport. `promote_unverified` is deliberately NOT an
//! op — unknown-op denial preserves the island's forbidden verdict
//! (UNKNOWN never promoted) by absence.

use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
use organelle_manifest::{
    Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
    MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
};
use serde_json::Value;
use std::sync::Arc;
use workflow_organelle::{evaluate_preset, preset_by_id, DebtLedger, RunMetrics, Verdict};

fn manifest() -> OrganelleManifest {
    let metric = serde_json::json!({"type": "integer", "minimum": 0});
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "workflow".to_string(),
        codon: "wf".to_string(),
        version: "1.0.0".to_string(),
        description: "workflow dial presets: deterministic evaluate_preset judge + preset_list \
             (folded in from the retired organelle-mcp island, Q4)"
            .to_string(),
        contracts: vec![
            Contract {
                op: "evaluate_preset".to_string(),
                description:
                    "evaluate a DialPresetV1 against run metrics; deterministic judge only, \
                     all metrics required (missing never defaults to 0)"
                        .to_string(),
                input_schema: serde_json::json!({
                    "type": "object",
                    "properties": {
                        "preset_id": {"type": "string"},
                        "depth_used": metric, "calls_used": metric,
                        "wall_ms": metric, "tokens_used": metric,
                        "test_receipts": metric, "ratchet_cases": metric,
                        "unknowns": metric, "unverified_backends": metric,
                        "distilled": metric, "total_items": metric,
                    },
                    "required": ["preset_id", "depth_used", "calls_used", "wall_ms",
                                 "tokens_used", "test_receipts", "ratchet_cases",
                                 "unknowns", "unverified_backends", "distilled",
                                 "total_items"],
                }),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "preset_list".to_string(),
                description: "list DialPresetV1 preset ids".to_string(),
                input_schema: serde_json::json!({"type": "object"}),
                mutation_class: None,
                required_capability: None,
            },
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

pub struct WorkflowOrganelle {
    manifest: OrganelleManifest,
}

pub fn organelle() -> Arc<dyn Organelle> {
    Arc::new(WorkflowOrganelle {
        manifest: manifest(),
    })
}

fn metric(input: &Value, key: &str) -> Result<u64, OrganelleError> {
    input
        .get(key)
        .and_then(|v| v.as_u64())
        .ok_or_else(|| OrganelleError::failed(format!("missing/invalid metric {key}")))
}

fn metric_u32(input: &Value, key: &str) -> Result<u32, OrganelleError> {
    let v = metric(input, key)?;
    u32::try_from(v).map_err(|_| OrganelleError::failed(format!("metric {key} exceeds u32 range")))
}

impl Organelle for WorkflowOrganelle {
    fn manifest(&self) -> OrganelleManifest {
        self.manifest.clone()
    }

    fn handle(
        &self,
        _ctx: &CallContext,
        _host: &dyn HostRef,
        op: &str,
        input: Value,
    ) -> Result<Value, OrganelleError> {
        match op {
            "preset_list" => Ok(serde_json::json!({
                "presets": workflow_organelle::PRESETS_V1.iter().map(|p| p.id).collect::<Vec<_>>(),
            })),
            "evaluate_preset" => {
                let pid = input
                    .get("preset_id")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| OrganelleError::failed("missing preset_id".to_string()))?;
                let preset = preset_by_id(pid)
                    .map_err(|_| OrganelleError::failed(format!("unknown preset_id {pid}")))?;
                // Missing/invalid metrics must not default to 0
                // (0 unknowns/calls laundered into PASS) — same
                // strictness the island enforced, now also in-schema.
                let m = RunMetrics {
                    depth_used: metric_u32(&input, "depth_used")?,
                    calls_used: metric(&input, "calls_used")?,
                    wall_ms: metric(&input, "wall_ms")?,
                    tokens_used: metric(&input, "tokens_used")?,
                    test_receipts: metric_u32(&input, "test_receipts")?,
                    ratchet_cases: metric_u32(&input, "ratchet_cases")?,
                    debt: DebtLedger {
                        unknowns: metric(&input, "unknowns")?,
                        unverified_backends: metric(&input, "unverified_backends")?,
                        ..Default::default()
                    },
                    distilled: metric(&input, "distilled")?,
                    total_items: metric(&input, "total_items")?,
                };
                let ev = evaluate_preset(preset, &m);
                let verdict = match ev.verdict {
                    Verdict::Pass => "PASS",
                    Verdict::Fail => "FAIL",
                    Verdict::Quarantined => "QUARANTINED",
                };
                Ok(serde_json::json!({
                    "verdict": verdict,
                    "preset_id": pid,
                    "reasons": ev.reasons,
                    "schema_identity": receipt_choke_hex(&ev.schema_identity),
                }))
            }
            // promote_unverified lands here: forbidden by absence.
            _ => Err(OrganelleError::not_found(format!("unknown op {op}"))),
        }
    }
}

fn receipt_choke_hex(bytes: &[u8; 32]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use organelle_host::Host;

    fn host() -> Arc<Host> {
        let h = Host::new();
        h.register(organelle()).unwrap();
        h
    }

    #[test]
    fn manifest_validates() {
        let m = serde_json::to_value(manifest()).unwrap();
        assert!(organelle_manifest::validate_manifest_json(&m).is_ok());
    }

    #[test]
    fn evaluate_preset_and_list_through_host_with_receipts() {
        let h = host();
        let ctx = CallContext::new("wf-test", vec![]);
        let list = h
            .call(&ctx, "wf", "preset_list", serde_json::json!({}))
            .unwrap();
        assert_eq!(list.output["presets"].as_array().unwrap().len(), 12);
        let mut metrics = serde_json::json!({
            "preset_id": "forge", "depth_used": 3, "calls_used": 50,
            "wall_ms": 1000, "tokens_used": 1000, "test_receipts": 1,
            "ratchet_cases": 1, "unknowns": 0, "unverified_backends": 0,
            "distilled": 50, "total_items": 100,
        });
        for (distilled, expected) in [(50, "PASS"), (10, "PASS"), (9, "FAIL")] {
            metrics["distilled"] = distilled.into();
            let ev = h
                .call(&ctx, "wf", "evaluate_preset", metrics.clone())
                .unwrap();
            assert_eq!(ev.output["verdict"], expected);
            assert_eq!(ev.output["schema_identity"].as_str().unwrap().len(), 64);
            assert!(!ev.receipt_id.is_empty());
            let receipt = h.receipt_by_id(&ev.receipt_id).unwrap();
            assert_eq!(receipt.codon, "wf");
            assert_eq!(receipt.op, "evaluate_preset");
            assert_eq!(
                receipt.input_hash,
                organelle_manifest::hash_value_checked(&metrics).unwrap()
            );
            assert_eq!(
                receipt.output_hash,
                organelle_manifest::hash_value_checked(&ev.output).unwrap()
            );
        }
        metrics.as_object_mut().unwrap().remove("unknowns");
        assert!(h.call(&ctx, "wf", "evaluate_preset", metrics).is_err());
        // Missing metric: rejected, never defaulted to 0.
        assert!(h
            .call(
                &ctx,
                "wf",
                "evaluate_preset",
                serde_json::json!({"preset_id": "forge"}),
            )
            .is_err());
        // promote_unverified: not an op.
        assert!(h
            .call(&ctx, "wf", "promote_unverified", serde_json::json!({}))
            .is_err());
    }
}
