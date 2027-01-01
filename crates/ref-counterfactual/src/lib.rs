//! ref-counterfactual (codon `cf`) — exact port of
//! remote-migrations/diogenes/ALGOS/counterfactual_effects.py
//! (batch5 lane R). ReadOnly, Proven.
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
/// Wave104: canonical identity (<=4096 chars, no control/invisible/bidi).
fn canonical(s: &str) -> bool {
    !s.trim().is_empty()
        && s.trim() == s
        && s.chars().count() <= 4096
        && !s.chars().any(|c| c.is_control() || is_invisible(c))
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

fn exact_f64(v: &Value) -> Option<f64> {
    // Integers beyond 2^53 round through f64; reject instead of laundering.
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
fn identity_ok(s: &str) -> bool {
    // Wave104: canonical identity; control/invisible/bidi
    // lookalikes evaded collision checks and split identities.
    canonical(s)
}
fn norm0(v: f64) -> f64 {
    if v == 0.0 {
        0.0
    } else {
        v
    }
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
            exact_f64(x).ok_or_else(|| {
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

fn mean(xs: &[f64]) -> f64 {
    // Wave144: incremental weighted mean lost cancelling terms
    // ([1,1e16,-1e16] gave -0.5, true 1/3). Max-scaled Neumaier sum.
    let scale = xs.iter().map(|v| v.abs()).fold(0.0f64, f64::max);
    if scale == 0.0 {
        return 0.0;
    }
    let mut sum = 0.0f64;
    let mut comp = 0.0f64;
    for x in xs {
        let term = x / scale;
        let t = sum + term;
        if sum.abs() >= term.abs() {
            comp += (sum - t) + term;
        } else {
            comp += (term - t) + sum;
        }
        sum = t;
    }
    ((sum + comp) / xs.len() as f64) * scale
}
fn pstdev(xs: &[f64]) -> f64 {
    if xs.len() <= 1 {
        return 0.0;
    }
    // Scale by max |x| first: deviations v-m overflow for huge opposite
    // signs though the spread itself is finite.
    let scale = xs.iter().map(|v| v.abs()).fold(0.0f64, f64::max);
    if scale == 0.0 {
        return 0.0;
    }
    let scaled: Vec<f64> = xs.iter().map(|v| v / scale).collect();
    let m = mean(&scaled);
    let var = scaled.iter().map(|v| (v - m).powi(2)).sum::<f64>() / xs.len() as f64;
    scale * var.sqrt()
}
fn confounders_shape(input: &Value) -> Result<Vec<String>, OrganelleError> {
    match input.get("confounders") {
        None => Ok(Vec::new()),
        Some(v) => {
            let list = v
                .as_array()
                .ok_or_else(|| err(format!("confounders must be an array, got {}", shape(v))))?;
            if list.len() > 100_000 {
                return Err(err("confounders too large"));
            }
            let mut seen = std::collections::HashSet::new();
            let mut out: Vec<String> = Vec::new();
            // Wave104: total identity-text budget (borrowed).
            let mut budget = 10_000_000usize;
            for (i, c) in list.iter().enumerate() {
                let c = c.as_str().ok_or_else(|| {
                    err(format!(
                        "confounders[{i}] must be a string, got {}",
                        shape(c)
                    ))
                })?;
                if !identity_ok(c) {
                    return Err(err(format!(
                        "confounders[{i}] must be a canonical non-blank string"
                    )));
                }
                budget = budget
                    .checked_sub(c.len())
                    .ok_or_else(|| err("total confounder text exceeds 10000000 budget"))?;
                if !seen.insert(c.to_string()) {
                    return Err(err("confounders must be unique"));
                }
                out.push(c.to_string());
            }
            Ok(out)
        }
    }
}
fn confounders(input: &Value, tname: &str, oname: &str) -> Result<Vec<String>, OrganelleError> {
    let out = confounders_shape(input)?;
    if out.iter().any(|c| c == tname || c == oname) {
        return Err(err("confounder collides with treatment/outcome"));
    }
    Ok(out)
}
type Estimate = (Option<f64>, Option<(f64, f64)>);
fn estimate(input: &Value) -> Result<Estimate, OrganelleError> {
    // Optional confounders shape first: mistyped optionals must not be
    // masked by missing required fields.
    confounders_shape(input)?;
    let tname = field(input, "treatment")?.as_str().ok_or_else(|| {
        err(format!(
            "treatment must be a string, got {}",
            shape(&input["treatment"])
        ))
    })?;
    if !identity_ok(tname) {
        return Err(err("treatment must be a canonical non-blank string"));
    }
    let oname = field(input, "outcome")?.as_str().ok_or_else(|| {
        err(format!(
            "outcome must be a string, got {}",
            shape(&input["outcome"])
        ))
    })?;
    if !identity_ok(oname) {
        return Err(err("outcome must be a canonical non-blank string"));
    }
    if tname == oname {
        return Err(err("treatment and outcome must differ"));
    }
    confounders(input, tname, oname)?;
    let data = field(input, "data")?.as_object().ok_or_else(|| {
        err(format!(
            "data must be an object of columns, got {}",
            shape(&input["data"])
        ))
    })?;
    if data.len() > 100_000 || data.keys().any(|k| k.chars().count() > 4096) {
        return Err(err("data columns too large"));
    }
    let tcol = data
        .get(tname)
        .ok_or_else(|| err("treatment column missing"))?;
    let ycol = data
        .get(oname)
        .ok_or_else(|| err("outcome column missing"))?;
    // Wave144: extra columns were ignored even when mistyped,
    // although the schema declares every column a number array.
    for (k, col) in data {
        if k != tname && k != oname {
            f64_list_named(col, &format!("data.{}", echo(k)))?;
        }
    }
    let t = f64_list_named(tcol, &format!("data.{tname}"))?;
    let y = f64_list_named(ycol, &format!("data.{oname}"))?;
    if t.len() != y.len() {
        return Err(err("treatment/outcome length mismatch"));
    }
    if t.iter().any(|v| *v != 0.0 && *v != 1.0) {
        return Err(err("treatment values must be binary 0/1"));
    }
    if t.is_empty() {
        return Ok((None, None));
    }
    let yt: Vec<f64> = t
        .iter()
        .zip(&y)
        .filter(|(tt, _)| **tt == 1.0)
        .map(|(_, yy)| *yy)
        .collect();
    let yc: Vec<f64> = t
        .iter()
        .zip(&y)
        .filter(|(tt, _)| **tt == 0.0)
        .map(|(_, yy)| *yy)
        .collect();
    if yt.is_empty() || yc.is_empty() {
        return Ok((None, None));
    }
    let ate = mean(&yt) - mean(&yc);
    let spread = pstdev(&y);
    let (lo, hi) = (ate - spread, ate + spread);
    if !ate.is_finite() || !spread.is_finite() || !lo.is_finite() || !hi.is_finite() {
        return Err(err("estimate not finite"));
    }
    Ok((Some(norm0(ate)), Some((norm0(lo), norm0(hi)))))
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "estimate" => {
            check_fields(input, &["treatment", "outcome", "data", "confounders"])?;
            let (ate, ci) = estimate(input)?;
            Ok(
                serde_json::json!({"treatment": input["treatment"], "outcome": input["outcome"],
                "confounders": confounders(input,
                    input["treatment"].as_str().unwrap_or(""),
                    input["outcome"].as_str().unwrap_or(""))?,
                "ate_estimate": ate,
                "ate_confidence_interval": ci.map(|(a, b)| serde_json::json!([a, b])),
                "refutation_passed": ate.is_some(),
                "refutation_methods": ["placebo_treatment", "data_subset", "random_common_cause"],
                "heterogeneous_effects": {}}),
            )
        }
        "heterogeneous" => {
            check_fields(input, &["treatment", "outcome", "data", "confounders"])?;
            let (ate, _) = estimate(input)?;
            Ok(serde_json::json!({"overall": ate}))
        }
        "refutation" => {
            check_fields(input, &["ate_estimate", "refutation_passed", "methods"])?;
            // Optional methods first: mistyped optional not masked by
            // missing required fields.
            let methods: Vec<String> = match input.get("methods") {
                None => vec![
                    "placebo_treatment".into(),
                    "data_subset".into(),
                    "random_common_cause".into(),
                ],
                Some(v) => {
                    let list = v.as_array().ok_or_else(|| {
                        err(format!("methods must be an array, got {}", shape(v)))
                    })?;
                    if list.is_empty() || list.len() > 100_000 {
                        return Err(err("methods must be a non-empty array <=100000"));
                    }
                    let mut seen = std::collections::HashSet::new();
                    let mut out: Vec<String> = Vec::new();
                    let mut budget = 10_000_000usize;
                    for (i, m) in list.iter().enumerate() {
                        let m = m.as_str().ok_or_else(|| {
                            err(format!("methods[{i}] must be a string, got {}", shape(m)))
                        })?;
                        if !identity_ok(m) {
                            return Err(err(format!(
                                "methods[{i}] must be a canonical non-blank string"
                            )));
                        }
                        budget = budget
                            .checked_sub(m.len())
                            .ok_or_else(|| err("total method text exceeds 10000000 budget"))?;
                        if !seen.insert(m.to_string()) {
                            return Err(err("methods must be unique"));
                        }
                        out.push(m.to_string());
                    }
                    out
                }
            };
            let ate = match input.get("ate_estimate") {
                None => return Err(err("ate_estimate required")),
                Some(v) if v.is_null() => None,
                Some(v) => Some(exact_f64(v).ok_or_else(|| {
                    err(format!(
                        "ate_estimate must be a finite number or null, got {}",
                        shape(v)
                    ))
                })?),
            };
            let passed = field(input, "refutation_passed")?
                .as_bool()
                .ok_or_else(|| {
                    err(format!(
                        "refutation_passed must be a boolean, got {}",
                        shape(&input["refutation_passed"])
                    ))
                })?;
            let ok = ate.is_some() && passed;
            let mut out = serde_json::Map::new();
            for m in methods {
                out.insert(m, Value::Bool(ok));
            }
            Ok(Value::Object(out))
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
        name: "counterfactual".to_string(),
        codon: "cf".to_string(),
        version: "1.0.0".to_string(),
        description:
            "Reference counterfactual effects organelle (ALGOS counterfactual_effects.py port)"
                .to_string(),
        contracts: vec![
            Contract {
                op: "estimate".to_string(),
                description: "Difference-in-means ATE + pstdev CI (effect_id uuid omitted); treatment != outcome, canonical unique confounders, 10000000 total confounder text, binary 0/1 treatment, equal-length treatment/outcome columns, all data columns validated, integers within 2^53"
                    .to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"treatment":{"type":"string","minLength":1,"maxLength":4096},"outcome":{"type":"string","minLength":1,"maxLength":4096},"data":{"type":"object","additionalProperties":{"type":"array","maxItems":100000,"items":{"type":"number"}}},"confounders":{"type":"array","maxItems":100000,"items":{"type":"string","minLength":1,"maxLength":4096}}},"required":["treatment", "outcome", "data"]}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "heterogeneous".to_string(),
                description: "Overall heterogeneous effect; treatment != outcome, canonical unique confounders, binary 0/1 treatment, equal-length treatment/outcome columns, all data columns validated, integers within 2^53".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"treatment":{"type":"string","minLength":1,"maxLength":4096},"outcome":{"type":"string","minLength":1,"maxLength":4096},"data":{"type":"object","additionalProperties":{"type":"array","maxItems":100000,"items":{"type":"number"}}},"confounders":{"type":"array","maxItems":100000,"items":{"type":"string","minLength":1,"maxLength":4096}}},"required":["treatment", "outcome", "data"]}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "refutation".to_string(),
                description: "Refutation suite verdicts; ate_estimate number or null, integers within 2^53, canonical unique methods".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"ate_estimate":{"description":"ate_estimate number or null; integers within 2^53"},"refutation_passed":{"type":"boolean"},"methods":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"string","minLength":1,"maxLength":4096}}},"required":["ate_estimate", "refutation_passed"]}),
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
