//! ref-rbf-surrogate (codon `rb`) — exact port of
//! remote-migrations/diogenes/ALGOS/rbf_surrogate.py
//! (batch6 lane S). ReadOnly, Proven.
use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
use organelle_manifest::{
    Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
    MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
};
use serde_json::Value;
use std::sync::Arc;

#[allow(dead_code)]
fn err(msg: impl Into<String>) -> OrganelleError {
    OrganelleError::new("rejected", msg)
}

/// Wave143: extended invisible set (variation selectors incl.
/// supplement, tag chars, Hangul fillers, grapheme joiner, braille
/// blank, ...) — the earlier set leaked these through error echoes
/// and identity checks; truncation is now marked with U+2026.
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
/// Wave143: name the actual JSON shape; missing vs null vs mistyped
/// were masked behind a generic "required".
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
fn field<'a>(input: &'a Value, key: &str) -> Result<&'a Value, OrganelleError> {
    input
        .get(key)
        .ok_or_else(|| err(format!("{key}: missing required field")))
}
#[allow(dead_code)]
fn f64_list(v: &Value, what: &str) -> Result<Vec<f64>, OrganelleError> {
    let a = v
        .as_array()
        .ok_or_else(|| err(format!("{what}: expected array, got {}", shape(v))))?;
    if a.len() > 100_000 {
        return Err(err("number array: <=100000 required"));
    }
    a.iter()
        .enumerate()
        .map(|(i, x)| {
            exact(x).filter(|f| f.is_finite()).ok_or_else(|| {
                err(format!(
                    "{what}[{i}]: expected finite exact number, got {}",
                    shape(x)
                ))
            })
        })
        .collect()
}
#[allow(dead_code)]
fn num(input: &Value, key: &str) -> Result<f64, OrganelleError> {
    let v = field(input, key)?;
    exact(v).filter(|f| f.is_finite()).ok_or_else(|| {
        err(format!(
            "{key}: expected finite number (integers <=2^53), got {}",
            shape(v)
        ))
    })
}
#[allow(dead_code)]
fn num_or(input: &Value, key: &str, default: f64) -> Result<f64, OrganelleError> {
    if input.get(key).is_none() {
        Ok(default)
    } else {
        num(input, key)
    }
}
#[allow(dead_code)]
fn point(v: &Value) -> Result<(f64, f64), OrganelleError> {
    let a = f64_list(v, "point")?;
    if a.len() != 2 {
        return Err(err("point must be [x, y]"));
    }
    Ok((a[0], a[1]))
}

