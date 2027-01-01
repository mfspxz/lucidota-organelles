//! ref-isolation-forest (codon `if`) — Isolation Forest (Liu, Ting &
//! Zhou 2008, ICDM): random isolation trees over subsamples, anomaly
//! score s(x) = 2^(-E[h(x)] / c(psi)), h = path length + c(leaf size),
//! c(n) = 2H(n-1) - 2(n-1)/n (average path length of unsuccessful BST
//! search). Acquired wave6 cap310 from unmapped
//! `algo:2a-isolation-forest-liu-ting-zhou-2008-icdm`.
//! Deterministic: xorshift64* PRNG, caller seed (default 42); same
//! seed+input => identical scores, receipt-reproducible. Height limit
//! ceil(log2 psi) per paper. Fail-closed: n<2, ragged/non-finite
//! points, all points identical (no split exists; score undefined,
//! not faked as 0.5), bad trees/subsample bounds.
use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
use organelle_manifest::{
    Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
    MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
};
use serde_json::Value;
use std::sync::Arc;
pub const MAX_DIM: usize = 1_024;
pub const MAX_WORK: u64 = 2_000_000; // trees * n scoring budget
/// Wave62: total input cells cap; n x dim was unbounded for conversion
/// (1e6 x 1024 admitted) under the separate n/dim caps.
pub const MAX_CELLS: u64 = 1_000_000;
/// Wave96: tree-build work budget (trees x subsample x dim x height).
pub const MAX_BUILD_WORK: u64 = 100_000_000;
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

