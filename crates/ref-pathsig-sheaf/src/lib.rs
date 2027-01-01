//! ref-pathsig-sheaf (codon `pz`) — exact port of
//! remote-migrations/diogenes/ALGOS/pathsig_sheaf_restriction.py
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

/// Wave144: extended invisible set (variation selectors incl.
/// supplement, tag chars, Hangul fillers, grapheme joiner, braille
/// blank, ...) — the earlier set leaked these through error echoes
/// and identity checks; truncation is marked with U+2026.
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
/// Wave144: name the actual JSON shape; missing vs null vs mistyped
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
fn check_fields(input: &Value, allowed: &[&str]) -> Result<(), OrganelleError> {
    let obj = input
        .as_object()
        .ok_or_else(|| err(format!("input must be an object, got {}", shape(input))))?;
    for k in obj.keys() {
        if !allowed.contains(&k.as_str()) {
            return Err(err(format!("unknown field {}", echo(k))));
        }
    }
    Ok(())
}

fn exact(v: &Value) -> Option<f64> {
    // Integer magnitude compared before f64 conversion: integers beyond
    // 2^53 would silently round through as_f64.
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

fn scaled_dot(a: &[f64], b: &[f64]) -> f64 {
    // Wave114: input-order summation lost small genuine terms between
    // large cancelling ones (1e16 + 100x1 - 1e16 gave 0); Neumaier
    // compensated summation. Scaled fallback when terms overflow to
    // inf + -inf although the dot itself is finite.
    let mut direct = 0.0f64;
    let mut comp = 0.0f64;
    for (x, y) in a.iter().zip(b) {
        let term = x * y;
        let t = direct + term;
        if direct.abs() >= term.abs() {
            comp += (direct - t) + term;
        } else {
            comp += (term - t) + direct;
        }
        direct = t;
    }
    let direct = direct + comp;
    if direct.is_finite() {
        return direct;
    }
    let ma = a.iter().fold(0.0f64, |m, x| m.max(x.abs()));
    let mb = b.iter().fold(0.0f64, |m, x| m.max(x.abs()));
    if ma == 0.0 || mb == 0.0 {
        return 0.0;
    }
    let scaled: f64 = a.iter().zip(b).map(|(x, y)| (x / ma) * (y / mb)).sum();
    (scaled * ma) * mb
}
fn true_level2(path: &[Vec<f64>]) -> Vec<Vec<f64>> {
    let d = path.first().map(|r| r.len()).unwrap_or(0);
    let mut s2 = vec![vec![0.0; d]; d];
    for t in 1..path.len() {
        for i in 0..d {
            for j in 0..d {
                s2[i][j] += (path[t - 1][i] - path[0][i]) * (path[t][j] - path[t - 1][j]);
            }
        }
    }
    s2
}
fn scaled_level2(path: &[Vec<f64>]) -> (Vec<Vec<f64>>, Vec<Vec<f64>>) {
    // Signature is degree-2 homogeneous: rescale path, scale back
    // entrywise so a zero entry stays zero (0 * inf would be NaN).
    let m = path.iter().flatten().fold(0.0f64, |a, x| a.max(x.abs()));
    if m == 0.0 {
        let d = path.first().map(|r| r.len()).unwrap_or(0);
        return (vec![vec![0.0; d]; d], vec![vec![0.0; d]; d]);
    }
    let scaled: Vec<Vec<f64>> = path
        .iter()
        .map(|r| r.iter().map(|x| x / m).collect())
        .collect();
    let back = |mat: Vec<Vec<f64>>| -> Vec<Vec<f64>> {
        mat.into_iter()
            .map(|r| r.into_iter().map(|e| (e * m) * m).collect())
            .collect()
    };
    (back(signature(&scaled).1), back(true_level2(&scaled)))
}
fn nz(x: f64) -> f64 {
    if x == 0.0 {
        0.0
    } else {
        x
    }
}

fn finite_vec(v: &[f64], what: &str) -> Result<(), OrganelleError> {
    if v.iter().any(|x| !x.is_finite()) {
        return Err(err(format!("{what} not finite")));
    }
    Ok(())
}
fn finite_mat(m: &[Vec<f64>], what: &str) -> Result<(), OrganelleError> {
    for r in m {
        finite_vec(r, what)?;
    }
    Ok(())
}
fn nz_vec(v: &[f64]) -> Vec<f64> {
    v.iter().map(|x| nz(*x)).collect()
}
fn nz_mat(m: &[Vec<f64>]) -> Vec<Vec<f64>> {
    m.iter().map(|r| nz_vec(r)).collect()
}

#[allow(dead_code)]
fn f64_list(v: &Value) -> Result<Vec<f64>, OrganelleError> {
    f64_list_named(v, "value")
}
fn f64_list_named(v: &Value, name: &str) -> Result<Vec<f64>, OrganelleError> {
    let a = v
        .as_array()
        .ok_or_else(|| err(format!("{name} must be an array, got {}", shape(v))))?;
    if a.len() > 100_000 {
        return Err(err(format!("{name} exceeds 100000 entries")));
    }
    a.iter()
        .enumerate()
        .map(|(i, x)| {
            exact(x).filter(|f| f.is_finite()).ok_or_else(|| {
                err(format!(
                    "{name}[{i}] must be a finite number within 2^53, got {}",
                    shape(x)
                ))
            })
        })
        .collect()
}
#[allow(dead_code)]
fn num(input: &Value, key: &str) -> Result<f64, OrganelleError> {
    exact(&input[key])
        .filter(|f| f.is_finite())
        .ok_or_else(|| err(format!("{key} required (finite number)")))
}
#[allow(dead_code)]
fn num_or(input: &Value, key: &str, default: f64) -> Result<f64, OrganelleError> {
    match input.get(key) {
        None => Ok(default),
        Some(v) => exact(v).filter(|f| f.is_finite()).ok_or_else(|| {
            err(format!(
                "{key} must be a finite number within 2^53, got {}",
                shape(v)
            ))
        }),
    }
}
#[allow(dead_code)]
fn point(v: &Value) -> Result<(f64, f64), OrganelleError> {
    let a = f64_list(v)?;
    if a.len() != 2 {
        return Err(err("point must be [x, y]"));
    }
    Ok((a[0], a[1]))
}

#[allow(dead_code)]
fn matrix(v: &Value) -> Result<Vec<Vec<f64>>, OrganelleError> {
    matrix_named(v, "matrix")
}
fn matrix_named(v: &Value, name: &str) -> Result<Vec<Vec<f64>>, OrganelleError> {
    let raw = v
        .as_array()
        .ok_or_else(|| err(format!("{name} must be an array, got {}", shape(v))))?;
    // Borrowed shape cap before converting any entry.
    if raw.len() > 100_000
        || raw
            .iter()
            .map(|r| r.as_array().map_or(0, |a| a.len()))
            .sum::<usize>()
            > 100_000
    {
        return Err(err("matrix exceeds 100000 elements"));
    }
    raw.iter()
        .enumerate()
        .map(|(ri, row)| f64_list_named(row, &format!("{name}[{ri}]")))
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

fn rectangular(m: &[Vec<f64>], what: &str) -> Result<(), OrganelleError> {
    if let Some(first) = m.first() {
        if m.iter().any(|r| r.len() != first.len()) {
            return Err(err(format!("{what} rows must all have the same length")));
        }
    }
    Ok(())
}
fn lead_lag(path: &[Vec<f64>]) -> Vec<Vec<f64>> {
    let mut out = Vec::new();
    for t in 0..path.len().saturating_sub(1) {
        out.push([path[t].clone(), path[t].clone()].concat());
        out.push([path[t + 1].clone(), path[t].clone()].concat());
    }
    if let Some(last) = path.last() {
        out.push([last.clone(), last.clone()].concat());
    }
    out
}
fn signature(path: &[Vec<f64>]) -> (Vec<f64>, Vec<Vec<f64>>) {
    // Source: accumulators[1] += (path[t-1]-path[0]) * increments[t-1]
    // elementwise (d,), broadcast-added to (d,d) rows. Ported exactly.
    let d = path.first().map(|r| r.len()).unwrap_or(0);
    // Wave144: level1 accumulated increments, losing cancelling
    // terms ([0,1e16,1,0] gave -1); it telescopes to last-first.
    let level1: Vec<f64> = match (path.first(), path.last()) {
        (Some(a), Some(b)) => b.iter().zip(a).map(|(x, y)| x - y).collect(),
        _ => vec![],
    };
    let mut level2 = vec![vec![0.0; d]; d];
    for t in 1..path.len() {
        let dx: Vec<f64> = path[t]
            .iter()
            .zip(&path[t - 1])
            .map(|(a, b)| a - b)
            .collect();
        let row: Vec<f64> = (0..d)
            .map(|i| (path[t - 1][i] - path[0][i]) * dx[i])
            .collect();
        for r in level2.iter_mut() {
            for i in 0..d {
                r[i] += row[i];
            }
        }
    }
    (level1, level2)
}
fn energy(xi: &[f64], m: &[Vec<f64>], beta: f64) -> f64 {
    let scores: Vec<f64> = m.iter().map(|row| beta * scaled_dot(row, xi)).collect();
    let mx = scores.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
    let lse = mx + scores.iter().map(|s| (s - mx).exp()).sum::<f64>().ln();
    // Wave144: 0.5*||xi||^2 overflowed via x*x although finite
    // (xi=[1e154,1e154] -> ~1e308); max-scaled norm.
    let m = xi.iter().fold(0.0f64, |a, x| a.max(x.abs()));
    let norm = if m == 0.0 {
        0.0
    } else {
        ((0.5 * xi.iter().map(|x| (x / m) * (x / m)).sum::<f64>()) * m) * m
    };
    -lse / beta + norm
}
fn check_path(path: &[Vec<f64>]) -> Result<usize, OrganelleError> {
    // Empty path is preserved semantics (wave9 lead_lag_exact);
    // zero-dimension rows are vacuous and rejected.
    let d = path.first().map(|r| r.len()).unwrap_or(0);
    if !path.is_empty() && d == 0 {
        return Err(err("path rows must be non-empty"));
    }
    if path.len().saturating_mul(d).saturating_mul(d) > 10_000_000 {
        return Err(err("path signature work exceeds cap"));
    }
    Ok(d)
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    let allowed: &[&str] = match op {
        "energy" => &["xi", "M", "beta"],
        "lead_lag" => &["path"],
        "signature" => &["path"],
        "hybrid_update" => &["section", "M", "path", "beta"],
        "update_restriction" => &["src_map", "dst_map", "section", "path"],
        "validate_restriction" => &["node_dims", "edge", "src_map", "dst_map"],
        _ => {
            return Err(OrganelleError::new(
                "not_found",
                format!("unknown op {}", echo(op)),
            ))
        }
    };
    check_fields(input, allowed)?;
    match op {
        "energy" => {
            let beta = num_or(input, "beta", 1.0)?;
            if beta <= 0.0 {
                return Err(err("beta must be > 0"));
            }
            let xi = f64_list_named(field(input, "xi")?, "xi")?;
            if xi.is_empty() {
                return Err(err("xi must be non-empty"));
            }
            let m = matrix_named(field(input, "M")?, "M")?;
            rectangular(&m, "M")?;
            if m.is_empty() || m.iter().any(|r| r.len() != xi.len()) {
                return Err(err("M rows must match xi length and be non-empty"));
            }
            let scores: Vec<f64> = m.iter().map(|row| beta * scaled_dot(row, &xi)).collect();
            finite_vec(&scores, "scores")?;
            let mx = scores.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
            let exps: Vec<f64> = scores.iter().map(|s| (s - mx).exp()).collect();
            let sum: f64 = exps.iter().sum();
            let e = energy(&xi, &m, beta);
            let lse = mx + sum.ln();
            let softmax: Vec<f64> = exps.iter().map(|e| nz(e / sum)).collect();
            if !e.is_finite() || !lse.is_finite() {
                return Err(err("energy/lse not finite"));
            }
            finite_vec(&softmax, "softmax")?;
            Ok(serde_json::json!({"energy": nz(e),
                "softmax": softmax,
                "lse": nz(lse) }))
        }
        "lead_lag" => {
            let path = matrix_named(field(input, "path")?, "path")?;
            rectangular(&path, "path")?;
            check_path(&path)?;
            Ok(serde_json::json!({"path": nz_mat(&lead_lag(&path))}))
        }
        "signature" => {
            let path = matrix_named(field(input, "path")?, "path")?;
            rectangular(&path, "path")?;
            check_path(&path)?;
            let (l1, mut l2) = signature(&path);
            let level1_direct: Vec<f64> = match (path.first(), path.last()) {
                (Some(a), Some(b)) => b.iter().zip(a).map(|(x, y)| x - y).collect(),
                _ => vec![],
            };
            // signature_level2: running.T @ increments (true matrix form)
            let mut s2 = true_level2(&path);
            if l2.iter().flatten().any(|x| !x.is_finite())
                || s2.iter().flatten().any(|x| !x.is_finite())
            {
                (l2, s2) = scaled_level2(&path);
            }
            finite_vec(&l1, "level1")?;
            finite_mat(&l2, "level2")?;
            finite_vec(&level1_direct, "signature_level1")?;
            finite_mat(&s2, "signature_level2")?;
            Ok(
                serde_json::json!({"level1": nz_vec(&l1), "level2": nz_mat(&l2),
                "signature_level1": nz_vec(&level1_direct),
                "signature_level2": nz_mat(&s2) }),
            )
        }
        "hybrid_update" => {
            let beta = num_or(input, "beta", 1.0)?;
            if beta <= 0.0 {
                return Err(err("beta must be > 0"));
            }
            let section = f64_list_named(field(input, "section")?, "section")?;
            if section.is_empty() {
                return Err(err("section must be non-empty"));
            }
            let m = matrix_named(field(input, "M")?, "M")?;
            rectangular(&m, "M")?;
            if m.is_empty() || m.iter().any(|r| r.len() != section.len()) {
                return Err(err("M rows must match section length and be non-empty"));
            }
            let e = energy(&section, &m, beta);
            if !e.is_finite() {
                return Err(err("energy not finite"));
            }
            let path = matrix_named(field(input, "path")?, "path")?;
            rectangular(&path, "path")?;
            check_path(&path)?;
            let transformed = lead_lag(&path);
            let (sig0, _sig1) = signature(&transformed);
            // sig0 length is 2*path_dim; a mismatch silently truncated
            // the dot product via zip.
            if sig0.len() != section.len() {
                return Err(err("section length must equal 2 * path dimension"));
            }
            finite_vec(&sig0, "signature")?;
            let dot: f64 = scaled_dot(&sig0, &section);
            let updated: Vec<f64> = section.iter().map(|x| nz(x + dot * e)).collect();
            finite_vec(&updated, "section")?;
            Ok(serde_json::json!({"energy": nz(e),
                "section": updated }))
        }
        "update_restriction" => {
            let src = matrix_named(field(input, "src_map")?, "src_map")?;
            let dst = matrix_named(field(input, "dst_map")?, "dst_map")?;
            let section = f64_list_named(field(input, "section")?, "section")?;
            rectangular(&src, "src_map")?;
            rectangular(&dst, "dst_map")?;
            let path = matrix_named(field(input, "path")?, "path")?;
            rectangular(&path, "path")?;
            check_path(&path)?;
            // Wave114: check_path counted len*d*d; the transformed
            // dimension is 2d, so one 3000-dim point allocated a
            // 36M-entry level2 before shape validation.
            let d = path.first().map_or(0, |r| r.len());
            if path
                .len()
                .max(1)
                .saturating_mul(2 * d)
                .saturating_mul(2 * d)
                > 10_000_000
            {
                return Err(err("transformed signature work exceeds cap"));
            }
            let transformed = lead_lag(&path);
            let (sig0, mut sig1) = signature(&transformed);
            if sig1.iter().flatten().any(|x| !x.is_finite()) {
                sig1 = scaled_level2(&transformed).0;
            }
            finite_vec(&sig0, "signature")?;
            finite_mat(&sig1, "signature")?;
            let flat1: Vec<f64> = sig1.iter().flatten().cloned().collect();
            // np.outer(sig, section): rows = sig entries, cols = section;
            // addition broadcasts against map shape in source only when
            // shapes match; require exact shape here.
            let add_outer =
                |map: &[Vec<f64>], v: &[f64]| -> Result<Vec<Vec<f64>>, OrganelleError> {
                    if map.len() != v.len() || map.iter().any(|r| r.len() != section.len()) {
                        return Err(err("outer update shape must match map shape"));
                    }
                    // Wave114: vi*q overflowed although x + vi*q is
                    // finite after cancellation; halving fallback.
                    let add_mul = |x: f64, vi: f64, q: f64| -> f64 {
                        let p = vi * q;
                        if p.is_finite() {
                            x + p
                        } else {
                            (x / 2.0 + (vi / 2.0) * q) * 2.0
                        }
                    };
                    Ok(map
                        .iter()
                        .zip(v)
                        .map(|(row, vi)| {
                            row.iter()
                                .zip(&section)
                                .map(|(x, q)| add_mul(*x, *vi, *q))
                                .collect()
                        })
                        .collect())
                };
            let new_src = add_outer(&src, &sig0)?;
            let new_dst = add_outer(&dst, &flat1)?;
            finite_mat(&new_src, "src_map")?;
            finite_mat(&new_dst, "dst_map")?;
            Ok(serde_json::json!({"src_map": nz_mat(&new_src),
                                  "dst_map": nz_mat(&new_dst)}))
        }
        "validate_restriction" => {
            if input["node_dims"]
                .as_array()
                .map(|a| a.len() > 100_000)
                .unwrap_or(false)
            {
                return Err(err("node_dims exceeds 100000 entries"));
            }
            let dims: Vec<i64> = field(input, "node_dims")?
                .as_array()
                .ok_or_else(|| {
                    err(format!(
                        "node_dims must be an array, got {}",
                        shape(&input["node_dims"])
                    ))
                })?
                .iter()
                .enumerate()
                .map(|(i, v)| {
                    v.as_i64().filter(|d| *d >= 0).ok_or_else(|| {
                        err(format!(
                            "node_dims[{i}] must be an integer >= 0 within 2^53, got {}",
                            shape(v)
                        ))
                    })
                })
                .collect::<Result<_, _>>()?;
            let edge = field(input, "edge")?.as_array().ok_or_else(|| {
                err(format!(
                    "edge must be an array, got {}",
                    shape(&input["edge"])
                ))
            })?;
            if edge.len() != 2 {
                return Err(err("edge must be [u, v]"));
            }
            let idx = |pos: usize, x: &Value| -> Result<usize, OrganelleError> {
                let i = x.as_i64().filter(|i| *i >= 0).ok_or_else(|| {
                    err(format!(
                        "edge[{pos}] must be an integer >= 0 within 2^53, got {}",
                        shape(x)
                    ))
                })? as usize;
                if i >= dims.len() {
                    return Err(err("edge endpoint out of range"));
                }
                Ok(i)
            };
            let (u, v) = (idx(0, &edge[0])?, idx(1, &edge[1])?);
            let src = matrix_named(field(input, "src_map")?, "src_map")?;
            let dst = matrix_named(field(input, "dst_map")?, "dst_map")?;
            rectangular(&src, "src_map")?;
            rectangular(&dst, "dst_map")?;
            if src.first().map_or(0, |r| r.len() as i64) != dims[u] {
                return Err(err("src_map column dimension must match dim(node u)"));
            }
            if dst.first().map_or(0, |r| r.len() as i64) != dims[v] {
                return Err(err("dst_map column dimension must match dim(node v)"));
            }
            if src.len() != dst.len() {
                return Err(err("src_map and dst_map must have the same row dimension"));
            }
            Ok(serde_json::json!({"valid": true}))
        }
        _ => unreachable!(),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "pathsig-sheaf".to_string(),
        codon: "pz".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference pathsig sheaf organelle (ALGOS pathsig_sheaf_restriction.py port)"
            .to_string(),
        contracts: vec![
            Contract {
                op: "energy".to_string(),
                description: "Dense-associative energy; beta > 0 exclusive, rectangular M/path, M rows match xi length, integers within 2^53".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["xi","M"],"properties":{"xi":{"type":"array","maxItems":100000,"items":{"type":"number"}},"M":{"type":"array","maxItems":100000,"items":{"type":"array","maxItems":100000,"items":{"type":"number"}}},"beta":{"type":"number","minimum":0,"default":1}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "lead_lag".to_string(),
                description: "Lead-lag transform; rectangular M/path, integers within 2^53".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["path"],"properties":{"path":{"type":"array","maxItems":100000,"items":{"type":"array","maxItems":100000,"items":{"type":"number"}}}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "signature".to_string(),
                description: "Level1/level2 signature (source broadcast semantics); rectangular M/path, 10000000 signature work, integers within 2^53".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["path"],"properties":{"path":{"type":"array","maxItems":100000,"items":{"type":"array","maxItems":100000,"items":{"type":"number"}}}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "hybrid_update".to_string(),
                description: "Hybrid section update; beta > 0 exclusive, section length must equal 2 * path dimension, rectangular M/path".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["section","M","path"],"properties":{"section":{"type":"array","maxItems":100000,"items":{"type":"number"}},"M":{"type":"array","maxItems":100000,"items":{"type":"array","maxItems":100000,"items":{"type":"number"}}},"path":{"type":"array","maxItems":100000,"items":{"type":"array","maxItems":100000,"items":{"type":"number"}}},"beta":{"type":"number","minimum":0,"default":1}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "update_restriction".to_string(),
                description: "Restriction map update; rectangular M/path, 10000000 signature work".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["src_map","dst_map","section","path"],"properties":{"src_map":{"type":"array","maxItems":100000,"items":{"type":"array","maxItems":100000,"items":{"type":"number"}}},"dst_map":{"type":"array","maxItems":100000,"items":{"type":"array","maxItems":100000,"items":{"type":"number"}}},"section":{"type":"array","maxItems":100000,"items":{"type":"number"}},"path":{"type":"array","maxItems":100000,"items":{"type":"array","maxItems":100000,"items":{"type":"number"}}}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "validate_restriction".to_string(),
                description: "Restriction dimension validation; edge endpoints in range, src_map/dst_map same row dimension, integers within 2^53".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["node_dims","edge","src_map","dst_map"],"properties":{"node_dims":{"type":"array","maxItems":100000,"items":{"type":"integer","minimum":0}},"edge":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"integer","minimum":0}},"src_map":{"type":"array","maxItems":100000,"items":{"type":"array","maxItems":100000,"items":{"type":"number"}}},"dst_map":{"type":"array","maxItems":100000,"items":{"type":"array","maxItems":100000,"items":{"type":"number"}}}}}),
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
