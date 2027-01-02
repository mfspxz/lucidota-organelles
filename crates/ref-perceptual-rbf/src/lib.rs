//! ref-perceptual-rbf (codon `pb`) — exact port of
//! remote-migrations/diogenes/ALGOS/perceptual_rbf_kernel.py
//! (batch7 lane X). ReadOnly, Proven.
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

/// Wave150: extended invisible set (variation selectors incl.
/// supplement, tag chars, Hangul fillers, grapheme joiner, braille
/// blank, ...) leaked through error echoes / identity checks;
/// truncation is marked with U+2026.
fn is_invisible(c: char) -> bool {
    c.is_control()
        || matches!(c,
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
        .map(|c| if is_invisible(c) { '?' } else { c })
        .collect();
    if s.chars().count() > 64 {
        out.push('\u{2026}');
    }
    out
}
/// Wave150: name the actual JSON shape; missing vs null vs mistyped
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
fn exact_f64(v: &Value) -> Option<f64> {
    // Integers beyond 2^53 round silently through as_f64; compare magnitude first.
    if let Some(u) = v.as_u64() {
        if u > 9_007_199_254_740_992 {
            return None;
        }
    }
    if let Some(i) = v.as_i64() {
        if i < -9_007_199_254_740_992 {
            return None;
        }
    }
    v.as_f64().filter(|f| f.is_finite())
}
fn f64_list(v: &Value) -> Result<Vec<f64>, OrganelleError> {
    f64_list_named(v, "value")
}
fn f64_list_named(v: &Value, name: &str) -> Result<Vec<f64>, OrganelleError> {
    v.as_array()
        .ok_or_else(|| err(format!("{name} must be an array, got {}", shape(v))))?
        .iter()
        .enumerate()
        .map(|(i, x)| {
            exact_f64(x).ok_or_else(|| {
                err(format!(
                    "{name}[{i}] must be a finite number (integers within 2^53), got {}",
                    shape(x)
                ))
            })
        })
        .collect()
}
#[allow(dead_code)]
fn num(input: &Value, key: &str) -> Result<f64, OrganelleError> {
    let v = field(input, key)?;
    exact_f64(v).ok_or_else(|| {
        err(format!(
            "{key} must be a finite number (integers within 2^53), got {}",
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
    v.as_array()
        .ok_or_else(|| {
            err(format!(
                "{name} must be an array of number arrays, got {}",
                shape(v)
            ))
        })?
        .iter()
        .enumerate()
        .map(|(i, row)| f64_list_named(row, &format!("{name}[{i}]")))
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
    let v = field(input, key)?;
    v.as_str()
        .map(String::from)
        .ok_or_else(|| err(format!("{key} must be a string, got {}", shape(v))))
}
#[allow(dead_code)]
fn matvec(w: &[Vec<f64>], x: &[f64]) -> Vec<f64> {
    w.iter()
        .map(|row| row.iter().zip(x).map(|(a, b)| a * b).sum())
        .collect()
}
#[allow(dead_code)]
fn matmul(a: &[Vec<f64>], b: &[Vec<f64>]) -> Vec<Vec<f64>> {
    a.iter()
        .map(|row| {
            let mut out = vec![0.0; b.first().map_or(0, |r| r.len())];
            for (x, brow) in row.iter().zip(b) {
                for (o, bv) in out.iter_mut().zip(brow) {
                    *o += x * bv;
                }
            }
            out
        })
        .collect()
}
#[allow(dead_code)]
fn transpose(a: &[Vec<f64>]) -> Vec<Vec<f64>> {
    (0..a.first().map_or(0, |r| r.len()))
        .map(|j| a.iter().map(|row| row[j]).collect())
        .collect()
}
#[allow(dead_code)]
fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}
#[allow(dead_code)]
fn norm(a: &[f64]) -> f64 {
    dot(a, a).sqrt()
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
fn param(input: &Value, key: &str, default: f64) -> Result<f64, OrganelleError> {
    let v = num_or(input, key, default)?;
    if v < 0.0 {
        return Err(err(format!("{key} must be >= 0")));
    }
    Ok(v)
}
fn opt_int(
    input: &Value,
    key: &str,
    default: i64,
    lo: i64,
    hi: i64,
) -> Result<i64, OrganelleError> {
    match input.get(key) {
        None => Ok(default),
        Some(v) => v.as_i64().filter(|n| (lo..=hi).contains(n)).ok_or_else(|| {
            err(format!(
                "{key} must be an integer in [{lo}, {hi}], got {}",
                shape(v)
            ))
        }),
    }
}
fn canonical_identity(s: &str) -> bool {
    // Bidi/invisible lookalikes passed controls-only identity checks.
    !s.trim().is_empty()
        && s.trim() == s
        && s.chars().count() <= 4096
        && !s.chars().any(is_invisible)
}
fn signal_scores(
    size: i64,
    status: Option<i64>,
    mime: &str,
    keyword_hits: i64,
    structural_links: i64,
) -> (f64, f64) {
    let size_bonus = ((size as f64).ln_1p() / 60.0).min(0.22);
    let status_bonus = match status {
        Some(s) if s != 0 && (200..300).contains(&s) => 0.18,
        _ => -0.1,
    };
    let mime_l = mime.to_lowercase();
    let mime_bonus = if ["html", "json", "text", "xml"]
        .iter()
        .any(|x| mime_l.contains(x))
    {
        0.12
    } else {
        0.02
    };
    let keyword_bonus = (keyword_hits as f64 * 0.05).min(0.2);
    let structure_bonus = (structural_links as f64 * 0.01).min(0.16);
    let signal = (0.2 + status_bonus + mime_bonus + size_bonus + keyword_bonus + structure_bonus)
        .clamp(0.0, 1.0);
    let noise = (0.58 - keyword_bonus - structure_bonus + if size < 64 { 0.12 } else { 0.0 })
        .clamp(0.0, 1.0);
    (signal, noise)
}
fn phash(values: &[f64]) -> u128 {
    if values.is_empty() {
        return 0;
    }
    let scale = values.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    let avg = if scale == 0.0 {
        0.0
    } else {
        scale * (values.iter().map(|v| v / scale).sum::<f64>() / values.len() as f64)
    };
    let mut bits: u128 = 0;
    for v in values.iter().take(64) {
        bits = (bits << 1) | u128::from(*v >= avg);
    }
    bits
}
fn euclidean_raw(a: &[f64], b: &[f64]) -> Result<f64, OrganelleError> {
    if a.len() != b.len() || a.is_empty() {
        return Err(err("vectors must have same non-zero dimension"));
    }
    if a.len() > 100_000 {
        return Err(err("vector dimension exceeds 100000"));
    }
    let scale = a.iter().chain(b).fold(0.0f64, |m, v| m.max(v.abs()));
    if scale == 0.0 {
        return Ok(0.0);
    }
    Ok(scale
        * a.iter()
            .zip(b)
            .map(|(x, y)| {
                let d = x / scale - y / scale;
                d * d
            })
            .sum::<f64>()
            .sqrt())
}
fn euclidean(a: &[f64], b: &[f64]) -> Result<f64, OrganelleError> {
    let d = euclidean_raw(a, b)?;
    if !d.is_finite() {
        return Err(err("distance overflow"));
    }
    Ok(d)
}
fn rbf_exponent(ee: f64, eu: f64, eh: f64, ham: f64) -> f64 {
    // (sqrt(ee)*eu)^2: ee*eu underflows for subnormal ee at huge eu
    // although the true exponent is enormous (kernel must be 0).
    let t = ee.sqrt() * eu;
    -(t * t) - eh * ham * ham
}
fn kernel(
    xs: &[Vec<f64>],
    hs: &[u128],
    ee: f64,
    eh: f64,
    bits: f64,
) -> Result<Vec<Vec<f64>>, OrganelleError> {
    if xs.is_empty() || xs.len() != hs.len() {
        return Err(err("xs and hs must be non-empty and of equal length"));
    }
    if xs.len() > 512 {
        return Err(err("kernel size exceeds 512"));
    }
    if xs.iter().any(|r| r.is_empty() || r.len() != xs[0].len()) {
        return Err(err("xs rows must have uniform non-zero dimension"));
    }
    xs.iter()
        .enumerate()
        .map(|(i, xi)| {
            xs.iter()
                .enumerate()
                .map(|(j, xj)| {
                    let eu = euclidean_raw(xi, xj)?;
                    let ham = (hs[i] ^ hs[j]).count_ones() as f64 / bits;
                    Ok(rbf_exponent(ee, eu, eh, ham).exp())
                })
                .collect()
        })
        .collect()
}
fn solve_linear(a: &[Vec<f64>], b: &[f64]) -> Result<Vec<f64>, OrganelleError> {
    let n = b.len();
    if n == 0 || a.len() != n || a.iter().any(|r| r.len() != n) {
        return Err(err("A must be square and match b length"));
    }
    if n > 512 {
        return Err(err("system size exceeds 512"));
    }
    let mut m: Vec<Vec<f64>> = a
        .iter()
        .zip(b)
        .map(|(row, bi)| {
            let mut r = row.clone();
            r.push(*bi);
            r
        })
        .collect();
    // Row equilibration: a global-scale pivot threshold called the
    // well-conditioned diag(1, 1e-13) singular. Scale each row (incl.
    // b) by its max |A| entry first; singular rows stay singular.
    for row in m.iter_mut() {
        let rs = row[..n].iter().fold(0.0f64, |acc, v| acc.max(v.abs()));
        if rs > 0.0 {
            for v in row.iter_mut() {
                *v /= rs;
            }
        }
    }
    let scale = 1.0;
    for col in 0..n {
        let pivot = (col..n)
            .max_by(|&r1, &r2| {
                m[r1][col]
                    .abs()
                    .partial_cmp(&m[r2][col].abs())
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .unwrap();
        if m[pivot][col].abs() <= scale * 1e-12 {
            return Err(err("singular matrix in hybrid surrogate"));
        }
        m.swap(col, pivot);
        let d = m[col][col];
        for v in m[col].iter_mut() {
            *v /= d;
        }
        for row in 0..n {
            if row == col {
                continue;
            }
            let factor = m[row][col];
            let pivot_row = m[col].clone();
            for (cell, mc) in m[row].iter_mut().zip(&pivot_row) {
                *cell -= factor * mc;
            }
        }
    }
    let x: Vec<f64> = m.iter().map(|r| r[n]).collect();
    if x.iter().any(|v| !v.is_finite()) {
        return Err(err("solution overflow"));
    }
    Ok(x)
}
fn fit(
    points: &[Vec<f64>],
    values: &[f64],
    ee: f64,
    eh: f64,
    ridge: f64,
) -> Result<(Vec<u128>, Vec<f64>), OrganelleError> {
    if points.len() > 512 {
        return Err(err("points exceeds 512"));
    }
    if points
        .iter()
        .any(|p| p.is_empty() || p.len() > 64 || p.len() != points[0].len())
    {
        return Err(err("points must have uniform dimension in 1..=64"));
    }
    if points.is_empty() || points.len() != values.len() {
        return Err(err(
            "points and values must be non-empty and of equal length",
        ));
    }
    let hs: Vec<u128> = points.iter().map(|p| phash(p)).collect();
    let mut k = kernel(points, &hs, ee, eh, 64.0)?;
    for (i, row) in k.iter_mut().enumerate() {
        row[i] += ridge;
    }
    Ok((hs, solve_linear(&k, values)?))
}
fn predict(
    centers: &[Vec<f64>],
    hs: &[u128],
    w: &[f64],
    ee: f64,
    eh: f64,
    x: &[f64],
    h: u128,
) -> Result<f64, OrganelleError> {
    let mut s = 0.0;
    for i in 0..w.len() {
        let eu = euclidean_raw(x, &centers[i])?;
        let ham = (h ^ hs[i]).count_ones() as f64 / 64.0;
        s += w[i] * rbf_exponent(ee, eu, eh, ham).exp();
    }
    if !s.is_finite() {
        return Err(err("prediction overflow"));
    }
    Ok(s)
}
fn u128_of_named(v: &Value, name: &str) -> Result<u128, OrganelleError> {
    if let Some(s) = v.as_str() {
        if s.is_empty()
            || !s.bytes().all(|b| b.is_ascii_digit())
            || (s.len() > 1 && s.starts_with('0'))
        {
            return Err(err(format!(
                "{name} must be a canonical integer string, got {}",
                shape(v)
            )));
        }
        return s
            .parse::<u128>()
            .map_err(|_| err(format!("{name} integer string out of range")));
    }
    v.as_u64().map(u128::from).ok_or_else(|| {
        err(format!(
            "{name} must be a non-negative integer, got {}",
            shape(v)
        ))
    })
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    let allowed: &[&str] = match op {
        "signal_scores" => &[
            "size",
            "data",
            "status_code",
            "mime",
            "keyword_hits",
            "structural_links",
        ],
        "decide" => &[
            "size",
            "data",
            "status_code",
            "mime",
            "keyword_hits",
            "structural_links",
            "epsilon_e",
            "epsilon_h",
            "ridge",
        ],
        "phash" => &["values"],
        "hamming" | "euclidean" => &["a", "b"],
        "kernel" => &["xs", "hs", "epsilon_e", "epsilon_h", "bits"],
        "solve_linear" => &["A", "b"],
        "fit_predict" => &[
            "points",
            "values",
            "x",
            "h",
            "epsilon_e",
            "epsilon_h",
            "ridge",
        ],
        "cluster_hashes" => &["items", "max_distance"],
        _ => {
            return Err(OrganelleError::not_found(format!(
                "unknown op {}",
                echo(op)
            )))
        }
    };
    check_fields(input, allowed)?;
    let ee = param(input, "epsilon_e", 1.0)?;
    let eh = param(input, "epsilon_h", 1.0)?;
    let ridge = param(input, "ridge", 1e-9)?;
    match op {
        "signal_scores" | "decide" => {
            let size_field = opt_int(input, "size", -1, 0, 1_000_000_000_000_000)?;
            let size = if input.get("data").is_some() {
                let data = text_of(input, "data")?;
                if data.chars().count() > 1_000_000 {
                    return Err(err("data exceeds 1000000 chars"));
                }
                data.len() as i64
            } else if size_field >= 0 {
                size_field
            } else {
                return Err(err("size: missing required field"));
            };
            let status = match input.get("status_code") {
                None => None,
                Some(_) => Some(opt_int(input, "status_code", 0, 0, 999)?),
            };
            let mime = match input.get("mime") {
                None => String::new(),
                Some(v) => v
                    .as_str()
                    .filter(|s| s.is_empty() || canonical_identity(s))
                    .map(String::from)
                    .ok_or_else(|| {
                        err(format!(
                            "mime must be a canonical identity string, got {}",
                            shape(v)
                        ))
                    })?,
            };
            let (signal, noise) = signal_scores(
                size,
                status,
                &mime,
                opt_int(input, "keyword_hits", 0, 0, 1_000_000)?,
                opt_int(input, "structural_links", 0, 0, 1_000_000)?,
            );
            if op == "signal_scores" {
                return Ok(serde_json::json!({"signal": signal, "noise": noise}));
            }
            let points = vec![vec![signal, noise], vec![0.0, 1.0]];
            let (hs, w) = fit(&points, &[1.0, 0.0], ee, eh, ridge)?;
            let pred = predict(
                &points,
                &hs,
                &w,
                ee,
                eh,
                &[signal, noise],
                phash(&[signal, noise]),
            )?;
            let decision = if pred > 0.6 {
                "burst"
            } else if pred < 0.4 {
                "standby"
            } else {
                "recover"
            };
            Ok(serde_json::json!({"decision": decision, "prediction": pred,
                "signal": signal, "noise": noise}))
        }
        "phash" => {
            let values = f64_list_named(field(input, "values")?, "values")?;
            if values.len() > 64 {
                return Err(err("values exceeds 64"));
            }
            Ok(serde_json::json!({"phash": phash(&values).to_string()}))
        }
        "hamming" => Ok(serde_json::json!({"distance":
            (u128_of_named(field(input, "a")?, "a")?
                ^ u128_of_named(field(input, "b")?, "b")?)
            .count_ones()})),
        "euclidean" => Ok(serde_json::json!({"distance": euclidean(
            &f64_list_named(field(input, "a")?, "a")?,
            &f64_list_named(field(input, "b")?, "b")?)?})),
        "kernel" => {
            let hs_v = field(input, "hs")?;
            let hs: Vec<u128> = hs_v
                .as_array()
                .ok_or_else(|| err(format!("hs must be an array, got {}", shape(hs_v))))?
                .iter()
                .enumerate()
                .map(|(i, v)| u128_of_named(v, &format!("hs[{i}]")))
                .collect::<Result<_, _>>()?;
            let bits = opt_int(input, "bits", 64, 1, 128)?;
            if bits < 128 && hs.iter().any(|h| *h >= (1u128 << bits)) {
                return Err(err("hs wider than declared bits"));
            }
            let bits = bits as f64;
            Ok(
                serde_json::json!({"kernel": kernel(&matrix_named(field(input, "xs")?, "xs")?,
                &hs, ee, eh, bits)?}),
            )
        }
        "solve_linear" => Ok(serde_json::json!({"x": solve_linear(
            &matrix_named(field(input, "A")?, "A")?,
            &f64_list_named(field(input, "b")?, "b")?)?})),
        "fit_predict" => {
            let points = matrix_named(field(input, "points")?, "points")?;
            let values = f64_list_named(field(input, "values")?, "values")?;
            let (hs, w) = fit(&points, &values, ee, eh, ridge)?;
            let x = f64_list_named(field(input, "x")?, "x")?;
            let h = if input.get("h").is_some() {
                let h = u128_of_named(&input["h"], "h")?;
                if h >= (1u128 << 64) {
                    // Wave150: phash is 64-bit; wider h counted
                    // phantom hamming bits (kernel hs already checked).
                    return Err(err("h must be a 64-bit phash integer (< 2^64)"));
                }
                h
            } else {
                phash(&x)
            };
            Ok(serde_json::json!({
                "hashes": hs.iter().map(|v| v.to_string()).collect::<Vec<_>>(),
                "weights": w,
                "prediction": predict(&points, &hs, &w, ee, eh, &x, h)?}))
        }
        "cluster_hashes" => {
            let items_v = field(input, "items")?;
            let raw_items = items_v
                .as_array()
                .ok_or_else(|| err(format!("items must be an array, got {}", shape(items_v))))?;
            if raw_items.len() > 100_000 {
                return Err(err("items exceeds 100000"));
            }
            let items: Vec<Vec<f64>> = raw_items
                .iter()
                .enumerate()
                .map(|(idx, it)| {
                    if let Some(s) = it.as_str() {
                        if s.chars().count() > 1_000_000 {
                            return Err(err("item exceeds 1000000 chars"));
                        }
                        Ok(s.bytes().take(64).map(|b| b as f64).collect())
                    } else {
                        let v = f64_list_named(it, &format!("items[{idx}]"))?;
                        if v.len() > 64 {
                            return Err(err("item values exceeds 64"));
                        }
                        Ok(v)
                    }
                })
                .collect::<Result<_, _>>()?;
            let hashes: Vec<u128> = items.iter().map(|v| phash(v)).collect();
            let max_d = opt_int(input, "max_distance", 4, 0, 128)? as u32;
            let mut clusters: Vec<Vec<usize>> = Vec::new();
            for (idx, h) in hashes.iter().enumerate() {
                let mut placed = false;
                for cluster in clusters.iter_mut() {
                    if (h ^ hashes[cluster[0]]).count_ones() <= max_d {
                        cluster.push(idx);
                        placed = true;
                        break;
                    }
                }
                if !placed {
                    clusters.push(vec![idx]);
                }
            }
            Ok(serde_json::json!({"clusters": clusters,
                "hashes": hashes.iter().map(|v| v.to_string())
                    .collect::<Vec<_>>()}))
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
        name: "perceptual-rbf".to_string(),
        codon: "pb".to_string(),
        version: "1.0.0".to_string(),
        description:
            "Reference perceptual RBF kernel organelle (ALGOS perceptual_rbf_kernel.py port)"
                .to_string(),
        contracts: vec![
            Contract {
                op: "signal_scores".to_string(),
                description: "Signal/noise scores; size in [0, 1000000000000000] or data capped 1000000 chars; status_code in [0, 999]; mime canonical identity <=4096 no invisible/control; keyword_hits structural_links in [0, 1000000]".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":[],"properties":{"size":{"type":"integer","minimum":0,"maximum":1000000000000000i64},"data":{"type":"string","maxLength":1000000},"status_code":{"type":"integer","minimum":0,"maximum":999},"mime":{"type":"string","maxLength":4096},"keyword_hits":{"type":"integer","minimum":0,"maximum":1000000},"structural_links":{"type":"integer","minimum":0,"maximum":1000000}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "phash".to_string(),
                description: "Perceptual hash of values; values capped 64 finite numbers integers within 2^53".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["values"],"properties":{"values":{"type":"array","items":{"type":"number"},"maxItems":64}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "hamming".to_string(),
                description: "Hamming distance; a b non-negative integers or canonical integer strings".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["a","b"],"properties":{"a":{},"b":{}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "kernel".to_string(),
                description: "Combined euclidean+hamming kernel; xs hs non-empty equal length capped 512; epsilon_e epsilon_h >= 0 default 1; bits in [1, 128] default 64; hs narrower than bits".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["xs","hs"],"properties":{"xs":{"type":"array","maxItems":512},"hs":{"type":"array","maxItems":512},"epsilon_e":{"type":"number","minimum":0,"default":1.0},"epsilon_h":{"type":"number","minimum":0,"default":1.0},"bits":{"type":"integer","minimum":1,"maximum":128,"default":64}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "solve_linear".to_string(),
                description: "Gauss-Jordan solve; A square matching b capped 512; finite numbers integers within 2^53".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["A","b"],"properties":{"A":{"type":"array","items":{"type":"array","items":{"type":"number"},"maxItems":512},"maxItems":512},"b":{"type":"array","items":{"type":"number"},"maxItems":512}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "fit_predict".to_string(),
                description: "Fit hybrid surrogate + predict; points values non-empty equal length capped 512 dimension 1..=64; h 64-bit phash integer; epsilon_e epsilon_h ridge >= 0; ridge default 1e-9".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["points","values","x"],"properties":{"points":{"type":"array","items":{"type":"array","items":{"type":"number"},"minItems":1,"maxItems":64},"maxItems":512},"values":{"type":"array","items":{"type":"number"},"maxItems":512},"x":{"type":"array","items":{"type":"number"},"minItems":1,"maxItems":64},"h":{},"epsilon_e":{"type":"number","minimum":0,"default":1.0},"epsilon_h":{"type":"number","minimum":0,"default":1.0},"ridge":{"type":"number","minimum":0,"default":1e-9}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "decide".to_string(),
                description: "hybrid_decide burst/standby/recover; epsilon_e epsilon_h ridge >= 0 defaults 1 1 1e-9; size/data/status/mime as signal_scores".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":[],"properties":{"size":{"type":"integer","minimum":0,"maximum":1000000000000000i64},"data":{"type":"string","maxLength":1000000},"status_code":{"type":"integer","minimum":0,"maximum":999},"mime":{"type":"string","maxLength":4096},"keyword_hits":{"type":"integer","minimum":0,"maximum":1000000},"structural_links":{"type":"integer","minimum":0,"maximum":1000000},"epsilon_e":{"type":"number","minimum":0,"default":1.0},"epsilon_h":{"type":"number","minimum":0,"default":1.0},"ridge":{"type":"number","minimum":0,"default":1e-9}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "cluster_hashes".to_string(),
                description: "Cluster byte items by phash; items capped 100000; string items capped 1000000 chars first 64 bytes hashed; max_distance in [0, 128] default 4".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["items"],"properties":{"items":{"type":"array","maxItems":100000},"max_distance":{"type":"integer","minimum":0,"maximum":128,"default":4}}}),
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
