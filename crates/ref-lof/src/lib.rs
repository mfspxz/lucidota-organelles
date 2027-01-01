//! ref-lof (codon `lo`) — Local Outlier Factor (Breunig, Kriegel, Ng,
//! Sander 2000): k-distance, reachability distance, local reachability
//! density, LOF = mean lrd(neighbors)/lrd(p). Exact O(n^2) euclidean.
//! Acquired wave5 cap308 from unmapped
//! `algo:2b-local-outlier-factor-breunig-kriegel-ng-sander-2000`.
//! Ties at k-distance are all neighbors (paper definition, |N_k| >= k).
//! Fail-closed: k<1 or k>=n, ragged/non-finite points, exact duplicate
//! points (reachability sum 0 => lrd undefined, reported not faked).
use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
use organelle_manifest::{
    Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
    MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
};
use serde_json::Value;
use std::sync::Arc;
pub const MAX_POINTS: usize = 2_000;
pub const MAX_DIM: usize = 1_024;
/// Wave62: exact O(n^2 * dim) work budget; n=2000 x dim=1024 was
/// admitted (~4e9 operations) under the separate n/dim caps.
pub const MAX_WORK: u64 = 16_000_000;
fn err(m: impl Into<String>) -> OrganelleError {
    OrganelleError::new("rejected", m)
}

