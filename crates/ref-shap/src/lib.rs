//! ref-shap (codon `sh`) — exact port of
//! remote-migrations/diogenes/ALGOS/shap_attribution.py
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
fn exact_f64(v: &Value) -> Option<f64> {
    if let Some(i) = v.as_i64() {
        if i.unsigned_abs() > (1u64 << 53) {
            return None;
        }
    } else if let Some(u) = v.as_u64() {
        if u > (1u64 << 53) {
            return None;
        }
    }
    v.as_f64().filter(|f| f.is_finite())
}
fn norm0(v: f64) -> f64 {
    if v == 0.0 {
        0.0
    } else {
        v
    }
}
#[allow(dead_code)]
fn f64_list(v: &Value, what: &str) -> Result<Vec<f64>, OrganelleError> {
    f64_list_capped(v, 100_000, what)
}
fn f64_list_capped(v: &Value, cap: usize, what: &str) -> Result<Vec<f64>, OrganelleError> {
    let a = v
        .as_array()
        .ok_or_else(|| err(format!("{what}: expected array, got {}", shape(v))))?;
    if a.len() > cap {
        return Err(err("number array too large"));
    }
    a.iter()
        .enumerate()
        .map(|(i, x)| {
            exact_f64(x).ok_or_else(|| {
                err(format!(
                    "{what}[{i}]: expected finite exact number, got {}",
                    shape(x)
                ))
            })
        })
        .collect()
}
fn int_field(input: &Value, key: &str) -> Result<i64, OrganelleError> {
    let v = field(input, key)?;
    v.as_i64()
        .ok_or_else(|| err(format!("{key}: expected integer, got {}", shape(v))))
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
    let a = f64_list(v, "point")?;
    if a.len() != 2 {
        return Err(err("point must be [x, y]"));
    }
    Ok((a[0], a[1]))
}

