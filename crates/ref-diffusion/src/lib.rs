//! ref-diffusion (codon `df`) — exact port of
//! remote-migrations/diogenes/ALGOS/diffusion_forcing.py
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

/// Wave148: extended invisible set (variation selectors incl.
/// supplement, tag chars, Hangul fillers, grapheme joiner, braille
/// blank, ...) — leaked through error echoes / schedule identity;
/// truncation is marked with U+2026.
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
/// Wave148: name the actual JSON shape; missing vs null vs mistyped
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
fn int_value(v: &Value, what: &str) -> Result<i64, OrganelleError> {
    v.as_i64()
        .ok_or_else(|| err(format!("{what} must be an integer, got {}", shape(v))))
}
fn int_field(input: &Value, key: &str) -> Result<i64, OrganelleError> {
    int_value(field(input, key)?, key)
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
fn nz(x: f64) -> f64 {
    if x == 0.0 {
        0.0
    } else {
        x
    }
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
                    "{name}[{i}] must be a finite number (integers within 2^53), got {}",
                    shape(x)
                ))
            })
        })
        .collect()
}
fn matrix_named(v: &Value, name: &str) -> Result<Vec<Vec<f64>>, OrganelleError> {
    let rows = v.as_array().ok_or_else(|| {
        err(format!(
            "{name} must be a matrix (array of number arrays), got {}",
            shape(v)
        ))
    })?;
    if rows.len() > 100_000 {
        return Err(err(format!("{name} exceeds 100000 elements")));
    }
    let mut total = 0usize;
    for (i, r) in rows.iter().enumerate() {
        let r = r
            .as_array()
            .ok_or_else(|| err(format!("{name}[{i}] must be an array, got {}", shape(r))))?;
        total = total.saturating_add(r.len());
        if total > 100_000 {
            return Err(err(format!("{name} exceeds 100000 elements")));
        }
    }
    rows.iter()
        .enumerate()
        .map(|(i, r)| {
            r.as_array()
                .unwrap()
                .iter()
                .enumerate()
                .map(|(j, x)| {
                    exact(x).filter(|f| f.is_finite()).ok_or_else(|| {
                        err(format!(
                    "{name}[{i}][{j}] must be a finite number (integers within 2^53), got {}",
                    shape(x)
                ))
                    })
                })
                .collect()
        })
        .collect()
}
#[allow(dead_code)]
fn f64_list(v: &Value) -> Result<Vec<f64>, OrganelleError> {
    let a = v.as_array().ok_or_else(|| err("number array required"))?;
    if a.len() > 100_000 {
        return Err(err("number array exceeds 100000 entries"));
    }
    a.iter()
        .map(|x| {
            exact(x)
                .filter(|f| f.is_finite())
                .ok_or_else(|| err("finite numbers required (integers <=2^53)"))
        })
        .collect()
}
#[allow(dead_code)]
fn num(input: &Value, key: &str) -> Result<f64, OrganelleError> {
    input[key]
        .as_f64()
        .filter(|f| f.is_finite())
        .ok_or_else(|| err(format!("{key} required (finite number)")))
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
    let rows = v
        .as_array()
        .ok_or_else(|| err("matrix (array of number arrays) required"))?;
    // Shape/total cap from borrowed row lengths before converting.
    if rows.len() > 100_000 {
        return Err(err("matrix exceeds 100000 elements"));
    }
    let mut total = 0usize;
    for r in rows {
        let r = r
            .as_array()
            .ok_or_else(|| err("matrix (array of number arrays) required"))?;
        total = total.saturating_add(r.len());
        if total > 100_000 {
            return Err(err("matrix exceeds 100000 elements"));
        }
    }
    rows.iter().map(f64_list).collect()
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
            (0..b.first().map_or(0, |r| r.len()))
                .map(|j| row.iter().zip(b).map(|(x, brow)| x * brow[j]).sum())
                .collect()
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

fn schedule(t: i64, kind: &str) -> Result<Vec<f64>, OrganelleError> {
    if !(1..=100_000).contains(&t) {
        return Err(err("T must be an integer in [1, 100000]"));
    }
    let clip = |v: f64| v.clamp(1e-9, 1.0);
    match kind {
        "cosine" => {
            let s = 0.008;
            let f: Vec<f64> = (0..=t)
                .map(|i| {
                    (((i as f64 / t as f64 + s) / (1.0 + s)) * std::f64::consts::PI / 2.0)
                        .cos()
                        .powi(2)
                })
                .collect();
            Ok(f.iter().map(|v| clip(v / f[0])).collect())
        }
        "linear" => {
            let mut out = vec![1.0];
            let mut prod = 1.0;
            for i in 0..t {
                let beta = if t == 1 {
                    0.0001
                } else {
                    0.0001 + (0.02 - 0.0001) * i as f64 / (t - 1) as f64
                };
                prod *= 1.0 - beta;
                out.push(clip(prod));
            }
            Ok(out)
        }
        _ => Err(err(format!(
            "Unknown schedule {}. Choose 'cosine' or 'linear'.",
            echo(kind)
        ))),
    }
}
fn check_alpha_bars(ab: &[f64]) -> Result<(), OrganelleError> {
    // Wave110: increasing alpha_bars (signal growing with t, the reverse
    // of a diffusion schedule) were accepted.
    if ab.is_empty()
        || ab.iter().any(|a| !(0.0..=1.0).contains(a))
        || ab.windows(2).any(|w| w[1] > w[0])
    {
        return Err(err(
            "alpha_bars must be non-empty, non-increasing, values in [0, 1]",
        ));
    }
    Ok(())
}
fn check_rectangular(m: &[Vec<f64>], what: &str) -> Result<(), OrganelleError> {
    // Wave110: ragged matrices were accepted as if rectangular.
    if m.iter()
        .any(|r| r.len() != m.first().map_or(0, |f| f.len()))
    {
        return Err(err(format!("{what} must be rectangular")));
    }
    Ok(())
}
fn weighting(t: i64, alpha_bars: &[f64]) -> Result<f64, OrganelleError> {
    // Caller validates alpha_bars once; re-checking here made loss
    // O(rows x alpha_bars) (Wave110).
    if alpha_bars.is_empty() {
        return Err(err("alpha_bars must be non-empty"));
    }
    if t < 0 || t as usize >= alpha_bars.len() {
        return Err(err(format!("t={t} outside [0, {}]", alpha_bars.len() - 1)));
    }
    let ab = alpha_bars[t as usize].clamp(0.0, 1.0 - 1e-9);
    Ok((ab / (1.0 - ab)).clamp(0.01, 100.0))
}
fn t_seq_of(input: &Value) -> Result<Vec<i64>, OrganelleError> {
    let v = field(input, "t_seq")?;
    let a = v
        .as_array()
        .ok_or_else(|| err(format!("t_seq must be an array, got {}", shape(v))))?;
    if a.len() > 100_000 {
        return Err(err("t_seq exceeds 100000 entries"));
    }
    a.iter()
        .enumerate()
        .map(|(i, v)| int_value(v, &format!("t_seq[{i}]")))
        .collect()
}
fn check_shape(a: &[Vec<f64>], b: &[Vec<f64>], what: &str) -> Result<(), OrganelleError> {
    if a.len() != b.len() || a.iter().zip(b).any(|(ra, rb)| ra.len() != rb.len()) {
        return Err(err(format!("{what} shape mismatch")));
    }
    Ok(())
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "schedule" => {
            check_fields(input, &["T", "schedule"])?;
            let kind = match input.get("schedule") {
                None => "cosine",
                Some(v) => {
                    let k = v.as_str().ok_or_else(|| {
                        err(format!("schedule must be a string, got {}", shape(v)))
                    })?;
                    if k.chars().count() > 4096 {
                        return Err(err("schedule exceeds 4096 chars"));
                    }
                    if k.chars().any(|c| c.is_control() || is_invisible(c)) {
                        return Err(err(
                            "schedule must not contain invisible or control characters",
                        ));
                    }
                    k
                }
            };
            Ok(serde_json::json!({"alpha_bars": schedule(int_field(input, "T")?, kind)?}))
        }
        "add_noise" => {
            check_fields(input, &["x0", "t_seq", "alpha_bars", "epsilon"])?;
            let x0 = matrix_named(field(input, "x0")?, "x0")?;
            let ts = t_seq_of(input)?;
            let ab = f64_list_named(field(input, "alpha_bars")?, "alpha_bars")?;
            check_alpha_bars(&ab)?;
            let eps = matrix_named(field(input, "epsilon")?, "epsilon")?;
            if x0.len() != ts.len() {
                return Err(err(
                    "x0 and t_seq must have matching first-dimension length",
                ));
            }
            check_shape(&x0, &eps, "x0/epsilon")?;
            check_rectangular(&x0, "x0")?;
            if x0.is_empty() || x0.iter().any(|r| r.is_empty()) {
                return Err(err("x0 must be non-empty with non-empty rows"));
            }
            let mut noisy = Vec::new();
            for i in 0..x0.len() {
                if ts[i] < 0 || ts[i] as usize >= ab.len() {
                    return Err(err(format!(
                        "timesteps={} outside [0, {}]",
                        ts[i],
                        ab.len() - 1
                    )));
                }
                let a = ab[ts[i] as usize];
                let row: Vec<f64> = x0[i]
                    .iter()
                    .zip(&eps[i])
                    .map(|(x, e)| nz(a.sqrt() * x + (1.0 - a).sqrt() * e))
                    .collect();
                if !row.iter().all(|v| v.is_finite()) {
                    return Err(err("x_noisy not finite"));
                }
                noisy.push(row);
            }
            let eps: Vec<Vec<f64>> = eps
                .iter()
                .map(|r| r.iter().map(|x| nz(*x)).collect())
                .collect();
            Ok(serde_json::json!({"x_noisy": noisy, "epsilon": eps}))
        }
        "weighting" => {
            check_fields(input, &["t", "alpha_bars", "T"])?;
            if input.get("alpha_bars").is_some() && input.get("T").is_some() {
                return Err(err("give alpha_bars or T, not both"));
            }
            let t = int_field(input, "t")?;
            let ab = if input.get("alpha_bars").is_some() {
                let ab = f64_list_named(field(input, "alpha_bars")?, "alpha_bars")?;
                check_alpha_bars(&ab)?;
                ab
            } else {
                schedule(int_field(input, "T")?, "cosine")?
            };
            Ok(serde_json::json!({"lambda": weighting(t, &ab)?}))
        }
        "loss" => {
            check_fields(input, &["x0", "eps_pred", "t_seq", "alpha_bars", "epsilon"])?;
            let x0 = matrix_named(field(input, "x0")?, "x0")?;
            let pred = matrix_named(field(input, "eps_pred")?, "eps_pred")?;
            let ts = t_seq_of(input)?;
            let ab = f64_list_named(field(input, "alpha_bars")?, "alpha_bars")?;
            check_alpha_bars(&ab)?;
            let eps = matrix_named(field(input, "epsilon")?, "epsilon")?;
            if x0.is_empty() || x0.iter().any(|r| r.is_empty()) {
                return Err(err("x0 must be non-empty with non-empty rows"));
            }
            check_shape(&x0, &pred, "x0/eps_pred")?;
            check_shape(&x0, &eps, "x0/epsilon")?;
            check_rectangular(&x0, "x0")?;
            if ts.len() != x0.len() {
                return Err(err("t_seq length must match x0"));
            }
            let mut diffs: Vec<(f64, Vec<f64>)> = Vec::new();
            for i in 0..x0.len() {
                let diff: Vec<f64> = eps[i].iter().zip(&pred[i]).map(|(a, b)| a - b).collect();
                diffs.push((weighting(ts[i], &ab)?, diff));
            }
            // Wave110: naive term order rounded small genuine terms away
            // against a huge one (1e16 then 100 x 1.0 lost the 100).
            // Sum per-element terms ascending.
            let mut terms: Vec<f64> = diffs
                .iter()
                .flat_map(|(lam, d)| d.iter().map(move |x| lam * x * x))
                .collect();
            terms.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            let mut loss: f64 = terms.iter().sum();
            if !loss.is_finite() || loss < f64::MIN_POSITIVE {
                // Scaled fallback: diff^2 overflowed although the
                // lambda-weighted sum is finite (lambda can be 0.01),
                // or every term underflowed to 0/subnormal although
                // their aggregate is representable (Wave148).
                let scale = diffs
                    .iter()
                    .flat_map(|(_, d)| d.iter())
                    .map(|d| d.abs())
                    .fold(0.0f64, f64::max);
                if scale > 0.0 && scale.is_finite() {
                    let mut sterms: Vec<f64> = diffs
                        .iter()
                        .flat_map(|(lam, d)| d.iter().map(move |x| lam * (x / scale).powi(2)))
                        .collect();
                    sterms.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
                    let scaled: f64 = sterms.iter().sum();
                    loss = (scale * scaled.sqrt()).powi(2);
                }
            }
            if !loss.is_finite() {
                return Err(err("loss not finite"));
            }
            Ok(serde_json::json!({"loss": nz(loss)}))
        }
        "sample_t" => {
            check_fields(input, &["N", "T", "clean_prefix", "draws"])?;
            // Optional first: mistyped clean_prefix not masked by N/T.
            let clean_opt = match input.get("clean_prefix") {
                None => None,
                Some(v) => Some(int_value(v, "clean_prefix")?),
            };
            let n = int_field(input, "N")?;
            if !(0..=100_000).contains(&n) {
                return Err(err("N must be an integer in [0, 100000]"));
            }
            let t = int_field(input, "T")?;
            if !(1..=100_000).contains(&t) {
                return Err(err(format!("T={t} must be in [1, 100000]")));
            }
            let clean = clean_opt.unwrap_or(0);
            if clean < 0 || clean > n {
                return Err(err(format!("clean_prefix={clean} must be in [0, {n}].")));
            }
            // Wave110: draws were collected in full before length check.
            let draws_v = field(input, "draws")?;
            let draws_arr = draws_v.as_array().ok_or_else(|| {
                err(format!(
                    "draws must be an array (numpy RNG supplied), got {}",
                    shape(draws_v)
                ))
            })?;
            if draws_arr.len() as i64 != n - clean {
                return Err(err("draws length must equal N - clean_prefix"));
            }
            let draws: Vec<i64> = draws_arr
                .iter()
                .enumerate()
                .map(|(i, v)| int_value(v, &format!("draws[{i}]")))
                .collect::<Result<_, _>>()?;
            if draws.iter().any(|d| *d < 0 || *d > t) {
                return Err(err(format!("draws must be in [0, {t}]")));
            }
            let mut seq = vec![0i64; clean as usize];
            seq.extend(draws);
            Ok(serde_json::json!({"t_seq": seq}))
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
        name: "diffusion".to_string(),
        codon: "df".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference diffusion forcing organelle (ALGOS diffusion_forcing.py port)"
            .to_string(),
        contracts: vec![
            Contract {
                op: "schedule".to_string(),
                description: "Cosine/linear alpha_bars; schedule default cosine; alpha_bars non-increasing in [0, 1]".to_string(),
                input_schema: serde_json::json!({"type":"object","description":"handler-enforced constraints declared in contract description","additionalProperties":false,"required":["T"],"properties":{"T":{"type":"integer","minimum":1,"maximum":100000},"schedule":{"type":"string","enum":["cosine","linear"],"default":"cosine"}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "add_noise".to_string(),
                description: "Noise sequence with supplied epsilon; alpha_bars non-increasing in [0, 1]; integers within 2^53; matrices capped at 100000 elements; x0 and epsilon same rectangular shape".to_string(),
                input_schema: serde_json::json!({"type":"object","description":"handler-enforced constraints declared in contract description","additionalProperties":false,"required":["x0","t_seq","alpha_bars","epsilon"],"properties":{"x0":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"array","minItems":1,"items":{"type":"number"}}},"t_seq":{"type":"array","maxItems":100000,"items":{"type":"integer","minimum":0}},"alpha_bars":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"number","minimum":0,"maximum":1.0}},"epsilon":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"array","minItems":1,"items":{"type":"number"}}}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "weighting".to_string(),
                description: "SNR weighting lambda; lambda clamped to [0.01, 100]; alpha_bars non-increasing in [0, 1]; give alpha_bars or T, not both".to_string(),
                input_schema: serde_json::json!({"type":"object","description":"handler-enforced constraints declared in contract description","additionalProperties":false,"required":["t"],"properties":{"t":{"type":"integer","minimum":0},"alpha_bars":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"number","minimum":0,"maximum":1.0}},"T":{"type":"integer","minimum":1,"maximum":100000}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "loss".to_string(),
                description: "Diffusion forcing loss, supplied epsilon; lambda clamped to [0.01, 100]; alpha_bars non-increasing in [0, 1]; integers within 2^53; matrices capped at 100000 elements".to_string(),
                input_schema: serde_json::json!({"type":"object","description":"handler-enforced constraints declared in contract description","additionalProperties":false,"required":["x0","eps_pred","t_seq","alpha_bars","epsilon"],"properties":{"x0":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"array","minItems":1,"items":{"type":"number"}}},"eps_pred":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"array","minItems":1,"items":{"type":"number"}}},"t_seq":{"type":"array","maxItems":100000,"items":{"type":"integer","minimum":0}},"alpha_bars":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"number","minimum":0,"maximum":1.0}},"epsilon":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"array","minItems":1,"items":{"type":"number"}}}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "sample_t".to_string(),
                description: "Causal t_seq from supplied draws; clean_prefix default 0; draws in [0, T] with length N - clean_prefix".to_string(),
                input_schema: serde_json::json!({"type":"object","description":"handler-enforced constraints declared in contract description","additionalProperties":false,"required":["N","T","draws"],"properties":{"N":{"type":"integer","minimum":0,"maximum":100000},"T":{"type":"integer","minimum":1,"maximum":100000},"clean_prefix":{"type":"integer","minimum":0,"maximum":100000,"default":0},"draws":{"type":"array","maxItems":100000,"items":{"type":"integer","minimum":0}}}}),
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