/// c(n): average path length of unsuccessful search in a BST of n keys.
pub fn c_factor(n: usize) -> f64 {
    if n <= 1 {
        return 0.0;
    }
    // Wave130: term-by-term H(n-1) made direct-API c_factor(1e12)
    // effectively hang; Euler-Maclaurin asymptotic above 1e6
    // (error < 1e-18 relative there), exact sum below.
    let h: f64 = if n > 1_000_000 {
        let m = (n - 1) as f64;
        m.ln() + std::f64::consts::EULER_GAMMA + 1.0 / (2.0 * m) - 1.0 / (12.0 * m * m)
            + 1.0 / (120.0 * m.powi(4))
    } else {
        (1..n).map(|i| 1.0 / i as f64).sum()
    };
    2.0 * h - 2.0 * (n - 1) as f64 / n as f64
}
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        // xorshift64*
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
}
enum Node {
    Leaf(usize),
    Split {
        feat: usize,
        val: f64,
        left: Box<Node>,
        right: Box<Node>,
    },
}
fn build(pts: &[Vec<f64>], idx: &[usize], depth: usize, limit: usize, rng: &mut Rng) -> Node {
    if idx.len() <= 1 || depth >= limit {
        return Node::Leaf(idx.len());
    }
    let dim = pts[0].len();
    // features with a non-degenerate range over this node
    let usable: Vec<usize> = (0..dim)
        .filter(|&f| {
            let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
            for &i in idx {
                lo = lo.min(pts[i][f]);
                hi = hi.max(pts[i][f]);
            }
            hi > lo
        })
        .collect();
    if usable.is_empty() {
        return Node::Leaf(idx.len());
    }
    let feat = usable[rng.below(usable.len())];
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    for &i in idx {
        lo = lo.min(pts[i][feat]);
        hi = hi.max(pts[i][feat]);
    }
    // Convex combination: hi-lo overflows to inf for extreme ranges.
    let u = rng.unit();
    let val = lo * (1.0 - u) + hi * u;
    let (l, r): (Vec<usize>, Vec<usize>) = idx.iter().partition(|&&i| pts[i][feat] < val);
    if l.is_empty() || r.is_empty() {
        return Node::Leaf(idx.len());
    }
    Node::Split {
        feat,
        val,
        left: Box::new(build(pts, &l, depth + 1, limit, rng)),
        right: Box::new(build(pts, &r, depth + 1, limit, rng)),
    }
}
fn path(node: &Node, x: &[f64], depth: usize, c_table: &[f64]) -> f64 {
    match node {
        // Wave130: c_factor(leaf) was recomputed per point per tree.
        Node::Leaf(size) => depth as f64 + c_table[*size],
        Node::Split {
            feat,
            val,
            left,
            right,
        } => path(
            if x[*feat] < *val { left } else { right },
            x,
            depth + 1,
            c_table,
        ),
    }
}
pub fn parse_points(input: &Value) -> Result<Vec<Vec<f64>>, OrganelleError> {
    let points_v = field(input, "points", "points")?;
    let arr = points_v.as_array().ok_or_else(|| {
        err(format!(
            "points: array required, got {}",
            type_name(points_v)
        ))
    })?;
    if arr.len() < 2 {
        return Err(err("points: at least 2 required"));
    }
    if arr.len() > 1_000_000 {
        return Err(err("points: at most 1000000"));
    }
    let mut pts = Vec::with_capacity(arr.len());
    let mut dim = 0usize;
    for (i, p) in arr.iter().enumerate() {
        let row = p
            .as_array()
            .ok_or_else(|| err(format!("points[{i}]: array required, got {}", type_name(p))))?;
        if row.is_empty() || row.len() > MAX_DIM {
            return Err(err("points[]: 1..=1024 dimensions required"));
        }
        if dim == 0 {
            dim = row.len();
        } else if row.len() != dim {
            return Err(err("points: ragged dimensions"));
        }
        let mut r = Vec::with_capacity(dim);
        for (j, v) in row.iter().enumerate() {
            // Wave96: integer coordinates beyond 2^53 rounded silently
            // as f64, collapsing distinct points.
            if let Some(i) = v.as_i64() {
                if i.unsigned_abs() > (1u64 << 53) {
                    return Err(err("points[][]: integer beyond exact f64 range"));
                }
            } else if let Some(u) = v.as_u64() {
                if u > (1u64 << 53) {
                    return Err(err("points[][]: integer beyond exact f64 range"));
                }
            }
            let x = v.as_f64().ok_or_else(|| {
                err(format!(
                    "points[{i}][{j}]: numeric required, got {}",
                    type_name(v)
                ))
            })?;
            if !x.is_finite() {
                return Err(err(format!("points[{i}][{j}]: finite required")));
            }
            r.push(x);
        }
        pts.push(r);
    }
    if pts.iter().all(|p| p == &pts[0]) {
        return Err(err("points: all identical, no isolation split exists"));
    }
    Ok(pts)
}
pub fn score(input: &Value) -> Result<Value, OrganelleError> {
    // Wave62: unknown fields silently defaulted (typo'd "sed"); optionals
    // and the work budget were validated only after converting every
    // point, so point-shape errors masked them.
    check_fields(input, &["points", "trees", "subsample", "seed"], "input")?;
    let points_v = field(input, "points", "points")?;
    let raw = points_v.as_array().ok_or_else(|| {
        err(format!(
            "points: array required, got {}",
            type_name(points_v)
        ))
    })?;
    if raw.len() < 2 {
        return Err(err("points: at least 2 required"));
    }
    if raw.len() > 1_000_000 {
        return Err(err("points: at most 1000000"));
    }
    let n = raw.len();
    // Absent optionals keep defaults; present-mistyped are rejected,
    // never silently defaulted.
    let opt_u64 = |key: &str| -> Result<Option<u64>, OrganelleError> {
        match input.get(key) {
            None => Ok(None),
            Some(Value::Null) => Err(err(format!("{key}: null not allowed"))),
            Some(v) => integral_u64(v, key).map(Some),
        }
    };
    let trees = opt_u64("trees")?.unwrap_or(100);
    if trees == 0 || trees > 10_000 {
        return Err(err("trees: 1..=10000 required"));
    }
    if trees > MAX_WORK / n as u64 {
        return Err(err("trees*n: work budget 2000000 exceeded"));
    }
    let psi = opt_u64("subsample")?.unwrap_or_else(|| n.min(256) as u64) as usize;
    if psi < 2 || psi > n {
        return Err(err("subsample: 2..=n required"));
    }
    let seed = opt_u64("seed")?.unwrap_or(42);
    if seed == 0 {
        return Err(err("seed: non-zero required (xorshift fixed point)"));
    }
    let dim0 = raw[0].as_array().map_or(0, |r| r.len()) as u64;
    if n as u64 * dim0 > MAX_CELLS {
        return Err(err("points: cells budget n*dim at most 1000000 exceeded"));
    }
    // Wave96: trees*n was the only work budget, but tree building
    // scans every dimension at every node: dim=1024 at the trees*n
    // cap admitted ~10^10 operations.
    let limit0 = (psi as f64).log2().ceil() as u64;
    if trees
        .saturating_mul(psi as u64)
        .saturating_mul(dim0)
        .saturating_mul(limit0.max(1))
        > MAX_BUILD_WORK
    {
        return Err(err("trees*subsample*dim: build work budget exceeded"));
    }
    let pts = parse_points(input)?;
    let c_table: Vec<f64> = (0..=psi).map(c_factor).collect();
    let limit = (psi as f64).log2().ceil() as usize;
    let mut rng = Rng(seed);
    let mut total = vec![0.0f64; n];
    for _ in 0..trees {
        // subsample without replacement: partial Fisher-Yates
        let mut idx: Vec<usize> = (0..n).collect();
        for i in 0..psi {
            let j = i + rng.below(n - i);
            idx.swap(i, j);
        }
        let tree = build(&pts, &idx[..psi], 0, limit, &mut rng);
        for (i, x) in pts.iter().enumerate() {
            total[i] += path(&tree, x, 0, &c_table);
        }
    }
    let cpsi = c_factor(psi);
    let mut rows: Vec<Value> = (0..n)
        .map(|i| {
            let mean_h = total[i] / trees as f64;
            serde_json::json!({"index": i, "score": 2f64.powf(-mean_h / cpsi), "mean_path": mean_h})
        })
        .collect();
    let (mut max_i, mut max_s) = (0usize, f64::NEG_INFINITY);
    for r in &rows {
        let s = r["score"].as_f64().unwrap();
        if s > max_s {
            max_s = s;
            max_i = r["index"].as_u64().unwrap() as usize;
        }
    }
    rows.sort_by(|a, b| {
        b["score"]
            .as_f64()
            .unwrap()
            .partial_cmp(&a["score"].as_f64().unwrap())
            .unwrap()
            .then(a["index"].as_u64().cmp(&b["index"].as_u64()))
    });
    Ok(
        serde_json::json!({"scores": rows, "n": n, "trees": trees, "subsample": psi,
        "seed": seed, "height_limit": limit, "c_subsample": cpsi,
        "max_index": max_i, "max_score": max_s}),
    )
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "score" => score(input),
        "c_factor" => {
            check_fields(input, &["n"], "input")?;
            let n = integral_u64(field(input, "n", "n")?, "n")? as usize;
            if n > 10_000_000 {
                return Err(err("n: at most 10000000"));
            }
            Ok(serde_json::json!({"n": n, "c": c_factor(n)}))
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
        name: "isolation-forest".to_string(),
        codon: "if".to_string(),
        version: "1.0.0".to_string(),
        description: "Isolation Forest anomaly score (Liu, Ting & Zhou 2008), deterministic seeded"
            .to_string(),
        contracts: vec![
            Contract {
                op: "score".to_string(),
                description: "Anomaly scores s=2^(-E[h]/c(psi)) for points".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["points"],"properties":{"points":{"type":"array","minItems":2,"maxItems":1000000,"description":"finite coordinates, uniform dimension (handler-enforced)","items":{"type":"array","minItems":1,"maxItems":1024,"items":{"type":"number"}}},"trees":{"type":"integer","minimum":1,"maximum":10000},"subsample":{"type":"integer","minimum":2,"description":"2..=n where n = points count (handler-enforced)"},"seed":{"type":"integer","minimum":1}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "c_factor".to_string(),
                description: "c(n)=2H(n-1)-2(n-1)/n average BST path length".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["n"],"properties":{"n":{"type":"integer","minimum":0,"maximum":10000000}}}),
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
        let mut pts: Vec<Value> = (0..50)
            .map(|i| serde_json::json!([(i % 10) as f64 * 0.01, (i / 10) as f64 * 0.01]))
            .collect();
        pts.push(serde_json::json!([10.0, 10.0]));
        serde_json::json!({"points": pts, "trees": 200, "seed": 7})
    }
    #[test]
    fn manifest_validates() {
        assert!(organelle_manifest::validate_manifest_json(
            &serde_json::to_value(manifest()).unwrap()
        )
        .is_ok());
    }
    #[test]
    fn c_factor_exact() {
        assert_eq!(c_factor(0), 0.0);
        assert_eq!(c_factor(1), 0.0);
        assert!((c_factor(2) - 1.0).abs() < 1e-12);
        // c(3)=2(1+1/2)-4/3=5/3; c(10)=2H9-1.8
        assert!((c_factor(3) - 5.0 / 3.0).abs() < 1e-12);
        let h9: f64 = (1..10).map(|i| 1.0 / i as f64).sum();
        assert!((c_factor(10) - (2.0 * h9 - 1.8)).abs() < 1e-12);
    }
    #[test]
    fn outlier_scores_highest() {
        let o = score(&cluster_outlier()).unwrap();
        assert_eq!(o["max_index"], 50);
        assert!(o["max_score"].as_f64().unwrap() > 0.6, "{}", o["max_score"]);
        let inlier_max = o["scores"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r["index"] != 50)
            .map(|r| r["score"].as_f64().unwrap())
            .fold(0.0, f64::max);
        assert!(o["max_score"].as_f64().unwrap() > inlier_max);
    }
    #[test]
    fn deterministic_same_seed() {
        let a = score(&cluster_outlier()).unwrap();
        let b = score(&cluster_outlier()).unwrap();
        assert_eq!(a, b);
    }
    #[test]
    fn scores_in_unit_interval() {
        let o = score(&cluster_outlier()).unwrap();
        for r in o["scores"].as_array().unwrap() {
            let s = r["score"].as_f64().unwrap();
            assert!(s > 0.0 && s <= 1.0);
        }
    }
    #[test]
    fn fail_closed() {
        assert!(score(&serde_json::json!({"points":[[0.0,0.0]]})).is_err());
        assert!(score(&serde_json::json!({"points":[[1.0],[1.0],[1.0]]})).is_err());
        assert!(score(&serde_json::json!({"points":[[0.0],[1.0,2.0]]})).is_err());
        let mut v = cluster_outlier();
        v["seed"] = serde_json::json!(0);
        assert!(score(&v).is_err());
        let mut v = cluster_outlier();
        v["subsample"] = serde_json::json!(9999);
        assert!(score(&v).is_err());
        assert!(handle_op("x", &serde_json::json!({})).is_err());
    }
}
