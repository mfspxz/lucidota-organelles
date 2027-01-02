//! Membrane adapter (codon `l2`) over the vendored luci2ota-layer2
//! library: workflow v2 typed-port validation (row 171), workflow v1
//! validation + v1->v2 conversion (row 172), ontology compilation
//! GO-50/D-25/C-25 (row 173), provenance graph (row 174). Ops call
//! the real library types directly; stateless per call.
use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
use organelle_manifest::{
    Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
    MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
};
use serde_json::{json, Value};
use std::sync::Arc;

use crate::graph::{KnowledgeEdge, KnowledgeNode, ProvenanceGraph};
use crate::ontology::{CompiledOntology, OntologyPreset};
use crate::workflow::WorkflowSpec;
use crate::workflow2::WorkflowSpecV2;

fn err(m: impl Into<String>) -> OrganelleError {
    OrganelleError::new("rejected", m)
}
/// Wave125: extended invisible/bidi set masked; truncation marked.
fn bounded(s: &str) -> String {
    let mut out: String = s
        .chars()
        .take(64)
        .map(|c| {
            if c.is_control() || matches!(c, '\u{ad}' | '\u{034f}' | '\u{061c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}' | '\u{180e}'
                    | '\u{200b}'..='\u{200f}' | '\u{2028}' | '\u{2029}' | '\u{202a}'..='\u{202e}'
                    | '\u{2060}'..='\u{206f}' | '\u{2800}' | '\u{3164}'
                    | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}'
                    | '\u{e0001}' | '\u{e0020}'..='\u{e007f}' | '\u{e0100}'..='\u{e01ef}') {
                '?'
            } else {
                c
            }
        })
        .collect();
    if s.chars().nth(64).is_some() {
        out.push('\u{2026}');
    }
    out
}
/// wave86: unknown top-level fields were silently ignored on every op;
/// total input size was unbudgeted and cloned whole before any cap.
fn shape(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}
fn check_input(input: &Value, allowed: &[&str]) -> Result<(), OrganelleError> {
    let obj = input
        .as_object()
        .ok_or_else(|| err(format!("input must be an object, got {}", shape(input))))?;
    for (k, v) in obj {
        if !allowed.contains(&k.as_str()) {
            return Err(err(format!(
                "unknown field {} (value: {})",
                bounded(k),
                shape(v)
            )));
        }
    }
    fn size(v: &Value, budget: &mut usize, depth: usize) -> bool {
        if depth > 128 {
            return false;
        }
        let cost = match v {
            Value::Null | Value::Bool(_) | Value::Number(_) => 8,
            Value::String(s) => s.len() + 2,
            Value::Array(a) => {
                for x in a {
                    if !size(x, budget, depth + 1) {
                        return false;
                    }
                }
                2
            }
            Value::Object(o) => {
                for (k, x) in o {
                    *budget = budget.saturating_sub(k.len() + 3);
                    if *budget == 0 || !size(x, budget, depth + 1) {
                        return false;
                    }
                }
                2
            }
        };
        *budget = budget.saturating_sub(cost);
        *budget > 0
    }
    let mut budget = 4 * 1024 * 1024usize;
    if !size(input, &mut budget, 0) {
        return Err(err("input total size capped at 4MiB / depth 128"));
    }
    Ok(())
}
/// Count nodes including loop bodies, early-exit past the cap (wave86:
/// only top-level nodes counted toward 1024).
fn count_nodes(nodes: &[crate::workflow2::Node], budget: &mut usize) -> bool {
    for n in nodes {
        if *budget == 0 {
            return false;
        }
        *budget -= 1;
        if let Some(l) = &n.loop_spec {
            if !count_nodes(&l.body, budget) {
                return false;
            }
        }
    }
    true
}
fn de<T: serde::de::DeserializeOwned>(v: &Value, k: &str) -> Result<T, OrganelleError> {
    // Wave160: missing/null/mistyped named distinctly.
    let raw = match v.get(k) {
        None => return Err(err(format!("{k} missing (required)"))),
        Some(Value::Null) => return Err(err(format!("{k} must not be null"))),
        Some(x) => x.clone(),
    };
    let raw_shape = shape(&raw);
    serde_json::from_value(raw)
        .map_err(|e| err(format!("{k} ({raw_shape}): {}", bounded(&e.to_string()))))
}
fn preset(input: &Value) -> Result<OntologyPreset, OrganelleError> {
    match input.get("preset") {
        Some(Value::Null) => Err(err("preset must not be null")),
        Some(p) => serde_json::from_value(p.clone()).map_err(|e| {
            err(format!(
                "preset ({}): {}",
                shape(p),
                bounded(&e.to_string())
            ))
        }),
        None => Ok(OntologyPreset::Basic10),
    }
}

pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        // Row 171: v2 typed-port graph validation (doctrine cap).
        "workflow2_validate" => {
            check_input(input, &["spec"])?;
            let spec: WorkflowSpecV2 = de(input, "spec")?;
            let mut node_budget = 1024usize;
            if !count_nodes(&spec.nodes, &mut node_budget) {
                return Err(err("spec nodes (incl. loop bodies) capped at 1024"));
            }
            let record = spec.validate().map_err(|e| err(e.to_string()))?;
            Ok(serde_json::to_value(record).map_err(|e| err(e.to_string()))?)
        }
        // Row 172: v1 validation record under doctrine-default policy.
        "workflow1_validate" => {
            check_input(input, &["spec"])?;
            let spec: WorkflowSpec = de(input, "spec")?;
            if spec.steps.len() > 1024 {
                return Err(err("spec steps capped at 1024"));
            }
            let record = spec.validate_record().map_err(|e| err(e.to_string()))?;
            Ok(serde_json::to_value(record).map_err(|e| err(e.to_string()))?)
        }
        // Row 172: v1 (+x-louisiana extension) -> v2 conversion.
        "workflow_convert" => {
            check_input(input, &["spec", "proposal_token_budget"])?;
            let spec = match input.get("spec") {
                None => return Err(err("spec missing (required)")),
                Some(Value::Null) => return Err(err("spec must not be null")),
                Some(v) => v,
            };
            // Wave125: schema integer admits integral floats (5000.0).
            let budget = match input.get("proposal_token_budget") {
                None => 0,
                Some(Value::Null) => return Err(err("proposal_token_budget must not be null")),
                Some(v) => v
                    .as_u64()
                    .or_else(|| {
                        v.as_f64()
                            .filter(|f| {
                                f.is_finite()
                                    && f.fract() == 0.0
                                    && *f >= 0.0
                                    && *f <= 1_000_000_000.0
                            })
                            .map(|f| f as u64)
                    })
                    .filter(|n| *n <= 1_000_000_000)
                    .ok_or_else(|| {
                        err(format!(
                            "proposal_token_budget must be an integer 0..=1000000000, got {}",
                            shape(v)
                        ))
                    })?,
            };
            let (v2, report) =
                crate::convert::convert_v1(spec, budget).map_err(|e| err(e.to_string()))?;
            Ok(json!({
                "spec_v2": serde_json::to_value(&v2).map_err(|e| err(e.to_string()))?,
                "report": {
                    "inserted_verdict_nodes": report.inserted_verdict_nodes,
                    "unconverted_gates": report.unconverted_gates,
                    "nominal_schemas": report.nominal_schemas,
                    "terminal_outputs": report.terminal_outputs,
                },
                "projected_v1_steps": crate::convert::project_v1_steps(&v2),
            }))
        }
        // Row 173: ontology compile + exact membership checks.
        "ontology_compile" => {
            check_input(input, &["preset", "check_terms"])?;
            let compiled =
                CompiledOntology::compile(&preset(input)?).map_err(|e| err(e.to_string()))?;
            // Non-string check_terms were silently dropped and >256
            // silently truncated (wave32).
            let checks: Vec<Value> = match input.get("check_terms") {
                None => Vec::new(),
                Some(Value::Null) => return Err(err("check_terms must not be null")),
                Some(v) => {
                    let a = v.as_array().ok_or_else(|| {
                        err(format!("check_terms must be an array, got {}", shape(v)))
                    })?;
                    if a.len() > 256 {
                        return Err(err("check_terms capped at 256"));
                    }
                    let mut seen: Vec<&str> = Vec::new();
                    a.iter()
                        .map(|t| {
                            // Wave160: invisible/duplicate terms refused
                            // rather than echoed whole / answered twice.
                            let t = t.as_str().ok_or_else(|| {
                                err(format!(
                                    "check_terms entries must be strings, got {}",
                                    shape(t)
                                ))
                            })?;
                            if t.chars().count() > 256
                                || t.chars().any(|c| {
                                    c.is_control()
                                        || matches!(c, '\u{ad}' | '\u{034f}' | '\u{061c}'
                                            | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}'
                                            | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{2028}'
                                            | '\u{2029}' | '\u{202a}'..='\u{202e}'
                                            | '\u{2060}'..='\u{206f}' | '\u{2800}' | '\u{3164}'
                                            | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}'
                                            | '\u{e0001}' | '\u{e0020}'..='\u{e007f}'
                                            | '\u{e0100}'..='\u{e01ef}')
                                })
                            {
                                return Err(err(
                                    "check_terms must be strings of <=256 chars, no invisible/control",
                                ));
                            }
                            if seen.contains(&t) {
                                return Err(err("check_terms entries must be unique"));
                            }
                            seen.push(t);
                            Ok(json!({"term": t, "member": compiled.contains_exact(t)}))
                        })
                        .collect::<Result<_, _>>()?
                }
            };
            Ok(json!({
                "label": compiled.label,
                "public_warning": compiled.public_warning,
                "total_terms": compiled.total_terms(),
                "global_terms": compiled.global_terms,
                "d25_terms": compiled.d25_terms,
                "c25_terms": compiled.c25_terms,
                "checks": checks,
            }))
        }
        // Row 174: provenance graph build + contradiction scan.
        "provenance_graph" => {
            check_input(input, &["preset", "nodes", "edges"])?;
            let ontology =
                CompiledOntology::compile(&preset(input)?).map_err(|e| err(e.to_string()))?;
            let nodes: Vec<KnowledgeNode> = de(input, "nodes")?;
            let edges: Vec<KnowledgeEdge> = match input.get("edges") {
                Some(_) => de(input, "edges")?,
                None => vec![],
            };
            if nodes.len() > 1024 || edges.len() > 4096 {
                return Err(err("nodes capped at 1024, edges at 4096"));
            }
            let mut graph = ProvenanceGraph::new();
            for n in nodes {
                graph
                    .insert_node(&ontology, n)
                    .map_err(|e| err(e.to_string()))?;
            }
            for e in edges {
                graph.insert_edge(e).map_err(|e| err(e.to_string()))?;
            }
            let contradictions: Vec<Value> = graph
                .find_contradictions()
                .into_iter()
                .map(|(a, b)| json!({"from": a.id, "to": b.id}))
                .collect();
            Ok(json!({
                "node_count": graph.node_count(),
                "edge_count": graph.edge_count(),
                "contradictions": contradictions,
            }))
        }
        _ => Err(OrganelleError::not_found(format!(
            "unknown op {}",
            bounded(op)
        ))),
    }
}