#[allow(dead_code)]
fn matrix(v: &Value, what: &str) -> Result<Vec<Vec<f64>>, OrganelleError> {
    let arr = v
        .as_array()
        .ok_or_else(|| err(format!("{what}: expected array, got {}", shape(v))))?;
    // total-element cap from shape, before converting any element
    let total: usize = arr
        .iter()
        .map(|r| r.as_array().map(|a| a.len()).unwrap_or(0))
        .sum();
    if total > 100_000 {
        return Err(err("matrix: <=100000 elements required"));
    }
    arr.iter()
        .enumerate()
        .map(|(i, r)| f64_list(r, &format!("{what}[{i}]")))
        .collect()
}
#[allow(dead_code)]
fn str_list(v: &Value) -> Result<Vec<String>, OrganelleError> {
    v.as_array()
        .ok_or_else(|| err("string array required"))?
        .iter()
        .map(|x| {
            x.as_str()
                .map(String::from)
                .ok_or_else(|| err("string array required"))
        })
        .collect()
}
#[allow(dead_code)]
fn text_of(input: &Value, key: &str) -> Result<String, OrganelleError> {
    input[key]
        .as_str()
        .map(String::from)
        .ok_or_else(|| err(format!("{key} required (string)")))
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
fn check_fields(input: &Value, allowed: &[&str]) -> Result<(), OrganelleError> {
    let obj = input
        .as_object()
        .ok_or_else(|| err(format!("object input required, got {}", shape(input))))?;
    for k in obj.keys() {
        if !allowed.contains(&k.as_str()) {
            return Err(err(format!("unknown field {}", echo(k))));
        }
    }
    Ok(())
}
fn norm0(x: f64) -> f64 {
    if x == 0.0 {
        0.0
    } else {
        x
    }
}
fn gaussian(r: f64, eps: f64) -> f64 {
    (-((eps * r) * (eps * r))).exp()
}
/// Kernel between points (Wave108): euclidean overflow (diff inf for
/// opposite-extreme coordinates) rejected fits whose kernel is exactly
/// 0; fall back to log-distance in that case.
fn gaussian_between(a: &[f64], b: &[f64], eps: f64) -> Result<f64, OrganelleError> {
    if a.is_empty() || a.len() != b.len() {
        return Err(err("vectors must be non-empty with same dimension"));
    }
    match euclidean(a, b) {
        Ok(r) => Ok(gaussian(r, eps)),
        Err(_) => {
            let diffs: Vec<f64> = a.iter().zip(b).map(|(x, y)| 0.5 * x - 0.5 * y).collect();
            let m = diffs.iter().map(|d| d.abs()).fold(0.0, f64::max);
            if m == 0.0 {
                return Ok(1.0);
            }
            let sumsq: f64 = diffs.iter().map(|d| (d / m) * (d / m)).sum();
            // ln r where r = 2*m*sqrt(sumsq)
            let ln_eps_r = eps.ln() + std::f64::consts::LN_2 + m.ln() + 0.5 * sumsq.ln();
            if ln_eps_r > 3.31 {
                Ok(0.0)
            } else if ln_eps_r < -20.0 {
                Ok(1.0)
            } else {
                Ok((-(2.0 * ln_eps_r).exp()).exp())
            }
        }
    }
}
fn euclidean(a: &[f64], b: &[f64]) -> Result<f64, OrganelleError> {
    if a.is_empty() || a.len() != b.len() {
        return Err(err("vectors must be non-empty with same dimension"));
    }
    let diffs: Vec<f64> = a.iter().zip(b).map(|(x, y)| x - y).collect();
    if diffs.iter().any(|d| !d.is_finite()) {
        return Err(err("euclidean distance overflow"));
    }
    let m = diffs.iter().map(|d| d.abs()).fold(0.0, f64::max);
    if m == 0.0 {
        return Ok(0.0);
    }
    let d = m * diffs.iter().map(|x| (x / m) * (x / m)).sum::<f64>().sqrt();
    if !d.is_finite() {
        return Err(err("euclidean distance overflow"));
    }
    Ok(d)
}
fn solve_linear(a: &[Vec<f64>], b: &[f64]) -> Result<Vec<f64>, OrganelleError> {
    let n = b.len();
    if (n as u128).pow(3) > 10_000_000 {
        return Err(err("solve_linear: work cap exceeded"));
    }
    if n == 0 || a.len() != n || a.iter().any(|r| r.len() != n) {
        return Err(err(
            "solve_linear requires a non-empty square matrix matching b",
        ));
    }
    // Row equilibration (Wave108): the global-scale singularity test
    // rejected diag(1e308, 1e-308), perfectly conditioned after row
    // scaling; a zero row is singular outright.
    let mut m: Vec<Vec<f64>> = Vec::with_capacity(n);
    for (row, rhs) in a.iter().zip(b) {
        let row_scale = row.iter().map(|x| x.abs()).fold(0.0f64, f64::max);
        if row_scale == 0.0 {
            return Err(err("singular surrogate system"));
        }
        let mut r: Vec<f64> = row.iter().map(|x| x / row_scale).collect();
        r.push(rhs / row_scale);
        m.push(r);
    }
    let scale = 1.0;
    for col in 0..n {
        // Python max(range(col,n), key=abs): first maximum wins.
        let mut pivot = col;
        for r in col + 1..n {
            if m[r][col].abs() > m[pivot][col].abs() {
                pivot = r;
            }
        }
        // relative singularity: absolute 1e-12 rejected tiny well-conditioned
        // systems and passed huge relatively-singular ones
        if m[pivot][col].abs() < 1e-12 * scale {
            return Err(err("singular surrogate system"));
        }
        m.swap(col, pivot);
        let div = m[col][col];
        for v in m[col].iter_mut() {
            *v /= div;
        }
        for row in 0..n {
            if row == col {
                continue;
            }
            let factor = m[row][col];
            for j in 0..m[row].len() {
                let p = m[col][j];
                m[row][j] -= factor * p;
            }
        }
    }
    let x: Vec<f64> = m.iter().map(|row| norm0(*row.last().unwrap())).collect();
    if x.iter().any(|v| !v.is_finite()) {
        return Err(err("solve_linear: solution non-finite"));
    }
    Ok(x)
}
type Fit = (Vec<Vec<f64>>, Vec<f64>, f64);
fn fit(input: &Value) -> Result<Fit, OrganelleError> {
    // optionals validated before required points/values
    let eps = num_or(input, "epsilon", 1.0)?;
    let ridge = num_or(input, "ridge", 1e-9)?;
    if eps <= 0.0 {
        return Err(err("epsilon must be positive"));
    }
    if ridge < 0.0 {
        return Err(err("ridge must be non-negative"));
    }
    // Work caps decided from shape before building the O(n^2) kernel:
    // solve O(n^3) and kernel construction O(n^2*d) (Wave108: only n^3
    // was counted, so wide points blew past the cap).
    if let Some(pts) = input["points"].as_array() {
        let total_elems: u128 = pts
            .iter()
            .map(|r| r.as_array().map(|a| a.len() as u128).unwrap_or(0))
            .sum();
        if (pts.len() as u128).pow(3) > 10_000_000 || (pts.len() as u128) * total_elems > 10_000_000
        {
            return Err(err("fit: work cap exceeded"));
        }
    }
    let centers = matrix(field(input, "points")?, "points")?;
    let y = f64_list(field(input, "values")?, "values")?;
    if centers.is_empty()
        || centers.len() != y.len()
        || centers[0].is_empty()
        || centers.iter().any(|r| r.len() != centers[0].len())
    {
        return Err(err(
            "points must be non-empty rectangular and match values length",
        ));
    }
    let mut k = Vec::new();
    for (i, a) in centers.iter().enumerate() {
        let mut row = Vec::new();
        for (j, b) in centers.iter().enumerate() {
            row.push(gaussian_between(a, b, eps)? + if i == j { ridge } else { 0.0 });
        }
        k.push(row);
    }
    Ok((centers.clone(), solve_linear(&k, &y)?, eps))
}
fn predict(centers: &[Vec<f64>], w: &[f64], eps: f64, x: &[f64]) -> Result<f64, OrganelleError> {
    // Wave143: plain accumulation overflowed on cancelling huge
    // weights although the prediction itself is finite; scale by
    // the largest term first (genuine overflow still surfaces).
    let mut terms = Vec::with_capacity(w.len());
    for (wi, c) in w.iter().zip(centers) {
        terms.push(wi * gaussian_between(x, c, eps)?);
    }
    let scale = terms.iter().map(|t| t.abs()).fold(0.0f64, f64::max);
    if scale == 0.0 || !scale.is_finite() {
        return Ok(terms.iter().sum());
    }
    Ok(scale * terms.iter().map(|t| t / scale).sum::<f64>())
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "gaussian" => {
            check_fields(input, &["r", "epsilon"])?;
            let eps = num_or(input, "epsilon", 1.0)?;
            let r = num(input, "r")?;
            if r < 0.0 {
                return Err(err("r must be non-negative"));
            }
            if eps <= 0.0 {
                return Err(err("epsilon must be positive"));
            }
            Ok(serde_json::json!({"value": gaussian(r, eps)}))
        }
        "euclidean" => {
            check_fields(input, &["a", "b"])?;
            Ok(serde_json::json!({"distance":
            euclidean(&f64_list(field(input, "a")?, "a")?, &f64_list(field(input, "b")?, "b")?)?}))
        }
        "solve_linear" => {
            check_fields(input, &["a", "b"])?;
            Ok(serde_json::json!({"x":
            solve_linear(&matrix(field(input, "a")?, "a")?, &f64_list(field(input, "b")?, "b")?)?}))
        }
        "fit_predict" => {
            check_fields(input, &["points", "values", "queries", "epsilon", "ridge"])?;
            let (centers, w, eps) = fit(input)?;
            let queries = matrix(field(input, "queries")?, "queries")?;
            if queries.is_empty() {
                return Err(err("queries required"));
            }
            if (queries.len() as u128) * (centers.len() as u128) * (centers[0].len() as u128)
                > 10_000_000
            {
                return Err(err("fit_predict: work cap exceeded"));
            }
            let mut preds = Vec::new();
            for q in queries {
                let p = predict(&centers, &w, eps, &q)?;
                if !p.is_finite() {
                    return Err(err("prediction non-finite"));
                }
                preds.push(norm0(p));
            }
            Ok(serde_json::json!({"weights": w, "epsilon": eps,
                "predictions": preds}))
        }
        "grid_search" => {
            check_fields(
                input,
                &[
                    "points",
                    "values",
                    "candidates",
                    "epsilon",
                    "ridge",
                    "minimize",
                ],
            )?;
            let minimize = match input.get("minimize") {
                None => true,
                Some(v) => v
                    .as_bool()
                    .ok_or_else(|| err(format!("minimize: expected boolean, got {}", shape(v))))?,
            };
            let (centers, w, eps) = fit(input)?;
            let cands = matrix(field(input, "candidates")?, "candidates")?;
            if cands.is_empty() {
                return Err(err("candidates required"));
            }
            if (cands.len() as u128) * (centers.len() as u128) * (centers[0].len() as u128)
                > 10_000_000
            {
                return Err(err("grid_search: work cap exceeded"));
            }
            let mut best: Option<(Vec<f64>, f64)> = None;
            for c in cands {
                let s = predict(&centers, &w, eps, &c)?;
                if !s.is_finite() {
                    return Err(err("prediction non-finite"));
                }
                let s = norm0(s);
                // Python min/max: first extremum wins ties.
                let better = match &best {
                    None => true,
                    Some((_, bs)) => {
                        if minimize {
                            s < *bs
                        } else {
                            s > *bs
                        }
                    }
                };
                if better {
                    best = Some((c, s));
                }
            }
            let (point, value) = best.unwrap();
            let point: Vec<f64> = point.iter().map(|v| norm0(*v)).collect();
            Ok(serde_json::json!({"point": point, "value": value, "weights": w}))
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
        name: "rbf-surrogate".to_string(),
        codon: "rb".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference RBF surrogate organelle (ALGOS rbf_surrogate.py port)".to_string(),
        contracts: vec![
            Contract {
                op: "gaussian".to_string(),
                description: "Gaussian kernel; epsilon > 0 exclusive, r >= 0, integers within 2^53".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["r"],"properties":{"r":{"type":"number","minimum":0},"epsilon":{"type":"number","minimum":0,"default":1.0}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "euclidean".to_string(),
                description: "Euclidean distance; equal non-empty dimensions, integers within 2^53".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["a","b"],"properties":{"a":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"number"}},"b":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"number"}}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "solve_linear".to_string(),
                description: "Gauss-Jordan with partial pivot; square rectangular matrix matching b, integers within 2^53".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["a","b"],"properties":{"a":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"array","minItems":1,"items":{"type":"number"}}},"b":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"number"}}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "fit_predict".to_string(),
                description: "Fit surrogate, predict points (composition); epsilon > 0 exclusive, ridge >= 0, points rectangular matching values, queries non-empty, 10000000 fit work cap, integers within 2^53".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["points","values","queries"],"properties":{"points":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"array","minItems":1,"items":{"type":"number"}}},"values":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"number"}},"queries":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"array","minItems":1,"items":{"type":"number"}}},"epsilon":{"type":"number","minimum":0,"default":1.0},"ridge":{"type":"number","minimum":0,"default":1e-9}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "grid_search".to_string(),
                description: "Best candidate by surrogate prediction; epsilon > 0 exclusive, ridge >= 0, candidates non-empty, minimize default true, 10000000 fit work cap, integers within 2^53".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["points","values","candidates"],"properties":{"points":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"array","minItems":1,"items":{"type":"number"}}},"values":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"number"}},"candidates":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"array","minItems":1,"items":{"type":"number"}}},"epsilon":{"type":"number","minimum":0,"default":1.0},"ridge":{"type":"number","minimum":0,"default":1e-9},"minimize":{"type":"boolean","default":true}}}),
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
        _ctx: &CallContext,
        _host: &dyn HostRef,
        op: &str,
        input: Value,
    ) -> Result<Value, OrganelleError> {
        handle_op(op, &input)
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn manifest_validates() {
        let m = serde_json::to_value(super::manifest()).unwrap();
        assert!(organelle_manifest::validate_manifest_json(&m).is_ok());
    }
}