#[allow(dead_code)]
fn matrix(v: &Value) -> Result<Vec<Vec<f64>>, OrganelleError> {
    v.as_array()
        .ok_or_else(|| err("matrix (array of number arrays) required"))?
        .iter()
        .enumerate()
        .map(|(i, r)| f64_list(r, &format!("matrix[{i}]")))
        .collect()
}
#[allow(dead_code)]
fn str_list(v: &Value, what: &str) -> Result<Vec<String>, OrganelleError> {
    v.as_array()
        .ok_or_else(|| err(format!("{what}: expected array, got {}", shape(v))))?
        .iter()
        .enumerate()
        .map(|(i, x)| {
            x.as_str()
                .map(String::from)
                .ok_or_else(|| err(format!("{what}[{i}]: expected string, got {}", shape(x))))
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

fn factorial(n: i64) -> f64 {
    (1..=n).map(|i| i as f64).product()
}
fn kernel_weight(k: i64, f: i64) -> f64 {
    factorial(k) * factorial(f - k - 1) / factorial(f)
}
fn valid_kernel(k: i64, f: i64) -> Result<f64, OrganelleError> {
    // Wave14: k>=f / negative / huge f used to yield 1.0 or NaN (JSON null)
    // via empty-product factorials and inf/inf. 170! is the last finite f64
    // factorial.
    if !(1..=170).contains(&f) || k < 0 || k >= f {
        return Err(err(
            "require 1 <= feature_count <= 170 and 0 <= subset_size < feature_count",
        ));
    }
    let w = kernel_weight(k, f);
    if w.is_finite() {
        return Ok(w);
    }
    // Wave143: k!*(f-k-1)! overflowed inf/inf for mid-range k at
    // large f (e.g. k=84, f=170) although the weight is ~1e-52.
    // Product form 1/(f*C(f-1,k)); partial products stay <= 1.
    let mut w = 1.0 / f as f64;
    for i in 1..=k {
        w *= i as f64 / (f - i) as f64;
    }
    if !w.is_finite() || w == 0.0 {
        return Err(err("kernel weight not finite"));
    }
    Ok(w)
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "kernel_weight" => {
            check_fields(input, &["subset_size", "feature_count"])?;
            let f = int_field(input, "feature_count")?;
            let k = int_field(input, "subset_size")?;
            Ok(serde_json::json!({"weight": valid_kernel(k, f)?}))
        }
        "exact_shapley" => {
            check_fields(input, &["values", "feature_index", "feature_count"])?;
            // Scalar types/range before converting the value table, so a
            // mistyped feature_index is not masked by malformed values.
            let j_raw = int_field(input, "feature_index")?;
            let f_raw = int_field(input, "feature_count")?;
            if !(1..=30).contains(&f_raw) || j_raw < 0 || j_raw >= f_raw {
                return Err(err(
                    "require 1 <= feature_count <= 30 and 0 <= feature_index < feature_count",
                ));
            }
            let (j, f) = (j_raw as usize, f_raw as usize);
            let raw_values = field(input, "values")?.as_array().ok_or_else(|| {
                err(format!(
                    "values: expected array, got {}",
                    shape(&input["values"])
                ))
            })?;
            if raw_values.len() != 1usize << f {
                return Err(err("values must have 2^feature_count entries"));
            }
            let values = f64_list(field(input, "values")?, "values")?; // 100000 cap pinned (wave41)
            let others: Vec<usize> = (0..f).filter(|&i| i != j).collect();
            let mut terms: Vec<f64> = Vec::new();
            for mask in 0..(1usize << others.len()) {
                let k = mask.count_ones() as i64;
                let mut s = 0usize;
                for (bit, &feat) in others.iter().enumerate() {
                    if mask >> bit & 1 == 1 {
                        s |= 1 << feat;
                    }
                }
                // Scale before differencing: a-b overflows for opposite
                // huge values though w*(a-b) is finite.
                let w = kernel_weight(k, f as i64);
                terms.push(w * values[s | (1 << j)] - w * values[s]);
            }
            // Scaled accumulation: huge cancelling terms overflow a plain
            // running total though the Shapley value is finite.
            let scale = terms.iter().map(|x| x.abs()).fold(0.0f64, f64::max);
            let total = if scale == 0.0 {
                0.0
            } else if !scale.is_finite() {
                f64::INFINITY
            } else {
                scale * terms.iter().map(|x| x / scale).sum::<f64>()
            };
            if !total.is_finite() {
                return Err(err("shapley value not finite"));
            }
            Ok(serde_json::json!({"shapley_value": norm0(total),
                "feature_index": j, "feature_count": f}))
        }
        "mean_abs" => {
            check_fields(input, &["feature_names", "tensor"])?;
            let raw_names = field(input, "feature_names")?.as_array().ok_or_else(|| {
                err(format!(
                    "feature_names: expected array, got {}",
                    shape(&input["feature_names"])
                ))
            })?;
            if raw_names.len() > 100_000 {
                return Err(err("feature_names must be non-empty strings"));
            }
            // Wave106: total feature-name text budget on borrowed
            // strings before cloning the name list.
            let mut budget = 10_000_000usize;
            for n in raw_names {
                if let Some(s) = n.as_str() {
                    budget = budget
                        .checked_sub(s.len())
                        .ok_or_else(|| err("feature_names: total text budget exceeded"))?;
                }
            }
            let _ = budget;
            let names = str_list(field(input, "feature_names")?, "feature_names")?;
            // Wave14: empty/duplicate/blank names and ragged or
            // width-mismatched tensors used to panic (longer row), silently
            // truncate (shorter row / min(names, sums)), or rank nothing.
            if names.is_empty() || names.len() > 100_000 || names.iter().any(|n| !canonical(n)) {
                return Err(err("feature_names must be non-empty strings"));
            }
            let mut seen = std::collections::HashSet::new();
            if names.iter().any(|n| !seen.insert(n)) {
                return Err(err("feature_names must be unique"));
            }
            let rows = field(input, "tensor")?.as_array().ok_or_else(|| {
                err(format!(
                    "tensor: expected array, got {}",
                    shape(&input["tensor"])
                ))
            })?;
            if rows.is_empty() || rows.len() > 100_000 {
                return Err(err("unsupported_shap_tensor_shape"));
            }
            // ndim 2: rows x (features+bias); ndim 3: rows x classes x (..)
            let is3 = rows
                .first()
                .and_then(|r| r.as_array())
                .and_then(|r| r.first())
                .map(|v| v.is_array())
                .unwrap_or(false);
            let width = names.len() + 1;
            // Element budget checked from shape during flattening, before
            // converting rows beyond the cap.
            let mut flat: Vec<Vec<f64>> = Vec::new();
            let mut elems = 0usize;
            let mut push_row =
                |flat: &mut Vec<Vec<f64>>, row: &Value, what: &str| -> Result<(), OrganelleError> {
                    let a = row.as_array().ok_or_else(|| {
                        err(format!("{what}: expected array, got {}", shape(row)))
                    })?;
                    elems += a.len();
                    if elems > 100_000 {
                        return Err(err("tensor too large"));
                    }
                    flat.push(f64_list(row, what)?);
                    Ok(())
                };
            if is3 {
                for (ri, r) in rows.iter().enumerate() {
                    let classes = r
                        .as_array()
                        .ok_or_else(|| err("unsupported_shap_tensor_shape"))?;
                    if classes.is_empty() {
                        return Err(err("unsupported_shap_tensor_shape"));
                    }
                    for (ci, c) in classes.iter().enumerate() {
                        push_row(&mut flat, c, &format!("tensor[{ri}][{ci}]"))?;
                    }
                }
            } else {
                for (ri, r) in rows.iter().enumerate() {
                    push_row(&mut flat, r, &format!("tensor[{ri}]"))?;
                }
            }
            if flat.iter().any(|row| row.len() != width) {
                return Err(err("tensor rows must have feature_names.len()+1 entries"));
            }
            let count = flat.len();
            let mut sums = vec![0.0; names.len()];
            for row in &flat {
                for (i, v) in row[..names.len()].iter().enumerate() {
                    sums[i] += v.abs();
                }
            }
            if sums.iter().any(|s| !s.is_finite()) {
                return Err(err("mean_abs_shap not finite"));
            }
            let mut ranked: Vec<Value> = (0..names.len())
                .map(|i| {
                    serde_json::json!({
                "feature": names[i],
                "mean_abs_shap": norm0(sums[i] / count as f64) })
                })
                .collect();
            // Python sorted(reverse=True) is stable
            ranked.sort_by(|a, b| {
                b["mean_abs_shap"]
                    .as_f64()
                    .unwrap()
                    .partial_cmp(&a["mean_abs_shap"].as_f64().unwrap())
                    .unwrap()
            });
            Ok(serde_json::json!({"ranked": ranked}))
        }
        "tree_tensor" => {
            check_fields(input, &[])?;
            Err(err(
                "xgboost/shap optional dependencies not in organelle; use exact_shapley/mean_abs",
            ))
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
        name: "shap".to_string(),
        codon: "sh".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference SHAP attribution organelle (ALGOS shap_attribution.py port)"
            .to_string(),
        contracts: vec![
            Contract {
                op: "kernel_weight".to_string(),
                description: "Shapley kernel weight; subset_size < feature_count, 1 <= feature_count <= 170".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"subset_size":{"type":"integer","minimum":0,"maximum":169},"feature_count":{"type":"integer","minimum":1,"maximum":170}},"required":["subset_size", "feature_count"]}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "exact_shapley".to_string(),
                description: "Exact Shapley value from value table; values length 2^feature_count, feature_index < feature_count <= 30, integers within 2^53".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"values":{"type":"array","minItems":2,"maxItems":100000,"items":{"type":"number"}},"feature_index":{"type":"integer","minimum":0,"maximum":29},"feature_count":{"type":"integer","minimum":1,"maximum":30}},"required":["values", "feature_index", "feature_count"]}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "mean_abs".to_string(),
                description: "Mean |SHAP| by feature from tensor; canonical feature_names, unique feature_names, 10000000 total feature-name text, tensor rows feature_names.len()+1 wide".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"tensor":{"type":"array","minItems":1,"maxItems":100000},"feature_names":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"string","minLength":1,"maxLength":4096}}},"required":["tensor", "feature_names"]}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "tree_tensor".to_string(),
                description: "XGBoost TreeSHAP tensor (optional dep, rejected); tree_tensor always rejected".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{},"required":[]}),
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
