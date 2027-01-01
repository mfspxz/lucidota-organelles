//! ref-path-signature (codon `sg`) — exact port of
//! remote-migrations/diogenes/ALGOS/path_signature.py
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
fn exact_f64(v: &Value) -> Option<f64> {
    if let Some(u) = v.as_u64() {
        if u > 9_007_199_254_740_992 {
            return None;
        }
    }
    if let Some(i) = v.as_i64() {
        if i.unsigned_abs() > 9_007_199_254_740_992 {
            return None;
        }
    }
    v.as_f64()
}

fn f64_list(v: &Value) -> Result<Vec<f64>, OrganelleError> {
    v.as_array()
        .ok_or_else(|| err(format!("path row: expected array, got {}", shape(v))))?
        .iter()
        .enumerate()
        .map(|(j, x)| {
            exact_f64(x).filter(|f| f.is_finite()).ok_or_else(|| {
                err(format!(
                    "path element [{j}]: expected finite exact number, got {}",
                    shape(x)
                ))
            })
        })
        .collect()
}
/// Wave138: row index in element errors (path[i][j]).
fn path_rows(v: &Value) -> Result<Vec<Vec<f64>>, OrganelleError> {
    let rows = v
        .as_array()
        .ok_or_else(|| err(format!("path: expected array, got {}", shape(v))))?;
    rows.iter()
        .enumerate()
        .map(|(i, r)| {
            let row = r
                .as_array()
                .ok_or_else(|| err(format!("path[{i}]: expected array, got {}", shape(r))))?;
            row.iter()
                .enumerate()
                .map(|(j, x)| {
                    exact_f64(x).filter(|f| f.is_finite()).ok_or_else(|| {
                        err(format!(
                            "path[{i}][{j}]: expected finite exact number, got {}",
                            shape(x)
                        ))
                    })
                })
                .collect()
        })
        .collect()
}
#[allow(dead_code)]
fn num(input: &Value, key: &str) -> Result<f64, OrganelleError> {
    // Wave138: missing vs null vs mistyped distinct; integers beyond
    // 2^53 in magnitude would round silently through as_f64.
    let v = field(input, key)?;
    if v.as_u64().is_some_and(|u| u > (1u64 << 53))
        || v.as_i64().is_some_and(|i| i.unsigned_abs() > (1u64 << 53))
    {
        return Err(err(format!("{key}: integer beyond exact f64 range (2^53)")));
    }
    v.as_f64()
        .filter(|f| f.is_finite())
        .ok_or_else(|| err(format!("{key}: expected finite number, got {}", shape(v))))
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
        .ok_or_else(|| err(format!("path: expected array, got {}", shape(v))))?;
    // Caps from shape before converting/cloning any element.
    if rows.len() > 100_000 {
        return Err(err("path rows exceeds 100000 cap"));
    }
    let elements: usize = rows
        .iter()
        .map(|r| r.as_array().map_or(0, |a| a.len()))
        .sum();
    if elements > 100_000 {
        return Err(err("path elements exceeds 100000 cap"));
    }
    // Wave138: non-array row named with index+shape.
    for (i, r) in rows.iter().enumerate() {
        if !r.is_array() {
            return Err(err(format!("path[{i}]: expected array, got {}", shape(r))));
        }
    }
    // Wave106: shape from borrowed lengths before converting elements,
    // so a mistyped element cannot mask a ragged path.
    if let Some(first) = rows.first() {
        let width = first.as_array().map_or(0, |a| a.len());
        if width == 0
            || rows
                .iter()
                .any(|r| r.as_array().is_none_or(|a| a.len() != width))
        {
            return Err(err("path rows must be non-empty and equal length"));
        }
    }
    let _ = rows;
    path_rows(v)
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
fn signature(path: &[Vec<f64>], depth: usize) -> Vec<Vec<f64>> {
    let d = path.first().map(|r| r.len()).unwrap_or(0);
    let mut s: Vec<Vec<f64>> = (1..=depth).map(|k| vec![0.0; d.pow(k as u32)]).collect();
    for t in 0..path.len().saturating_sub(1) {
        let dx: Vec<f64> = path[t + 1]
            .iter()
            .zip(&path[t])
            .map(|(a, b)| a - b)
            .collect();
        for k in (1..depth).rev() {
            let prev = s[k - 1].clone();
            for (i, pv) in prev.iter().enumerate() {
                for (j, dv) in dx.iter().enumerate() {
                    s[k][i * d + j] += pv * dv;
                }
            }
        }
        if depth >= 1 {
            for i in 0..d {
                s[0][i] += dx[i];
            }
        }
    }
    s
}
fn level2(path: &[Vec<f64>]) -> Vec<Vec<f64>> {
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

/// Wave138: extended invisible set (variation selectors incl.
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
/// Wave138: name the actual JSON shape; non-object inputs and
/// mistyped fields were masked behind a generic "required".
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
/// Wave138: missing vs null vs mistyped are distinct error classes.
#[allow(dead_code)]
fn field<'a>(input: &'a Value, key: &str) -> Result<&'a Value, OrganelleError> {
    input
        .get(key)
        .ok_or_else(|| err(format!("{key}: missing required field")))
}
#[allow(dead_code)]
/// Wave106: canonical identity (non-blank unpadded, <=4096 chars, no
/// control/invisible/bidi lookalikes).
fn canonical(s: &str) -> bool {
    !s.trim().is_empty()
        && s.trim() == s
        && s.chars().count() <= 4096
        && !s.chars().any(|c| c.is_control() || is_invisible(c))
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
fn cap_len(len: usize, what: &str) -> Result<(), OrganelleError> {
    if len > 100_000 {
        return Err(err(format!("{what} exceeds 100000 cap")));
    }
    Ok(())
}
fn norm0(v: f64) -> f64 {
    if v == 0.0 {
        0.0
    } else {
        v
    }
}
fn norm_mat(m: Vec<Vec<f64>>) -> Vec<Vec<f64>> {
    m.into_iter()
        .map(|r| r.into_iter().map(norm0).collect())
        .collect()
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    if !matches!(
        op,
        "lead_lag" | "signature" | "signature_flat" | "logsig_level2" | "normalize"
    ) {
        return Err(OrganelleError::not_found(format!(
            "unknown op {}",
            echo(op)
        )));
    }
    check_fields(input, &["path", "depth"])?;
    let path_v = field(input, "path")?;
    let path = matrix(path_v)?;
    cap_len(path.len(), "path rows")?;
    cap_len(path.iter().map(|r| r.len()).sum(), "path elements")?;
    if path.is_empty() || path[0].is_empty() || path.iter().any(|r| r.len() != path[0].len()) {
        return Err(err("path rows must be non-empty and equal length"));
    }
    let depth = match input.get("depth") {
        None => 3usize,
        Some(v) => {
            let d = v
                .as_i64()
                .ok_or_else(|| err(format!("depth: expected integer, got {}", shape(v))))?;
            if !(1..=10).contains(&d) {
                return Err(err("depth must be in 1..=10"));
            }
            d as usize
        }
    };
    let dim = path[0].len();
    // Depth/size budget applies only to signature ops; lead_lag and
    // normalize do not consume depth. Level-2 work (dim^2) is budgeted
    // wherever level2 is computed (signature, logsig_level2).
    if matches!(op, "signature" | "signature_flat")
        && dim.checked_pow(depth as u32).is_none_or(|n| n > 1_000_000)
    {
        return Err(err("signature size exceeds 1000000 cap"));
    }
    // Wave106: dim^2 was capped but rows x dim^2 total level2 work
    // was not.
    if matches!(op, "signature" | "logsig_level2")
        && (dim.checked_mul(dim).is_none_or(|n| n > 1_000_000)
            || dim
                .checked_mul(dim)
                .and_then(|n| n.checked_mul(path.len()))
                .is_none_or(|n| n > 10_000_000))
    {
        return Err(err("level2 work rows*dim^2 exceeds 10000000 cap"));
    }
    if matches!(op, "signature" | "signature_flat") {
        let level_total: usize = (1..=depth).map(|k| dim.pow(k as u32)).sum();
        if path
            .len()
            .checked_mul(level_total)
            .is_none_or(|n| n > 10_000_000)
        {
            return Err(err("signature work rows*levels exceeds 10000000 cap"));
        }
    }
    match op {
        "lead_lag" => Ok(serde_json::json!({"path": norm_mat(lead_lag(&path))})),
        "signature" => {
            let levels = signature(&path, depth);
            if levels.iter().flatten().any(|v| !v.is_finite()) {
                return Err(err("signature result non-finite"));
            }
            let level1: Vec<f64> = match (path.first(), path.last()) {
                (Some(a), Some(b)) => b.iter().zip(a).map(|(x, y)| norm0(x - y)).collect(),
                _ => vec![],
            };
            let s2 = level2(&path);
            if s2.iter().flatten().any(|v| !v.is_finite()) {
                return Err(err("signature_level2 result non-finite"));
            }
            Ok(serde_json::json!({"levels": norm_mat(levels),
                "signature_level1": level1, "signature_level2": norm_mat(s2) }))
        }
        "signature_flat" => {
            let flat = signature(&path, depth).concat();
            if flat.iter().any(|v| !v.is_finite()) {
                return Err(err("signature result non-finite"));
            }
            Ok(serde_json::json!({"flat": flat.into_iter().map(norm0).collect::<Vec<_>>()}))
        }
        "logsig_level2" => {
            let s2 = level2(&path);
            let d = s2.len();
            if s2.iter().flatten().any(|v| !v.is_finite()) {
                return Err(err("logsig result non-finite"));
            }
            Ok(serde_json::json!({"logsig": norm_mat((0..d).map(|i| (0..d)
                .map(|j| s2[i][j] - s2[j][i]).collect::<Vec<_>>())
                .collect::<Vec<_>>())}))
        }
        "normalize" => {
            let origin = path[0].clone();
            let mut out: Vec<Vec<f64>> = path
                .iter()
                .map(|r| r.iter().zip(&origin).map(|(x, o)| x - o).collect())
                .collect();
            // Scaled segment norms: (a-b)^2 overflowed for |a-b| > ~1e154
            // though the norm itself is finite.
            let tv: f64 = out
                .windows(2)
                .map(|w| {
                    let diffs: Vec<f64> = w[1].iter().zip(&w[0]).map(|(a, b)| a - b).collect();
                    let m = diffs.iter().map(|d| d.abs()).fold(0.0f64, f64::max);
                    if m == 0.0 || !m.is_finite() {
                        m
                    } else {
                        m * diffs.iter().map(|d| (d / m) * (d / m)).sum::<f64>().sqrt()
                    }
                })
                .sum();
            if !tv.is_finite() || out.iter().flatten().any(|v| !v.is_finite()) {
                return Err(err("normalize result non-finite"));
            }
            if tv > 0.0 {
                for row in out.iter_mut() {
                    for v in row.iter_mut() {
                        *v /= tv;
                    }
                }
            }
            Ok(serde_json::json!({"path": norm_mat(out), "total_variation": norm0(tv)}))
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
        name: "path-signature".to_string(),
        codon: "sg".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference path signature organelle (ALGOS path_signature.py port)"
            .to_string(),
        contracts: vec![
            Contract {
                op: "lead_lag".to_string(),
                description: "Lead-lag transform".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["path"],"additionalProperties":false,"properties":{"path":{"type":"array","minItems":1,"maxItems":100000,"description":"rows non-empty equal length, at most 100000 total elements, finite exact numbers integers at most 2^53 (handler-enforced)","items":{"type":"array","minItems":1,"items":{"type":"number"}}},"depth":{"type":"integer","minimum":1,"maximum":10,"default":3}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "signature".to_string(),
                description: "Signature levels (flat per level)".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["path"],"additionalProperties":false,"properties":{"path":{"type":"array","minItems":1,"maxItems":100000,"description":"rows non-empty equal length, at most 100000 total elements, finite exact numbers integers at most 2^53 (handler-enforced)","items":{"type":"array","minItems":1,"items":{"type":"number"}}},"depth":{"type":"integer","minimum":1,"maximum":10,"default":3}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "signature_flat".to_string(),
                description: "Flattened signature".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["path"],"additionalProperties":false,"properties":{"path":{"type":"array","minItems":1,"maxItems":100000,"description":"rows non-empty equal length, at most 100000 total elements, finite exact numbers integers at most 2^53 (handler-enforced)","items":{"type":"array","minItems":1,"items":{"type":"number"}}},"depth":{"type":"integer","minimum":1,"maximum":10,"default":3}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "logsig_level2".to_string(),
                description: "Level-2 log signature".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["path"],"additionalProperties":false,"properties":{"path":{"type":"array","minItems":1,"maxItems":100000,"description":"rows non-empty equal length, at most 100000 total elements, finite exact numbers integers at most 2^53 (handler-enforced)","items":{"type":"array","minItems":1,"items":{"type":"number"}}},"depth":{"type":"integer","minimum":1,"maximum":10,"default":3}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "normalize".to_string(),
                description: "Normalize path to unit total variation".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["path"],"additionalProperties":false,"properties":{"path":{"type":"array","minItems":1,"maxItems":100000,"description":"rows non-empty equal length, at most 100000 total elements, finite exact numbers integers at most 2^53 (handler-enforced)","items":{"type":"array","minItems":1,"items":{"type":"number"}}},"depth":{"type":"integer","minimum":1,"maximum":10,"default":3}}}),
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
