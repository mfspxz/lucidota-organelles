//! ref-algebra (codon `ag`) — port of pattern-analysis-10x/w6-algebra algebra (A35-A39)
//! (batch9 lane AA). ReadOnly, Proven.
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
#[allow(dead_code)]
fn f64_list(v: &Value) -> Result<Vec<f64>, OrganelleError> {
    v.as_array()
        .ok_or_else(|| err("number array required"))?
        .iter()
        .map(|x| {
            x.as_f64()
                .filter(|f| f.is_finite())
                .ok_or_else(|| err("finite numbers required"))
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
fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

pub mod contracts;
pub mod domains;
pub mod error;
pub mod formulas;
pub mod value;
use formulas::*;
use value::*;
/// Wave57: unknown/typo'd fields refused per op; provenance/scenario
/// present-but-mistyped values are errors, never silent defaults
/// (a typo'd provenance state must not downgrade to Claimed).
fn check_fields(input: &Value, allowed: &[&str], what: &str) -> Result<(), OrganelleError> {
    let obj = input.as_object().ok_or_else(|| {
        err(format!(
            "{what} input must be an object, got {}",
            shape(input)
        ))
    })?;
    for (k, v) in obj {
        if !allowed.contains(&k.as_str()) {
            return Err(err(format!(
                "unknown field {:?} in {what} input (value: {})",
                bounded(k),
                shape(v)
            )));
        }
    }
    Ok(())
}
fn is_invisible_format(c: char) -> bool {
    // Wave160: full extended set (U+2028/2029, U+2065, U+2800, U+E0001
    // lookalikes were canonical identities / leaked in echoes).
    matches!(c, '\u{00ad}' | '\u{034f}' | '\u{061c}' | '\u{115f}' | '\u{1160}'
        | '\u{17b4}' | '\u{17b5}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
        | '\u{2028}' | '\u{2029}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}'
        | '\u{2800}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}'
        | '\u{e0001}' | '\u{e0020}'..='\u{e007f}' | '\u{e0100}'..='\u{e01ef}')
}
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
fn bounded(s: &str) -> String {
    let mut out: String = s
        .chars()
        .take(64)
        .map(|c| {
            if c.is_control() || is_invisible_format(c) {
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
fn canonical_label(s: &str, max: usize) -> bool {
    !s.trim().is_empty()
        && s.trim() == s
        && s.chars().count() <= max
        && !s.chars().any(|c| c.is_control() || is_invisible_format(c))
}
/// Wave90: provenance is cloned into every term/gain input, so the
/// total cloned provenance bytes are budgeted before the loop.
fn prov_budget(input: &Value, count: usize) -> Result<(), OrganelleError> {
    if let Some(p) = input.get("provenance") {
        let detail = p
            .get("detail")
            .and_then(|v| v.as_str())
            .map_or(0, |s| s.len());
        let source = p
            .get("source")
            .and_then(|v| v.as_str())
            .map_or(0, |s| s.len());
        if (detail + source).saturating_mul(count.max(1)) > 1_000_000 {
            return Err(err("provenance too large for input count"));
        }
    }
    Ok(())
}
fn prov(input: &Value) -> Result<Provenance, OrganelleError> {
    if matches!(input.get("provenance"), Some(Value::Null)) {
        return Err(err("provenance must be an object, got null"));
    }
    let Some(p) = input.get("provenance") else {
        return Ok(Provenance {
            state: State::Claimed,
            source: "batch9 invocation".into(),
            detail: "".into(),
        });
    };
    check_fields(p, &["state", "source", "detail"], "provenance")?;
    let state = match p.get("state") {
        None => State::Claimed,
        Some(v) => serde_json::from_value(v.clone())
            .map_err(|e| err(format!("bad provenance state: {e}")))?,
    };
    let source = match p.get("source") {
        None => "batch9 invocation".to_string(),
        Some(v) => {
            let s = v.as_str().ok_or_else(|| {
                err(format!(
                    "provenance source must be a string, got {}",
                    shape(v)
                ))
            })?;
            if !canonical_label(s, 4096) {
                return Err(err("provenance source must be canonical, non-blank"));
            }
            s.to_string()
        }
    };
    let detail = match p.get("detail") {
        None => String::new(),
        Some(v) => {
            let s = v.as_str().ok_or_else(|| {
                err(format!(
                    "provenance detail must be a string, got {}",
                    shape(v)
                ))
            })?;
            // Wave124: cap counts chars (schema maxLength), and
            // control/bidi detail is refused.
            if s.chars().count() > 100_000
                || s.chars()
                    .any(|c| (c.is_control() && c != '\n' && c != '\t') || is_invisible_format(c))
            {
                return Err(err("provenance detail must be <=100000 chars, no controls"));
            }
            s.to_string()
        }
    };
    Ok(Provenance {
        state,
        source,
        detail,
    })
}
fn val_of(v: &Value, default_unit: &str) -> Result<Val, OrganelleError> {
    if let Some(n) = v.as_f64() {
        if !n.is_finite() {
            return Err(err("value must be finite"));
        }
        return Ok(Val::known(n, default_unit));
    }
    let val: Val = serde_json::from_value(v.clone())
        .map_err(|e| err(format!("bad Val: {}", bounded(&e.to_string()))))?;
    match &val {
        Val::Known { value, unit } => {
            if !value.is_finite() {
                return Err(err("Val value must be finite"));
            }
            if !canonical_label(unit, 256) {
                return Err(err("Val unit must be canonical, non-blank"));
            }
            // Wave124: an explicitly-unitted operand must carry the
            // unit the formula slot states (rides in USD is not
            // rides/day). Plain numbers adopt the slot unit.
            if unit != default_unit {
                return Err(err(format!(
                    "Val unit mismatch: expected {default_unit}, got {}",
                    bounded(unit)
                )));
            }
        }
        Val::NotKnown { reason, .. } => {
            if reason.trim() != reason
                || reason.trim().is_empty()
                || reason.chars().count() > 4096
                || reason
                    .chars()
                    .any(|c| c.is_control() || is_invisible_format(c))
            {
                return Err(err("Val reason must be canonical, non-blank, <=4096 chars"));
            }
        }
    }
    Ok(val)
}
fn val_of_any(v: &Value) -> Result<Val, OrganelleError> {
    // Plain numbers adopt a placeholder unit the caller relabels;
    // explicit Vals keep their own unit for the mismatch check.
    let unit = v
        .get("unit")
        .and_then(|u| u.as_str())
        .unwrap_or("unit")
        .to_string();
    val_of(v, &unit)
}
fn input_of(input: &Value, name: &str, unit: &str) -> Result<Input, OrganelleError> {
    // Wave160: missing/null/mistyped named distinctly, never collapsed.
    let v = match input.get(name) {
        None => return Err(err(format!("{name} missing (required)"))),
        Some(Value::Null) => return Err(err(format!("{name} must not be null"))),
        Some(v) if v.is_string() || v.is_boolean() || v.is_array() => {
            return Err(err(format!(
                "{name} must be a number or Val object, got {}",
                shape(v)
            )))
        }
        Some(v) => v,
    };
    Ok(Input {
        name: name.into(),
        val: val_of(v, unit)?,
        provenance: prov(input)?,
    })
}
fn scenario(input: &Value) -> Result<String, OrganelleError> {
    match input.get("scenario") {
        None => Ok("batch9".into()),
        Some(v) => {
            let s = v
                .as_str()
                .ok_or_else(|| err(format!("scenario must be a string, got {}", shape(v))))?;
            if !canonical_label(s, 256) {
                return Err(err("scenario must be canonical, non-blank, <=256 chars"));
            }
            Ok(s.to_string())
        }
    }
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "base_viability" => {
            check_fields(
                input,
                &[
                    "rides",
                    "fare",
                    "rent_day",
                    "licence_day",
                    "labour_day",
                    "energy_day",
                    "provenance",
                    "scenario",
                ],
                "base_viability",
            )?;
            let inputs = BaseViabilityInputs::new(
                input_of(input, "rides", "rides/day")?,
                input_of(input, "fare", "CAD/ride")?,
                input_of(input, "rent_day", "CAD/day")?,
                input_of(input, "licence_day", "CAD/day")?,
                input_of(input, "labour_day", "CAD/day")?,
                input_of(input, "energy_day", "CAD/day")?,
            )
            .map_err(|e| err(e.to_string()))?;
            let r = base_viability(&inputs, &scenario(input)?);
            Ok(serde_json::json!({"v_day": r.output.v_day,
                "rides_break_even": r.output.rides_break_even,
                "computation": r.computation}))
        }
        "tour_score" => {
            check_fields(input, &["terms", "provenance", "scenario"], "tour_score")?;
            let terms_v = match input.get("terms") {
                None => return Err(err("terms missing (required)")),
                Some(Value::Null) => return Err(err("terms must not be null")),
                Some(v) => v
                    .as_array()
                    .ok_or_else(|| err(format!("terms must be an array, got {}", shape(v))))?,
            };
            if terms_v.len() > 10_000 {
                return Err(err("terms exceeds 10000 entries"));
            }
            prov_budget(input, terms_v.len() * 2)?;
            let mut terms = Vec::new();
            let mut seen_names = std::collections::HashSet::new();
            for t in terms_v {
                check_fields(t, &["name", "weight", "x"], "tour term")?;
                let name = t["name"].as_str().unwrap_or("").to_string();
                if !canonical_label(&name, 256) || !seen_names.insert(name.clone()) {
                    return Err(err("term names must be canonical and unique"));
                }
                if t.get("x").is_none() {
                    return Err(err("term x missing (required)"));
                }
                if matches!(t.get("x"), Some(Value::Null)) {
                    return Err(err("term x must not be null"));
                }
                let weight = domains::Fraction::new(
                    match t.get("weight") {
                        None => return Err(err("term weight missing (required)")),
                        Some(Value::Null) => return Err(err("term weight must not be null")),
                        Some(v) => v.as_f64().ok_or_else(|| {
                            err(format!("term weight must be a number, got {}", shape(v)))
                        })?,
                    },
                    &format!("w_{name}"),
                )
                .map_err(|e| err(e.to_string()))?;
                terms.push(TourTerm {
                    name: name.clone(),
                    weight,
                    weight_provenance: prov(input)?,
                    x: Input {
                        name,
                        val: val_of(&t["x"], "fraction")?,
                        provenance: prov(input)?,
                    },
                });
            }
            let inputs = TourScoreInputs::new(terms).map_err(|e| err(e.to_string()))?;
            let r = tour_score(&inputs, &scenario(input)?);
            Ok(serde_json::json!({"score": r.output.score,
                "computation": r.computation}))
        }
        "risk" => {
            check_fields(
                input,
                &[
                    "l",
                    "s",
                    "e",
                    "m",
                    "stop_at",
                    "mitigate_at",
                    "provenance",
                    "scenario",
                ],
                "risk",
            )?;
            let inputs = RiskInputs::new(
                input_of(input, "l", "ordinal")?,
                input_of(input, "s", "ordinal")?,
                input_of(input, "e", "fraction")?,
                input_of(input, "m", "fraction")?,
            )
            .map_err(|e| err(e.to_string()))?;
            // Wave57: both thresholds absent keeps the file-example
            // decision; exactly one present (or a mistyped one) must
            // not silently fall back to it.
            let thresholds = match (input.get("stop_at"), input.get("mitigate_at")) {
                (None, None) => RiskThresholds::file_example(),
                (Some(stop_v), Some(mit_v)) => {
                    let stop = stop_v.as_f64().filter(|f| f.is_finite()).ok_or_else(|| {
                        err(format!(
                            "stop_at must be a finite number, got {}",
                            shape(stop_v)
                        ))
                    })?;
                    let mit = mit_v.as_f64().filter(|f| f.is_finite()).ok_or_else(|| {
                        err(format!(
                            "mitigate_at must be a finite number, got {}",
                            shape(mit_v)
                        ))
                    })?;
                    RiskThresholds::new(stop, mit, prov(input)?).map_err(|e| err(e.to_string()))?
                }
                _ => return Err(err("stop_at and mitigate_at must be supplied together")),
            };
            let r = risk(&inputs, &thresholds, &scenario(input)?);
            Ok(serde_json::json!({"r": r.output.r,
                "r_mitigated": r.output.r_mitigated, "band": r.output.band,
                "computation": r.computation}))
        }
        "accumulation" => {
            check_fields(
                input,
                &[
                    "gains",
                    "cap_stat",
                    "cap_total",
                    "ev_unit",
                    "provenance",
                    "scenario",
                ],
                "accumulation",
            )?;
            let gains_v = match input.get("gains") {
                None => return Err(err("gains missing (required)")),
                Some(Value::Null) => return Err(err("gains must not be null")),
                Some(v) => v
                    .as_array()
                    .ok_or_else(|| err(format!("gains must be an array, got {}", shape(v))))?,
            };
            if gains_v.len() > 10_000 {
                return Err(err("gains exceeds 10000 entries"));
            }
            prov_budget(input, gains_v.len() + 2)?;
            // Wave124: ev_unit is required and stated first; caps
            // carry the stock unit, gains the flow unit ev_unit/day.
            let ev_unit = match input.get("ev_unit") {
                Some(u) => {
                    let s = u.as_str().ok_or_else(|| {
                        err(format!("ev_unit must be a string, got {}", shape(u)))
                    })?;
                    if !canonical_label(s, 256) {
                        return Err(err("ev_unit must be canonical, non-blank"));
                    }
                    s.to_string()
                }
                None => return Err(err("ev_unit missing (required)")),
            };
            let flow_unit = format!("{ev_unit}/day");
            let mut gains = Vec::new();
            for (i, g) in gains_v.iter().enumerate() {
                gains.push(Input {
                    name: format!("gain_{i}"),
                    val: val_of(g, &flow_unit)?,
                    provenance: prov(input)?,
                });
            }
            let inputs = AccumulationInputs::new(
                gains,
                input_of(input, "cap_stat", &ev_unit)?,
                input_of(input, "cap_total", &ev_unit)?,
                &ev_unit,
            )
            .map_err(|e| err(e.to_string()))?;
            let r = accumulation(&inputs, &scenario(input)?);
            Ok(serde_json::json!({"final_ev": r.output.final_ev,
                "total": r.output.total, "cap_check": r.output.cap_check,
                "steps_capped": r.output.steps_capped,
                "steps_unknown": r.output.steps_unknown,
                "series": r.output.series, "computation": r.computation}))
        }
        "val_op" => {
            check_fields(input, &["a", "b", "op", "unit"], "val_op")?;
            for k in ["a", "b"] {
                match input.get(k) {
                    None => return Err(err(format!("{k} missing (required)"))),
                    Some(Value::Null) => return Err(err(format!("{k} must not be null"))),
                    _ => {}
                }
            }
            // Explicit operand units are checked against the stated
            // unit below (add/sub/min); mul/div state a result unit.
            let a = val_of_any(&input["a"])?;
            let b = val_of_any(&input["b"])?;
            let unit = match input.get("unit") {
                None => return Err(err("unit missing (required)")),
                Some(v) => {
                    let s = v
                        .as_str()
                        .ok_or_else(|| err(format!("unit must be a string, got {}", shape(v))))?;
                    if !canonical_label(s, 256) {
                        return Err(err("unit must be canonical, non-blank"));
                    }
                    s
                }
            };
            let op_name = match input.get("op") {
                None => return Err(err("op missing (required)")),
                Some(v) => v
                    .as_str()
                    .ok_or_else(|| err(format!("op must be a string, got {}", shape(v))))?,
            };
            // Wave90: add/sub/min across mismatched units (or
            // relabelling plain numbers) is refused, not computed.
            // Wave160: mul/div also refuse silently relabelling
            // explicit operand units to the stated unit.
            if matches!(op_name, "add" | "sub" | "min" | "mul" | "div") {
                // Plain numbers adopt the stated unit (pinned);
                // explicitly-unitted operands must agree with it.
                let explicit = |v: &Value| v.as_object().map(|_| ()).is_some();
                let ua = if explicit(&input["a"]) {
                    a.unit()
                } else {
                    Some(unit)
                };
                let ub = if explicit(&input["b"]) {
                    b.unit()
                } else {
                    Some(unit)
                };
                if let (Some(ua), Some(ub)) = (ua, ub) {
                    if ua != ub || ua != unit {
                        return Err(err("unit mismatch for val_op"));
                    }
                }
            }
            let out = match op_name {
                "add" => a.add(&b, unit),
                "sub" => a.sub(&b, unit),
                "mul" => a.mul(&b, unit),
                "div" => a.div(&b, unit),
                "min" => a.min_with(&b, unit),
                other => return Err(err(format!("unknown val_op {}", bounded(other)))),
            };
            Ok(serde_json::json!({"result": out,
                "suggested_action": out.kind().map(|k| k.suggested_action())}))
        }
        "contracts" => {
            check_fields(input, &[], "contracts")?;
            Ok(serde_json::json!({
            "contracts": contracts::all_contracts(),
            "formula_version": FORMULA_VERSION}))
        }
        _ => Err(OrganelleError::not_found(format!(
            "unknown op {}",
            bounded(op)
        ))),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "algebra".to_string(), codon: "ag".to_string(),
        version: "1.0.0".to_string(), description: "Reference algebra primitives BaseViability/TourScore/Risk/Accumulation/Val (w6-algebra port)".to_string(),
        contracts: vec![
            Contract { op: "base_viability".to_string(), description: "V_day = rides*fare - costs; strict invisible/missing-null-mistyped handling".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,
                    "required":["rides","fare","rent_day","licence_day","labour_day","energy_day"],
                    "properties":{"rides":{},"fare":{},"rent_day":{},"licence_day":{},"labour_day":{},"energy_day":{},"provenance":{"type":"object","additionalProperties":false,"properties":{"state":{"enum":["proven","claimed","unknown","refuted","unobserved","decision"]},"source":{"type":"string","maxLength":4096},"detail":{"type":"string","maxLength":100000}}},"scenario":{"type":"string","maxLength":256}}}),
                mutation_class: Some(MutationClass::ReadOnly), required_capability: None },
            Contract { op: "tour_score".to_string(), description: "Score = sum(w_i*x_i); strict invisible/missing-null-mistyped handling".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,
                    "required":["terms"],
                    "properties":{"terms":{"type":"array","maxItems":10000,"items":{"type":"object","additionalProperties":false,"required":["name","weight","x"],"properties":{"name":{"type":"string","maxLength":256},"weight":{"type":"number","minimum":0,"maximum":1},"x":{}}}},"provenance":{"type":"object","additionalProperties":false,"properties":{"state":{"enum":["proven","claimed","unknown","refuted","unobserved","decision"]},"source":{"type":"string","maxLength":4096},"detail":{"type":"string","maxLength":100000}}},"scenario":{"type":"string","maxLength":256}}}),
                mutation_class: Some(MutationClass::ReadOnly), required_capability: None },
            Contract { op: "risk".to_string(), description: "R = L*S*E, R_mitigated, band; strict invisible/missing-null-mistyped handling".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,
                    "required":["l","s","e","m"],
                    "properties":{"l":{},"s":{},"e":{},"m":{},"stop_at":{"type":"number"},"mitigate_at":{"type":"number"},"provenance":{"type":"object","additionalProperties":false,"properties":{"state":{"enum":["proven","claimed","unknown","refuted","unobserved","decision"]},"source":{"type":"string","maxLength":4096},"detail":{"type":"string","maxLength":100000}}},"scenario":{"type":"string","maxLength":256}}}),
                mutation_class: Some(MutationClass::ReadOnly), required_capability: None },
            Contract { op: "accumulation".to_string(), description: "EV capped accumulation + cap check; strict invisible/missing-null-mistyped handling".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,
                    "required":["gains","cap_stat","cap_total","ev_unit"],
                    "properties":{"gains":{"type":"array","maxItems":10000,"items":{}},"cap_stat":{},"cap_total":{},"ev_unit":{"type":"string","maxLength":256},"provenance":{"type":"object","additionalProperties":false,"properties":{"state":{"enum":["proven","claimed","unknown","refuted","unobserved","decision"]},"source":{"type":"string","maxLength":4096},"detail":{"type":"string","maxLength":100000}}},"scenario":{"type":"string","maxLength":256}}}),
                mutation_class: Some(MutationClass::ReadOnly), required_capability: None },
            Contract { op: "val_op".to_string(), description: "Val arithmetic with unknown propagation; strict invisible/missing-null-mistyped handling".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,
                    "required":["a","b","op","unit"],
                    "properties":{"a":{},"b":{},"op":{"enum":["add","sub","mul","div","min"]},"unit":{"type":"string","maxLength":256}}}),
                mutation_class: Some(MutationClass::ReadOnly), required_capability: None },
            Contract { op: "contracts".to_string(), description: "Machine-readable formula contracts; strict invisible/missing-null-mistyped handling".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":[],"properties":{}}),
                mutation_class: Some(MutationClass::ReadOnly), required_capability: None },
        ],
        authority: Authority { mutation_class: MutationClass::ReadOnly,
            declared_valence: Valence::Proven, required_capability: None,
            granted_capabilities: vec![] },
        transports: Transport::all().to_vec(),
        receipt_policy: ReceiptPolicy { content_addressed: true,
            algorithm: RECEIPT_ALGORITHM.to_string(), chain: true },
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