/// Wave130: extended invisible set (variation selectors incl.
/// supplement, tag chars, Hangul fillers, grapheme joiner, braille
/// blank, ...) — the wave94/95 set let these mint lookalike
/// identities and leak through error echoes.
fn is_invisible(c: char) -> bool {
    matches!(c,
        '\u{00ad}' | '\u{034f}' | '\u{061c}' | '\u{115f}' | '\u{1160}'
        | '\u{17b4}' | '\u{17b5}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
        | '\u{2028}' | '\u{2029}' | '\u{202a}'..='\u{202e}'
        | '\u{2060}'..='\u{206f}' | '\u{2800}' | '\u{3164}'
        | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}'
        | '\u{e0001}' | '\u{e0020}'..='\u{e007f}' | '\u{e0100}'..='\u{e01ef}')
}
fn echo(s: &str) -> String {
    let mut out: String = s
        .chars()
        .take(64)
        .map(|c| {
            if c.is_control() || is_invisible(c) {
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
fn type_name(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}
/// Wave130: missing vs null vs mistyped were conflated into one
/// message; distinguish them (schema `required` is not `null`).
fn field<'a>(input: &'a Value, key: &str, path: &str) -> Result<&'a Value, OrganelleError> {
    match input.get(key) {
        None => Err(err(format!("{path}: missing (required)"))),
        Some(Value::Null) => Err(err(format!("{path}: null not allowed"))),
        Some(v) => Ok(v),
    }
}

fn check_fields(input: &Value, allowed: &[&str], what: &str) -> Result<(), OrganelleError> {
    let obj = input
        .as_object()
        .ok_or_else(|| err(format!("{what}: object required")))?;
    if let Some(k) = obj.keys().find(|k| !allowed.contains(&k.as_str())) {
        return Err(err(format!("unknown field {}", echo(k))));
    }
    Ok(())
}
fn integral_u64(v: &Value, what: &str) -> Result<u64, OrganelleError> {
    // Wave62: integral floats (2.0) from JSON producers were refused;
    // non-integral/negative/beyond-exact-range still rejected.
    if let Some(u) = v.as_u64() {
        return Ok(u);
    }
    match v.as_f64() {
        Some(x) if x >= 0.0 && x.fract() == 0.0 && x <= 9_007_199_254_740_992.0 => Ok(x as u64),
        _ => Err(err(format!(
            "{what}: integer required, got {}",
            type_name(v)
        ))),
    }
}

pub struct Lof {
    pub lof: Vec<f64>,
    pub lrd: Vec<f64>,
    pub kdist: Vec<f64>,
    pub neighbors: Vec<Vec<usize>>,
    pub dist: Vec<Vec<f64>>,
}
pub fn parse_points(input: &Value) -> Result<(Vec<Vec<f64>>, usize), OrganelleError> {
    let points_v = field(input, "points", "points")?;
    let arr = points_v.as_array().ok_or_else(|| {
        err(format!(
            "points: array required, got {}",
            type_name(points_v)
        ))
    })?;
    if arr.len() < 3 {
        return Err(err("points: at least 3 required"));
    }
    if arr.len() > MAX_POINTS {
        return Err(err("points: at most 2000 (exact O(n^2))"));
    }
    let k = integral_u64(field(input, "k", "k")?, "k")? as usize;
    if k < 1 || k >= arr.len() {
        return Err(err("k: 1 <= k < n required"));
    }
    // Work budget from raw shape, before converting any coordinates.
    let dim0 = arr[0].as_array().map_or(0, |r| r.len()) as u64;
    if (arr.len() as u64).pow(2) * dim0 > MAX_WORK {
        return Err(err("points: work budget n^2*dim at most 16000000 exceeded"));
    }
    let mut pts = Vec::new();
    let mut dim = 0usize;
    for (i, p) in arr.iter().enumerate() {
        let coords = p
            .as_array()
            .ok_or_else(|| err(format!("points[{i}]: array required, got {}", type_name(p))))?;
        if coords.is_empty() || coords.len() > MAX_DIM {
            return Err(err("points[]: 1..=1024 dimensions required"));
        }
        if dim == 0 {
            dim = coords.len();
        } else if coords.len() != dim {
            return Err(err("points: ragged dimensions"));
        }
        let mut v = Vec::new();
        for (j, c) in coords.iter().enumerate() {
            // Wave95: integer coords beyond 2^53 collapse as f64.
            if let Some(u) = c.as_u64() {
                if u > (1u64 << 53) {
                    return Err(err("points[][]: integer beyond exact f64 range"));
                }
            } else if let Some(s) = c.as_i64() {
                if s.unsigned_abs() > (1u64 << 53) {
                    return Err(err("points[][]: integer beyond exact f64 range"));
                }
            }
            let x = c.as_f64().ok_or_else(|| {
                err(format!(
                    "points[{i}][{j}]: numeric required, got {}",
                    type_name(c)
                ))
            })?;
            if !x.is_finite() {
                return Err(err(format!("points[{i}][{j}]: finite required")));
            }
            v.push(x);
        }
        pts.push(v);
    }
    for i in 0..pts.len() {
        for j in i + 1..pts.len() {
            if pts[i] == pts[j] {
                return Err(err(format!(
                    "points: exact duplicates at {i},{j} (lrd undefined)"
                )));
            }
        }
    }
    Ok((pts, k))
}
/// Euclidean distance with per-pair scaling: naive squared differences
/// overflow to inf at |coord| ~1e200 and underflow at subnormal scale.
fn scaled_dist(a: &[f64], b: &[f64]) -> f64 {
    let m = a
        .iter()
        .zip(b)
        .fold(0.0f64, |m, (x, y)| m.max(x.abs()).max(y.abs()));
    if m == 0.0 {
        return 0.0;
    }
    let s: f64 = a
        .iter()
        .zip(b)
        .map(|(x, y)| {
            let d = x / m - y / m;
            d * d
        })
        .sum();
    m * s.sqrt()
}
pub fn compute(pts: &[Vec<f64>], k: usize) -> Result<Lof, OrganelleError> {
    let n = pts.len();
    if !(3..=MAX_POINTS).contains(&n) {
        return Err(err("compute: 3..=2000 points required"));
    }
    if !(1..n).contains(&k) {
        return Err(err("compute: 1 <= k < n required"));
    }
    let dim = pts[0].len();
    if dim == 0 || dim > MAX_DIM {
        return Err(err("compute: 1..=1024 dimensions required"));
    }
    if (n as u64).pow(2) * dim as u64 > MAX_WORK {
        return Err(err(
            "compute: work budget n^2*dim at most 16000000 exceeded",
        ));
    }
    for p in pts {
        if p.len() != dim || p.iter().any(|x| !x.is_finite()) {
            return Err(err("compute: uniform finite points required"));
        }
    }
    let mut dist = vec![vec![0.0; n]; n];
    for i in 0..n {
        for j in i + 1..n {
            let d = scaled_dist(&pts[i], &pts[j]);
            if !d.is_finite() {
                return Err(err("compute: distance exceeds f64 range"));
            }
            if d == 0.0 {
                return Err(err("compute: exact duplicates (lrd undefined)"));
            }
            dist[i][j] = d;
            dist[j][i] = d;
        }
    }
    let mut kdist = vec![0.0; n];
    let mut neighbors: Vec<Vec<usize>> = Vec::new();
    for i in 0..n {
        let mut ds: Vec<f64> = (0..n).filter(|&j| j != i).map(|j| dist[i][j]).collect();
        ds.sort_by(|a, b| a.partial_cmp(b).unwrap());
        kdist[i] = ds[k - 1];
        neighbors.push(
            (0..n)
                .filter(|&j| j != i && dist[i][j] <= kdist[i])
                .collect(),
        );
    }
    let mut lrd = vec![0.0; n];
    for i in 0..n {
        // Wave95: reachability sum overflows at large scale while the
        // mean (and lrd = 1/mean) is finite; sum scaled by the max.
        // Wave130: sums in neighbor-index order made scores drift
        // under point permutation; sum in canonical value order.
        let mut reach: Vec<f64> = neighbors[i]
            .iter()
            .map(|&o| kdist[o].max(dist[i][o]))
            .collect();
        reach.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let m = reach.iter().fold(0.0f64, |m, &x| m.max(x));
        if m == 0.0 || !m.is_finite() {
            return Err(err("lrd undefined: zero/non-finite reachability sum"));
        }
        let mean = m * (reach.iter().map(|&x| x / m).sum::<f64>() / reach.len() as f64);
        lrd[i] = 1.0 / mean;
        if !lrd[i].is_finite() || lrd[i] == 0.0 {
            return Err(err("lrd outside f64 range"));
        }
    }
    // Wave95: neighbor-lrd sum overflows at tiny scale while the mean
    // ratio is finite; average scaled by the max neighbor lrd.
    let lof: Vec<f64> = (0..n)
        .map(|i| {
            let m = neighbors[i].iter().fold(0.0f64, |m, &o| m.max(lrd[o]));
            let mut ratios: Vec<f64> = neighbors[i].iter().map(|&o| lrd[o] / m).collect();
            ratios.sort_by(|a, b| a.partial_cmp(b).unwrap());
            let mean_ratio = ratios.iter().sum::<f64>() / neighbors[i].len() as f64;
            mean_ratio * (m / lrd[i])
        })
        .collect();
    if lof.iter().any(|x| !x.is_finite()) {
        return Err(err("lof outside f64 range"));
    }
    Ok(Lof {
        lof,
        lrd,
        kdist,
        neighbors,
        dist,
    })
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "score" => {
            check_fields(input, &["points", "k"], "input")?;
            let (pts, k) = parse_points(input)?;
            let r = compute(&pts, k)?;
            let mut rows: Vec<Value> = (0..pts.len())
                .map(|i| {
                    serde_json::json!(
                {"index": i, "lof": r.lof[i], "lrd": r.lrd[i], "k_distance": r.kdist[i],
                 "neighbor_count": r.neighbors[i].len()})
                })
                .collect();
            rows.sort_by(|x, y| {
                y["lof"]
                    .as_f64()
                    .unwrap()
                    .partial_cmp(&x["lof"].as_f64().unwrap())
                    .unwrap()
                    .then(x["index"].as_u64().cmp(&y["index"].as_u64()))
            });
            Ok(serde_json::json!({"scores": rows, "n": pts.len(), "k": k,
                "max_lof": rows[0]["lof"], "max_index": rows[0]["index"]}))
        }
        "explain" => {
            check_fields(input, &["points", "k", "index"], "input")?;
            // Wave62: index was validated only after the full compute,
            // so compute errors masked a bad index.
            let i = integral_u64(field(input, "index", "index")?, "index")? as usize;
            let (pts, k) = parse_points(input)?;
            if i >= pts.len() {
                return Err(err("index: out of range"));
            }
            let r = compute(&pts, k)?;
            let nb: Vec<Value> = r.neighbors[i]
                .iter()
                .map(|&o| {
                    serde_json::json!(
                {"index": o, "distance": r.dist[i][o], "reachability": r.kdist[o].max(r.dist[i][o]),
                 "neighbor_k_distance": r.kdist[o], "neighbor_lrd": r.lrd[o]})
                })
                .collect();
            Ok(
                serde_json::json!({"index": i, "lof": r.lof[i], "lrd": r.lrd[i],
                "k_distance": r.kdist[i], "k": k, "neighbors": nb}),
            )
        }
        _ => Err(OrganelleError::not_found(format!(
            "unknown op {}",
            echo(op)
        ))),
    }
}
pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "lof".to_string(),
        codon: "lo".to_string(),
        version: "1.0.0".to_string(),
        description: "Local Outlier Factor (Breunig et al. 2000), exact euclidean".to_string(),
        contracts: vec![
            Contract {
                op: "score".to_string(),
                description: "LOF score for every point".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["points","k"],"properties":{"points":{"type":"array","minItems":3,"maxItems":2000,"description":"finite coordinates, uniform dimension, no exact duplicates (handler-enforced)","items":{"type":"array","minItems":1,"maxItems":1024,"items":{"type":"number"}}},"k":{"type":"integer","minimum":1,"description":"1 <= k < n where n = points count (handler-enforced)"}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "explain".to_string(),
                description: "Neighbor/reachability breakdown for one point".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["points","k","index"],"properties":{"points":{"type":"array","minItems":3,"maxItems":2000,"description":"finite coordinates, uniform dimension, no exact duplicates (handler-enforced)","items":{"type":"array","minItems":1,"maxItems":1024,"items":{"type":"number"}}},"k":{"type":"integer","minimum":1,"description":"1 <= k < n where n = points count (handler-enforced)"},"index":{"type":"integer","minimum":0,"description":"index < n where n = points count (handler-enforced)"}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
        ],
        authority: Authority {
            mutation_class: MutationClass::ReadOnly,
            declared_valence: Valence::Proven,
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
    fn cluster_outlier() -> Value {
        // tight 2D cluster + far point at index 6
        serde_json::json!({"points":[[0.0,0.0],[0.1,0.0],[0.0,0.1],[0.1,0.1],[0.05,0.05],[0.15,0.05],[10.0,10.0]],"k":3})
    }
    #[test]
    fn manifest_validates() {
        assert!(organelle_manifest::validate_manifest_json(
            &serde_json::to_value(manifest()).unwrap()
        )
        .is_ok());
    }
    #[test]
    fn outlier_scores_highest() {
        let o = handle_op("score", &cluster_outlier()).unwrap();
        assert_eq!(o["max_index"], 6);
        assert!(o["max_lof"].as_f64().unwrap() > 5.0, "{}", o["max_lof"]);
        for r in o["scores"].as_array().unwrap() {
            if r["index"] != 6 {
                assert!(r["lof"].as_f64().unwrap() < 2.0);
            }
        }
    }
    #[test]
    fn uniform_grid_lof_near_one() {
        // 3x3 grid spacing 1, k=4: center lof exactly ~1
        let mut pts = Vec::new();
        for x in 0..3 {
            for y in 0..3 {
                pts.push(serde_json::json!([x as f64, y as f64]));
            }
        }
        let o = handle_op(
            "explain",
            &serde_json::json!({"points":pts,"k":4,"index":4}),
        )
        .unwrap();
        assert!(
            (o["lof"].as_f64().unwrap() - 1.0).abs() < 0.35,
            "{}",
            o["lof"]
        );
    }
    #[test]
    fn explain_neighbors_match_k() {
        let mut v = cluster_outlier();
        v["index"] = serde_json::json!(0);
        let o = handle_op("explain", &v).unwrap();
        assert_eq!(o["index"], 0);
        assert!(o["neighbors"].as_array().unwrap().len() >= 3);
    }
    #[test]
    fn ties_all_neighbors() {
        // square corners, k=1: each corner has 2 neighbors at kdist=1 (tie)
        let o = handle_op(
            "score",
            &serde_json::json!(
            {"points":[[0.0,0.0],[1.0,0.0],[0.0,1.0],[1.0,1.0]],"k":1}),
        )
        .unwrap();
        for r in o["scores"].as_array().unwrap() {
            assert_eq!(r["neighbor_count"], 2);
            assert!((r["lof"].as_f64().unwrap() - 1.0).abs() < 1e-12);
        }
    }
    #[test]
    fn fail_closed() {
        assert!(handle_op("score", &serde_json::json!({"points":[[0.0],[1.0]],"k":1})).is_err());
        assert!(handle_op(
            "score",
            &serde_json::json!({"points":[[0.0],[1.0],[2.0]],"k":3})
        )
        .is_err());
        assert!(handle_op(
            "score",
            &serde_json::json!({"points":[[0.0],[0.0],[2.0]],"k":1})
        )
        .is_err()); // duplicates
        assert!(handle_op(
            "score",
            &serde_json::json!({"points":[[0.0,1.0],[1.0],[2.0,3.0]],"k":1})
        )
        .is_err()); // ragged
        assert!(handle_op("x", &serde_json::json!({})).is_err());
    }
}
