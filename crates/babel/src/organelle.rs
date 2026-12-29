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

fn check_op(input: &Value) -> Result<Value, OrganelleError> {
    let graph_name = input["graph"]
        .as_str()
        .ok_or_else(|| err("graph required"))?;
    let subject_name = input["subject"]
        .as_str()
        .ok_or_else(|| err("subject required"))?;
    let transform_name = input["transform"]
        .as_str()
        .ok_or_else(|| err("transform required"))?;
    let seed = input["seed"].as_u64().unwrap_or(1);
    let g = graph::builder(graph_name).ok_or_else(|| {
        err(format!(
            "unknown graph {graph_name}; known: {:?}",
            graph::GRAPH_NAMES
        ))
    })?;
    let all = subjects::all_subjects();
    let subj = all
        .iter()
        .find(|s| s.name() == subject_name)
        .ok_or_else(|| err(format!("unknown subject {subject_name}")))?;
    let tdef = transforms::transform_by_name(transform_name)
        .ok_or_else(|| err(format!("unknown transform {transform_name}")))?;
    let base = subj.conclude(&g);
    let base_full = subj.full_ranks(&g);
    let mut rng = Rng::new(derive_seed(graph_name, transform_name, seed));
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
            let total = input["total_tests"]
                .as_u64()
                .ok_or_else(|| err("total_tests required"))?;
            let missing: Vec<String> =
                serde_json::from_value(input["gate_missing"].clone()).unwrap_or_default();
            let missing_refs: Vec<&str> = missing.iter().map(|s| s.as_str()).collect();
            let fails = input["gate_fails"].as_u64().unwrap_or(0);
            let vacuous = input["total_vacuous"].as_u64().unwrap_or(0);
            let total_fails = input["total_fails"].as_u64().unwrap_or(fails);
            Ok(
                json!({"verdict": runner::gate_verdict(total, &missing_refs, fails, vacuous),
                "exit_code": runner::batch_exit_code(total, missing.len(), total_fails, vacuous),
                "gate_transforms": runner::GATE_TRANSFORMS}),
            )
        }
        "oracle_cycle" => {
            let n = input["n"].as_u64().ok_or_else(|| err("n required"))? as u32;
            if n > 4096 {
                return Err(err("n capped at 4096"));
            }
            let raw = input["arcs"]
                .as_array()
                .ok_or_else(|| err("arcs array required"))?;
            if raw.len() > 65536 {
                return Err(err("arcs capped at 65536"));
            }
            let mut arcs: Vec<(u32, u32)> = Vec::new();
            for a in raw {
                let u = a[0].as_u64().ok_or_else(|| err("arcs[][0] required"))? as u32;
                let v = a[1].as_u64().ok_or_else(|| err("arcs[][1] required"))? as u32;
                if u >= n || v >= n {
                    return Err(err("arc endpoint out of range"));
                }
                arcs.push((u, v));
            }
            let oracle = checker::oracle_has_cycle(&arcs, n);
            let dfs = subjects::has_cycle_dfs(&arcs, n);
            Ok(
                json!({"n": n, "arcs": arcs.len(), "oracle_has_cycle": oracle,
                "dfs_has_cycle": dfs, "agree": oracle == dfs}),
            )
        }
        "catalog" => Ok(json!({"graphs": graph::GRAPH_NAMES,
            "subjects": subjects::all_subjects().iter().map(|s| s.name().to_string()).collect::<Vec<_>>(),
            "transforms": transforms::TRANSFORMS.iter().map(|t| json!({"name": t.name, "class": t.class.as_str()})).collect::<Vec<_>>(),
            "gate_transforms": runner::GATE_TRANSFORMS,
            "lossy_residual_max": checker::LOSSY_RESIDUAL_MAX})),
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