fn contract(op: &str, description: &str, input_schema: Value) -> Contract {
    Contract {
        op: op.to_string(),
        description: format!("{description}; strict invisible/missing-null-mistyped handling"),
        input_schema,
        mutation_class: Some(MutationClass::ReadOnly),
        required_capability: None,
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "luci2ota-layer2".to_string(),
        codon: "l2".to_string(),
        version: "0.1.0".to_string(),
        description: "luci2ota layer2: workflow v1/v2 validation + conversion, ontology compile, provenance graph (registry rows 171-174)".to_string(),
        contracts: vec![
            contract("workflow2_validate", "validate a v2 typed-port workflow spec, return validation record",
                json!({"type":"object","additionalProperties":false,"required":["spec"],"properties":{"spec":{"type":"object"}}})),
            contract("workflow1_validate", "validate a v1 workflow spec under doctrine-default 95/5 policy",
                json!({"type":"object","additionalProperties":false,"required":["spec"],"properties":{"spec":{"type":"object"}}})),
            contract("workflow_convert", "convert v1 spec + x-louisiana extension to v2 with report",
                json!({"type":"object","additionalProperties":false,"required":["spec"],"properties":{"spec":{"type":"object"},"proposal_token_budget":{"type":"integer","minimum":0}}})),
            contract("ontology_compile", "compile ontology preset (basic10/go50+d25+c25/custom) + exact term checks",
                json!({"type":"object","additionalProperties":false,"required":[],"properties":{"preset":{"type":"object"},"check_terms":{"type":"array","maxItems":256,"items":{"type":"string","maxLength":256}}}})),
            contract("provenance_graph", "build provenance graph from nodes/edges, scan contradictions",
                json!({"type":"object","additionalProperties":false,"required":["nodes"],"properties":{"preset":{"type":"object"},"nodes":{"type":"array","maxItems":1024,"items":{"type":"object"}},"edges":{"type":"array","maxItems":4096,"items":{"type":"object"}}}})),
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
        let o = handle_op(
            "ontology_compile",
            &json!({"check_terms": ["CLAIM", "claim"]}),
        )
        .unwrap();
        assert_eq!(o["total_terms"], 10);
        assert_eq!(o["checks"][0]["member"], true);
        assert_eq!(o["checks"][1]["member"], false);
        let w = handle_op(
            "workflow1_validate",
            &json!({"spec": {"id": "w1", "steps": [
            {"id": "s1", "kind": "deterministic_op", "description": "d"}]}}),
        )
        .unwrap();
        assert_eq!(w["workflow_id"], "w1");
        let g = handle_op(
            "provenance_graph",
            &json!({"nodes": [
            {"id": "a", "ontology_term": "CLAIM", "label": "A", "verdict": "proven",
             "evidence_ids": [{"device_id": "vm", "local_seq": 1}]},
            {"id": "b", "ontology_term": "CLAIM", "label": "B", "verdict": "disproven",
             "evidence_ids": [{"device_id": "vm", "local_seq": 2}]}
        ], "edges": [{"from": "a", "to": "b", "kind": "contradicts",
                      "evidence_ids": [{"device_id": "vm", "local_seq": 3}]}]}),
        )
        .unwrap();
        assert_eq!(g["contradictions"][0]["from"], "a");
        // Ungrounded node fails closed.
        assert!(handle_op(
            "provenance_graph",
            &json!({"nodes": [
            {"id": "x", "ontology_term": "CLAIM", "label": "X", "verdict": "unknown",
             "evidence_ids": []}]})
        )
        .is_err());
        assert!(handle_op("nope", &json!({})).is_err());
    }
}
