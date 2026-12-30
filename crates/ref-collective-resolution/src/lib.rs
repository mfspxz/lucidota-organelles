//! ref-collective-resolution (codon `co`) — graph-based collective
//! entity resolution (cap314, wave7): pairwise same-entity log-odds
//! weights are resolved JOINTLY into a partition (transitivity is a
//! hard constraint, unlike pairwise Fellegi-Sunter `fs` decisions),
//! maximizing the sum of intra-cluster weights (correlation-clustering
//! MAP). Exact by restricted-growth-string enumeration of all set
//! partitions, n <= 11 (Bell(11) = 678570); larger inputs are rejected
//! fail-closed rather than silently approximated. Ties break toward
//! fewer intra-cluster pairs (no merge without evidence), then
//! lexicographically smallest encoding. Acquired from unmapped
//! `algo:1c-graph-based-collective-resolution-formulation`.
use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
use organelle_manifest::{
    Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
    MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;
fn err(m: impl Into<String>) -> OrganelleError {
    OrganelleError::new("rejected", m)
}
fn check_fields(input: &Value, allowed: &[&str]) -> Result<(), OrganelleError> {
    let obj = input
        .as_object()
        .ok_or_else(|| err("input must be an object"))?;
    for k in obj.keys() {
        if !allowed.contains(&k.as_str()) {
            return Err(err("unknown field"));
        }
    }
    Ok(())
}
fn nz(x: f64) -> f64 {
    if x == 0.0 {
        0.0
    } else {
        x
    }
}

pub const MAX_N: usize = 11;
struct Problem {
    records: Vec<String>,
    w: Vec<Vec<f64>>,
    given: Vec<(usize, usize, f64)>,
    scale: f64,
    total_abs_scaled: f64,
}
fn exact(v: &Value) -> Option<f64> {
    if let Some(u) = v.as_u64() {
        if u > 9_007_199_254_740_992 {
            return None;
        }
        return Some(u as f64);
    }
    if let Some(i) = v.as_i64() {
        if i.unsigned_abs() > 9_007_199_254_740_992 {
            return None;
        }
        return Some(i as f64);
    }
    v.as_f64()
}
fn ident_ok(s: &str) -> bool {
    !s.trim().is_empty()
        && s.trim() == s
        && s.chars().count() <= 4096
        && !s.chars().any(|c| c.is_control())
}
fn parse(input: &Value) -> Result<Problem, OrganelleError> {
    parse_op(input, false)
}
fn parse_op(input: &Value, allow_clusters: bool) -> Result<Problem, OrganelleError> {
    if allow_clusters {
        check_fields(input, &["records", "pairs", "clusters"])?;
    } else {
        check_fields(input, &["records", "pairs"])?;
    }
    let recs = input["records"]
        .as_array()
        .ok_or_else(|| err("records: array required"))?;
    if recs.is_empty() || recs.len() > MAX_N {
        return Err(err(format!(
            "records: 1..={MAX_N} required (exact enumeration bound)"
        )));
    }
    let mut records = Vec::with_capacity(recs.len());
    let mut idx: HashMap<String, usize> = HashMap::new();
    for r in recs {
        let s = r
            .as_str()
            .ok_or_else(|| err("records[]: string required"))?;
        if !ident_ok(s) || idx.contains_key(s) {
            return Err(err(
                "records[]: non-blank unpadded unique <=4096 chars, no control characters required",
            ));
        }
        idx.insert(s.to_string(), records.len());
        records.push(s.to_string());
    }
    let n = records.len();
    let mut w = vec![vec![0.0f64; n]; n];
    let mut given = Vec::new();
    let pairs = input["pairs"]
        .as_array()
        .ok_or_else(|| err("pairs: array required"))?;
    if pairs.len() > 100_000 {
        return Err(err("pairs: exceeds 100000 entries"));
    }
    let mut raw: Vec<(usize, usize, f64)> = Vec::new();
    for p in pairs {
        check_fields(p, &["a", "b", "weight"])?;
        let a = p["a"]
            .as_str()
            .and_then(|s| idx.get(s))
            .ok_or_else(|| err("pairs[].a: known record required"))?;
        let b = p["b"]
            .as_str()
            .and_then(|s| idx.get(s))
            .ok_or_else(|| err("pairs[].b: known record required"))?;
        if a == b {
            return Err(err("pairs[]: a != b required"));
        }
        let weight = exact(&p["weight"])
            .ok_or_else(|| err("pairs[].weight: numeric (integers <=2^53) required"))?;
        if !weight.is_finite() {
            return Err(err("pairs[].weight: finite required"));
        }
        let weight = nz(weight);
        let (a, b) = if a < b { (*a, *b) } else { (*b, *a) };
        if given.iter().any(|&(x, y, _)| x == a && y == b) {
            return Err(err("pairs[]: duplicate pair"));
        }
        given.push((a, b, weight));
        raw.push((a, b, weight));
    }
    // power-of-two scaling (exact) so objective sums cannot overflow
    // intermediately when the true objective is finite
    let max_abs = raw.iter().map(|&(_, _, x)| x.abs()).fold(0.0f64, f64::max);
    let scale = if max_abs > 0.0 {
        (max_abs.log2().floor()).exp2()
    } else {
        1.0
    };
    let mut total_abs_scaled = 0.0f64;
    for &(a, b, weight) in &raw {
        w[a][b] = weight / scale;
        w[b][a] = weight / scale;
        total_abs_scaled += (weight / scale).abs();
    }
    Ok(Problem {
        records,
        w,
        given,
        scale,
        total_abs_scaled,
    })
}
fn clusters_of(records: &[String], assign: &[usize]) -> Vec<Vec<String>> {
    let k = assign.iter().max().map(|m| m + 1).unwrap_or(0);
    let mut out = vec![Vec::new(); k];
    for (i, &c) in assign.iter().enumerate() {
        out[c].push(records[i].clone());
    }
    out
}
struct Best {
    assign: Vec<usize>,
    objective: f64,
    intra: usize,
    runner_up: f64,
    evaluated: u64,
}
fn solve(p: &Problem) -> Best {
    fn rec(
        p: &Problem,
        i: usize,
        assign: &mut Vec<usize>,
        obj: f64,
        intra: usize,
        best: &mut Best,
    ) {
        if i == p.records.len() {
            best.evaluated += 1;
            // Exact comparison: an absolute epsilon tie-break chose
            // strictly worse partitions and drove margin negative.
            let better = obj > best.objective
                || (obj == best.objective
                    && (intra < best.intra || (intra == best.intra && *assign < best.assign)));
            if better {
                if best.evaluated > 1 {
                    best.runner_up = best.runner_up.max(best.objective);
                }
                best.objective = obj;
                best.intra = intra;
                best.assign = assign.clone();
            } else if obj > best.runner_up {
                best.runner_up = obj;
            }
            return;
        }
        let nclusters = assign.iter().max().map(|m| m + 1).unwrap_or(0);
        for c in 0..=nclusters {
            // incremental objective: weights from i to earlier members of c
            let (mut add, mut add_intra) = (0.0f64, 0usize);
            for (j, &aj) in assign.iter().enumerate().take(i) {
                if aj == c {
                    add += p.w[j][i];
                    add_intra += 1;
                }
            }
            assign.push(c);
            rec(p, i + 1, assign, obj + add, intra + add_intra, best);
            assign.pop();
        }
    }
    let mut best = Best {
        assign: vec![],
        objective: f64::NEG_INFINITY,
        intra: usize::MAX,
        runner_up: f64::NEG_INFINITY,
        evaluated: 0,
    };
    rec(p, 0, &mut Vec::new(), 0.0, 0, &mut best);
    if best.runner_up == f64::NEG_INFINITY {
        best.runner_up = best.objective;
    }
    best
}
fn conflicts(p: &Problem, assign: &[usize]) -> Value {
    let (mut pos_split, mut neg_together) = (Vec::new(), Vec::new());
    for &(a, b, weight) in &p.given {
        let row = serde_json::json!({"a": p.records[a], "b": p.records[b], "weight": weight});
        if weight > 0.0 && assign[a] != assign[b] {
            pos_split.push(row.clone());
        }
        if weight < 0.0 && assign[a] == assign[b] {
            neg_together.push(row);
        }
    }
    serde_json::json!({"positive_but_split": pos_split, "negative_but_together": neg_together})
}
pub fn resolve(input: &Value) -> Result<Value, OrganelleError> {
    let p = parse(input)?;
    let best = solve(&p);
    let (objective, runner, margin) = (
        best.objective * p.scale,
        best.runner_up * p.scale,
        (best.objective - best.runner_up) * p.scale,
    );
    if !(objective.is_finite() && runner.is_finite() && margin.is_finite()) {
        return Err(err("objective non-finite"));
    }
    Ok(
        serde_json::json!({"records": p.records, "clusters": clusters_of(&p.records, &best.assign),
        "assignment": best.assign, "objective": nz(objective),
        "runner_up_objective": nz(runner), "margin": nz(margin),
        "partitions_evaluated": best.evaluated, "exact": true,
        "conflicts": conflicts(&p, &best.assign),
        "note": "missing pairs weigh 0; ties break to fewer merges; transitivity hard-enforced"}),
    )
}
pub fn score(input: &Value) -> Result<Value, OrganelleError> {
    // clusters shape validated before records/pairs (no masking)
    check_fields(input, &["records", "pairs", "clusters"])?;
    let clusters = input["clusters"]
        .as_array()
        .ok_or_else(|| err("clusters: array required"))?;
    if clusters.len() > 100_000 {
        return Err(err("clusters: exceeds 100000 entries"));
    }
    for c in clusters {
        let members = c
            .as_array()
            .ok_or_else(|| err("clusters[]: array required"))?;
        if members.is_empty() {
            return Err(err("clusters[]: non-empty required"));
        }
        for m in members {
            let s = m
                .as_str()
                .ok_or_else(|| err("clusters[][]: string required"))?;
            if !ident_ok(s) {
                return Err(err("clusters[][]: known record required"));
            }
        }
    }
    let p = parse_op(input, true)?;
    let mut assign = vec![usize::MAX; p.records.len()];
    for (ci, c) in clusters.iter().enumerate() {
        let members = c
            .as_array()
            .ok_or_else(|| err("clusters[]: array required"))?;
        if members.is_empty() {
            return Err(err("clusters[]: non-empty required"));
        }
        for m in members {
            let s = m
                .as_str()
                .ok_or_else(|| err("clusters[][]: string required"))?;
            let i = p
                .records
                .iter()
                .position(|r| r == s)
                .ok_or_else(|| err("clusters[][]: known record required"))?;
            if assign[i] != usize::MAX {
                return Err(err("clusters: record in two clusters"));
            }
            assign[i] = ci;
        }
    }
    if assign.contains(&usize::MAX) {
        return Err(err("clusters: must cover every record"));
    }
    let mut objective = 0.0;
    for i in 0..p.records.len() {
        for j in (i + 1)..p.records.len() {
            if assign[i] == assign[j] {
                objective += p.w[i][j];
            }
        }
    }
    let best = solve(&p);
    let gap_scaled = best.objective - objective;
    let (objective, optimal, gap) = (
        objective * p.scale,
        best.objective * p.scale,
        gap_scaled * p.scale,
    );
    if !(objective.is_finite() && optimal.is_finite() && gap.is_finite()) {
        return Err(err("objective non-finite"));
    }
    Ok(
        serde_json::json!({"clusters": clusters_of(&p.records, &assign),
        "objective": nz(objective), "optimal_objective": nz(optimal),
        "gap_to_optimal": nz(gap),
        "is_optimal": gap_scaled.abs() <= 8.0 * f64::EPSILON * p.total_abs_scaled.max(1.0),
        "conflicts": conflicts(&p, &assign)}),
    )
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "resolve" => resolve(input),
        "score" => score(input),
        _ => Err(OrganelleError::not_found("unknown op")),
    }
}
pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(), name: "collective-resolution".to_string(), codon: "co".to_string(),
        version: "1.0.0".to_string(), description: "Graph-based collective entity resolution: exact MAP partition (correlation clustering) over pairwise log-odds, n<=11".to_string(),
        contracts: vec![Contract { op: "resolve".to_string(), description: "Exact optimal partition maximizing intra-cluster log-odds".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["records","pairs"],"properties":{"records":{"type":"array","minItems":1,"maxItems":11,"items":{"type":"string","maxLength":4096}},"pairs":{"type":"array","maxItems":100000}}}), mutation_class: None, required_capability: None },
            Contract { op: "score".to_string(), description: "Score a proposed partition and its gap to the exact optimum".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["records","pairs","clusters"],"properties":{"records":{"type":"array","minItems":1,"maxItems":11,"items":{"type":"string","maxLength":4096}},"pairs":{"type":"array","maxItems":100000},"clusters":{"type":"array","maxItems":100000}}}), mutation_class: None, required_capability: None }],
        authority: Authority { mutation_class: MutationClass::ReadOnly, declared_valence: Valence::Proven, required_capability: None, granted_capabilities: vec![] },
        transports: Transport::all().to_vec(),
        receipt_policy: ReceiptPolicy { content_addressed: true, algorithm: RECEIPT_ALGORITHM.to_string(), chain: true },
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
    fn inp(pairs: Value) -> Value {
        serde_json::json!({"records":["a","b","c"],"pairs":pairs})
    }
    #[test]
    fn manifest_validates() {
        assert!(organelle_manifest::validate_manifest_json(
            &serde_json::to_value(manifest()).unwrap()
        )
        .is_ok());
    }
    #[test]
    fn all_positive_one_cluster() {
        let o = resolve(&inp(serde_json::json!([
            {"a":"a","b":"b","weight":2.0},{"a":"b","b":"c","weight":2.0},
            {"a":"a","b":"c","weight":2.0}])))
        .unwrap();
        assert_eq!(o["clusters"], serde_json::json!([["a", "b", "c"]]));
        assert_eq!(o["objective"], 6.0);
        assert_eq!(o["partitions_evaluated"], 5);
    } // Bell(3)
    #[test]
    fn transitivity_conflict_splits() {
        // a-b and b-c attract, a-c strongly repels: optimum keeps one pair (2) not all three (-1)
        let o = resolve(&inp(serde_json::json!([
            {"a":"a","b":"b","weight":2.0},{"a":"b","b":"c","weight":2.0},
            {"a":"a","b":"c","weight":-5.0}])))
        .unwrap();
        assert_eq!(o["objective"], 2.0);
        assert_eq!(o["clusters"].as_array().unwrap().len(), 2);
        assert_eq!(
            o["conflicts"]["positive_but_split"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
    }
    #[test]
    fn no_evidence_no_merge() {
        let o = resolve(&inp(serde_json::json!([]))).unwrap();
        assert_eq!(o["clusters"], serde_json::json!([["a"], ["b"], ["c"]]));
        assert_eq!(o["objective"], 0.0);
    }
    #[test]
    fn score_gap() {
        let mut v = inp(serde_json::json!([
            {"a":"a","b":"b","weight":2.0},{"a":"b","b":"c","weight":2.0},
            {"a":"a","b":"c","weight":-5.0}]));
        v["clusters"] = serde_json::json!([["a", "b", "c"]]);
        let o = score(&v).unwrap();
        assert_eq!(o["objective"], -1.0);
        assert_eq!(o["gap_to_optimal"], 3.0);
        assert_eq!(o["is_optimal"], false);
    }
    #[test]
    fn bell_numbers() {
        let recs: Vec<String> = (0..6).map(|i| i.to_string()).collect();
        let o = resolve(&serde_json::json!({"records":recs,"pairs":[]})).unwrap();
        assert_eq!(o["partitions_evaluated"], 203);
    } // Bell(6)
    #[test]
    fn fail_closed() {
        assert!(resolve(&serde_json::json!({"records":[],"pairs":[]})).is_err());
        let big: Vec<String> = (0..12).map(|i| i.to_string()).collect();
        assert!(resolve(&serde_json::json!({"records":big,"pairs":[]})).is_err());
        assert!(resolve(&inp(serde_json::json!([{"a":"a","b":"zz","weight":1.0}]))).is_err());
        assert!(resolve(&inp(serde_json::json!([
            {"a":"a","b":"b","weight":1.0},{"a":"b","b":"a","weight":1.0}])))
        .is_err());
        let mut v = inp(serde_json::json!([]));
        v["clusters"] = serde_json::json!([["a", "b"]]);
        assert!(score(&v).is_err());
        assert!(handle_op("x", &serde_json::json!({})).is_err());
    }
}
