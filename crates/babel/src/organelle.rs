//! Membrane adapter (codon `bb`) over vendored babel (registry row
//! 184): metamorphic representation check over the built-in fixture
//! graphs/subjects/transforms, batch gate verdict, and the independent
//! cycle oracle vs DFS subject agreement. Stateless per call; the CLI
//! batch runner (manifest/receipts/fixtures file state) is deliberately
//! NOT exposed.
use crate::{
    checker, graph,
    rng::{derive_seed, Rng},
    runner, subjects, transforms,
};
use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
use organelle_manifest::{
    Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
    MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
};
use serde_json::{json, Value};
use std::sync::Arc;

fn err(m: impl Into<String>) -> OrganelleError {
    OrganelleError::new("rejected", m)
}
fn is_invisible_format(c: char) -> bool {
    // Wave160: full extended set masked in echoes.
    matches!(c, '\u{00ad}' | '\u{034f}' | '\u{061c}' | '\u{115f}' | '\u{1160}'
        | '\u{17b4}' | '\u{17b5}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
        | '\u{2028}' | '\u{2029}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}'
        | '\u{2800}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}'
        | '\u{e0001}' | '\u{e0020}'..='\u{e007f}' | '\u{e0100}'..='\u{e01ef}')
}
fn bounded(s: &str) -> String {
    let mut out: String = s
        .chars()
        .take(64)
        .map(|c| {
            if c.is_control() || is_invisible_format(c) {
                '?'
            } else {
                c
            }
        })
        .collect();
    if s.chars().count() > 64 {
        out.push('\u{2026}');
    }
    out
}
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
fn check_fields(input: &Value, allowed: &[&str], what: &str) -> Result<(), OrganelleError> {
    let obj = input.as_object().ok_or_else(|| {
        err(format!(
            "{what} input must be an object, got {}",
            shape(input)
        ))
    })?;
    for (k, v) in obj {
        if !allowed.contains(&k.as_str()) {
            return Err(err(format!(
                "unknown field {:?} in {what} input (value: {})",
                bounded(k),
                shape(v)
            )));
        }
    }
    Ok(())
}
fn str_in(input: &Value, key: &str) -> Result<String, OrganelleError> {
    match input.get(key) {
        None => Err(err(format!("{key} missing (required)"))),
        Some(Value::Null) => Err(err(format!("{key} must not be null"))),
        Some(v) => v
            .as_str()
            .map(|s| s.to_string())
            .ok_or_else(|| err(format!("{key} must be a string, got {}", shape(v)))),
    }
}
fn u64_in(input: &Value, key: &str) -> Result<Option<u64>, OrganelleError> {
    match input.get(key) {
        None => Ok(None),
        Some(Value::Null) => Err(err(format!("{key} must not be null"))),
        Some(v) => v
            .as_u64()
            .or_else(|| {
                v.as_f64()
                    .filter(|f| {
                        f.is_finite() && f.fract() == 0.0 && *f >= 0.0 && *f <= u64::MAX as f64
                    })
                    .map(|f| f as u64)
            })
            .map(Some)
            .ok_or_else(|| err(format!("{key} must be an integer >=0, got {}", shape(v)))),
    }
}

fn check_op(input: &Value) -> Result<Value, OrganelleError> {
    check_fields(input, &["graph", "subject", "transform", "seed"], "check")?;
    let graph_name = str_in(input, "graph")?;
    let subject_name = str_in(input, "subject")?;
    let transform_name = str_in(input, "transform")?;
    // Wave160: mistyped seed refused, never silently 1.
    let seed = u64_in(input, "seed")?.unwrap_or(1);
    let g = graph::builder(&graph_name).ok_or_else(|| {
        err(format!(
            "unknown graph {}; known: {:?}",
            bounded(&graph_name),
            graph::GRAPH_NAMES
        ))
    })?;
    let all = subjects::all_subjects();
    let subj = all
        .iter()
        .find(|s| s.name() == subject_name)
        .ok_or_else(|| err(format!("unknown subject {}", bounded(&subject_name))))?;
    let tdef = transforms::transform_by_name(&transform_name)
        .ok_or_else(|| err(format!("unknown transform {}", bounded(&transform_name))))?;
    let base = subj.conclude(&g);
    let base_full = subj.full_ranks(&g);
    let mut rng = Rng::new(derive_seed(&graph_name, &transform_name, seed));
    let outcome = (tdef.apply)(&g, &mut rng);
    let mutated = subj.conclude(&outcome.graph);
    let mutated_full = subj.full_ranks(&outcome.graph);
    let result = checker::check(
        tdef.class,
        &g,
        &base,
        base_full.as_deref(),
        &outcome,
        &mutated,
        mutated_full.as_deref(),
    );
    Ok(
        json!({"graph": graph_name, "graph_hash": g.hash(), "subject": subject_name,
        "transform": transform_name, "class": tdef.class.as_str(), "seed": seed,
        "verdict": result.verdict.as_str(), "residual": result.residual,
        "drift": result.drift, "detail": result.detail,
        "base_conclusion": base.canonical()}),
    )
}

pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "check" => check_op(input),
        "gate_verdict" => {
            check_fields(
                input,
                &[
                    "total_tests",
                    "gate_missing",
                    "gate_fails",
                    "total_vacuous",
                    "total_fails",
                ],
                "gate_verdict",
            )?;
            let total = match u64_in(input, "total_tests")? {
                None => return Err(err("total_tests missing (required)")),
                Some(n) => n,
            };
            // Wave160: mistyped gate fields refused, never defaulted
            // to a PASS-shaped empty/zero.
            let missing: Vec<String> = match input.get("gate_missing") {
                None => Vec::new(),
                Some(Value::Null) => return Err(err("gate_missing must not be null")),
                Some(v) => {
                    let a = v.as_array().ok_or_else(|| {
                        err(format!("gate_missing must be an array, got {}", shape(v)))
                    })?;
                    if a.len() > 1024 {
                        return Err(err("gate_missing capped at 1024"));
                    }
                    let mut out: Vec<String> = Vec::new();
                    for x in a {
                        let s = x.as_str().ok_or_else(|| {
                            err(format!(
                                "gate_missing entries must be strings, got {}",
                                shape(x)
                            ))
                        })?;
                        if out.iter().any(|y| y == s) {
                            return Err(err("gate_missing entries must be unique"));
                        }
                        out.push(s.to_string());
                    }
                    out
                }
            };
            let missing_refs: Vec<&str> = missing.iter().map(|s| s.as_str()).collect();
            let fails = u64_in(input, "gate_fails")?.unwrap_or(0);
            let vacuous = u64_in(input, "total_vacuous")?.unwrap_or(0);
            let total_fails = u64_in(input, "total_fails")?.unwrap_or(fails);
            if fails > total || vacuous > total || total_fails > total {
                return Err(err("gate counts must not exceed total_tests"));
            }
            Ok(
                json!({"verdict": runner::gate_verdict(total, &missing_refs, fails, vacuous),
                "exit_code": runner::batch_exit_code(total, missing.len(), total_fails, vacuous),
                "gate_transforms": runner::GATE_TRANSFORMS}),
            )
        }
        "oracle_cycle" => {
            check_fields(input, &["n", "arcs"], "oracle_cycle")?;
            // Wave160: no `as u32` truncation of n/endpoints.
            let n64 = match u64_in(input, "n")? {
                None => return Err(err("n missing (required)")),
                Some(n) => n,
            };
            if n64 > 4096 {
                return Err(err("n capped at 4096"));
            }
            let n = n64 as u32;
            let raw = match input.get("arcs") {
                None => return Err(err("arcs missing (required)")),
                Some(Value::Null) => return Err(err("arcs must not be null")),
                Some(v) => v
                    .as_array()
                    .ok_or_else(|| err(format!("arcs must be an array, got {}", shape(v))))?,
            };
            if raw.len() > 65536 {
                return Err(err("arcs capped at 65536"));
            }
            let mut arcs: Vec<(u32, u32)> = Vec::new();
            for a in raw {
                let pair = a.as_array().ok_or_else(|| {
                    err(format!(
                        "arcs entries must be [u, v] arrays, got {}",
                        shape(a)
                    ))
                })?;
                if pair.len() != 2 {
                    return Err(err("arcs entries must have exactly 2 endpoints"));
                }
                let endpoint = |v: &Value| -> Result<u32, OrganelleError> {
                    let x = v
                        .as_u64()
                        .or_else(|| {
                            v.as_f64()
                                .filter(|f| f.is_finite() && f.fract() == 0.0 && *f >= 0.0)
                                .map(|f| f as u64)
                        })
                        .ok_or_else(|| {
                            err(format!(
                                "arc endpoint must be an integer >=0, got {}",
                                shape(v)
                            ))
                        })?;
                    if x >= n64 {
                        return Err(err("arc endpoint out of range"));
                    }
                    Ok(x as u32)
                };
                arcs.push((endpoint(&pair[0])?, endpoint(&pair[1])?));
            }
            let oracle = checker::oracle_has_cycle(&arcs, n);
            let dfs = subjects::has_cycle_dfs(&arcs, n);
            Ok(
                json!({"n": n, "arcs": arcs.len(), "oracle_has_cycle": oracle,
                "dfs_has_cycle": dfs, "agree": oracle == dfs}),
            )
        }
        "catalog" => {
            check_fields(input, &[], "catalog")?;
            Ok(json!({"graphs": graph::GRAPH_NAMES,
            "subjects": subjects::all_subjects().iter().map(|s| s.name().to_string()).collect::<Vec<_>>(),
            "transforms": transforms::TRANSFORMS.iter().map(|t| json!({"name": t.name, "class": t.class.as_str()})).collect::<Vec<_>>(),
            "gate_transforms": runner::GATE_TRANSFORMS,
            "lossy_residual_max": checker::LOSSY_RESIDUAL_MAX}))
        }
        _ => Err(OrganelleError::not_found(format!(
            "unknown op {}",
            bounded(op)
        ))),
    }
}
fn contract(op: &str, d: &str) -> Contract {
    let schema = match op {
        "check" => {
            json!({"type":"object","additionalProperties":false,"required":["graph","subject","transform"],"properties":{"graph":{"type":"string"},"subject":{"type":"string"},"transform":{"type":"string"},"seed":{"type":"integer","minimum":0}}})
        }
        "gate_verdict" => {
            json!({"type":"object","additionalProperties":false,"required":["total_tests"],"properties":{"total_tests":{"type":"integer","minimum":0},"gate_missing":{"type":"array","maxItems":1024,"items":{"type":"string"}},"gate_fails":{"type":"integer","minimum":0},"total_vacuous":{"type":"integer","minimum":0},"total_fails":{"type":"integer","minimum":0}}})
        }
        "oracle_cycle" => {
            json!({"type":"object","additionalProperties":false,"required":["n","arcs"],"properties":{"n":{"type":"integer","minimum":0,"maximum":4096},"arcs":{"type":"array","maxItems":65536}}})
        }
        _ => json!({"type":"object","additionalProperties":false,"properties":{}}),
    };
    Contract {
        op: op.into(),
        description: format!("{d}; strict invisible/missing-null-mistyped handling"),
        input_schema: schema,
        mutation_class: Some(MutationClass::ReadOnly),
        required_capability: None,
    }
}
pub fn manifest() -> OrganelleManifest {
    OrganelleManifest { schema_version: MANIFEST_SCHEMA_VERSION.to_string(), name: "babel".to_string(), codon: "bb".to_string(), version: "0.1.0".to_string(),
        description: "babel metamorphic representation gate: check one graph/subject/transform/seed, batch gate verdict, cycle oracle vs DFS agreement, catalog (registry row 184); CLI batch file runner not exposed".to_string(),
        contracts: vec![contract("check","metamorphic check: built-in graph + subject + transform + seed -> verdict/residual/detail"),
            contract("gate_verdict","batch acceptance gate verdict + exit code (empty/vacuous/missing-gate batches fail)"),
            contract("oracle_cycle","Kahn cycle oracle vs DFS subject on caller arcs; agreement reported"),
            contract("catalog","built-in graphs, subjects, transforms with classes, gate set, lossy bound")],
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
    fn reversible_check_passes_and_unknown_rejected() {
        let ok = handle_op("check", &json!({"graph":"karate","subject":"pagerank","transform":"graph_isomorphism","seed":7})).unwrap();
        assert_eq!(ok["verdict"], "PASS");
        assert!(handle_op(
            "check",
            &json!({"graph":"nope","subject":"pagerank","transform":"graph_isomorphism"})
        )
        .is_err());
    }
    #[test]
    fn gate_and_oracle() {
        let g = handle_op(
            "gate_verdict",
            &json!({"total_tests":0,"gate_missing":[],"gate_fails":0,"total_vacuous":0}),
        )
        .unwrap();
        assert!(g["verdict"].as_str().unwrap().starts_with("FAIL"));
        assert_eq!(g["exit_code"], 1);
        let o = handle_op("oracle_cycle", &json!({"n":3,"arcs":[[0,1],[1,2],[2,0]]})).unwrap();
        assert_eq!(o["oracle_has_cycle"], true);
        assert_eq!(o["agree"], true);
        let c = handle_op("catalog", &json!({})).unwrap();
        assert_eq!(c["transforms"].as_array().unwrap().len(), 12);
    }
}
