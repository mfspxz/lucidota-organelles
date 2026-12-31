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

/// Wave104: bounded/masked error echo.
fn echo(s: &str) -> String {
    s.chars().take(64).map(|c| {
        if c.is_control() || matches!(c, '\u{00ad}' | '\u{061c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2064}' | '\u{feff}') { '?' } else { c }
    }).collect()
}
/// Wave104: canonical identity (<=4096 chars, no control/invisible/bidi).
fn canonical(s: &str) -> bool {
    !s.trim().is_empty() && s.trim() == s && s.chars().count() <= 4096
        && !s.chars().any(|c| c.is_control() || matches!(c, '\u{00ad}' | '\u{061c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2064}' | '\u{feff}'))
}

fn check_fields(input: &Value, allowed: &[&str]) -> Result<(), OrganelleError> {
    let obj = input
        .as_object()
        .ok_or_else(|| err("object input required"))?;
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
    let a = v.as_array().ok_or_else(|| err("number array required"))?;
    if a.len() > 100_000 {
        return Err(err("number array too large"));
    }
    a.iter()
        .map(|x| exact_f64(x).ok_or_else(|| err("finite numbers required")))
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
    // Scaled incremental mean: (x - m) overflows for opposite-signed huge
    // values though the mean is finite; weight each term instead.
    let mut m = 0.0;
    for (i, x) in xs.iter().enumerate() {
        let n = (i + 1) as f64;
        m = m * (i as f64 / n) + x / n;
    }
    m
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
                .ok_or_else(|| err("confounders must be a string array"))?;
            if list.len() > 100_000 {
                return Err(err("confounders too large"));
            }
            let mut seen = std::collections::HashSet::new();
            let mut out: Vec<String> = Vec::new();
            // Wave104: total identity-text budget (borrowed).
            let mut budget = 10_000_000usize;
            for c in list {
                let c = c
                    .as_str()
                    .filter(|c| identity_ok(c))
                    .ok_or_else(|| err("confounders must be non-blank strings"))?;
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
    let tname = input["treatment"]
        .as_str()
        .filter(|t| identity_ok(t))
        .ok_or_else(|| err("treatment required (non-blank string)"))?;
    let oname = input["outcome"]
        .as_str()
        .filter(|t| identity_ok(t))
        .ok_or_else(|| err("outcome required (non-blank string)"))?;
    if tname == oname {
        return Err(err("treatment and outcome must differ"));
    }
    confounders(input, tname, oname)?;
    let data = input["data"]
        .as_object()
        .ok_or_else(|| err("data must be an object of columns"))?;
    if data.len() > 100_000 || data.keys().any(|k| k.chars().count() > 4096) {
        return Err(err("data columns too large"));
    }
    let tcol = data
        .get(tname)
        .ok_or_else(|| err("treatment column missing"))?;
    let ycol = data
        .get(oname)
        .ok_or_else(|| err("outcome column missing"))?;
    let t = f64_list(tcol)?;
    let y = f64_list(ycol)?;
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
                    let list = v
                        .as_array()
                        .filter(|a| !a.is_empty() && a.len() <= 100_000)
                        .ok_or_else(|| err("methods must be a non-empty string array"))?;
                    let mut seen = std::collections::HashSet::new();
                    let mut out: Vec<String> = Vec::new();
                    let mut budget = 10_000_000usize;
                    for m in list {
                        let m = m
                            .as_str()
                            .filter(|m| identity_ok(m))
                            .ok_or_else(|| err("methods must be non-blank strings"))?;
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
                Some(v) => Some(
                    exact_f64(v)
                        .ok_or_else(|| err("ate_estimate must be a finite number or null"))?,
                ),
            };
            let passed = input["refutation_passed"]
                .as_bool()
                .ok_or_else(|| err("refutation_passed must be a boolean"))?;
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
                description: "Difference-in-means ATE + pstdev CI (effect_id uuid omitted)"
                    .to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"treatment":{"type":"string","minLength":1,"maxLength":4096},"outcome":{"type":"string","minLength":1,"maxLength":4096},"data":{"type":"object","additionalProperties":{"type":"array","maxItems":100000,"items":{"type":"number"}}},"confounders":{"type":"array","maxItems":100000,"items":{"type":"string","minLength":1,"maxLength":4096}}},"required":["treatment", "outcome", "data"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "heterogeneous".to_string(),
                description: "Overall heterogeneous effect".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"treatment":{"type":"string","minLength":1,"maxLength":4096},"outcome":{"type":"string","minLength":1,"maxLength":4096},"data":{"type":"object","additionalProperties":{"type":"array","maxItems":100000,"items":{"type":"number"}}},"confounders":{"type":"array","maxItems":100000,"items":{"type":"string","minLength":1,"maxLength":4096}}},"required":["treatment", "outcome", "data"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "refutation".to_string(),
                description: "Refutation suite verdicts".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"ate_estimate":{},"refutation_passed":{"type":"boolean"},"methods":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"string","minLength":1,"maxLength":4096}}},"required":["ate_estimate", "refutation_passed"]}),
                mutation_class: None,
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
