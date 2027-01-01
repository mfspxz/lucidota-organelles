//! ref-fisher (codon `fi`) — exact port of
//! remote-migrations/diogenes/ALGOS/fisher_localization.py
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

/// Wave134: extended invisible set (variation selectors incl.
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
/// Wave134: name the actual JSON shape; non-object inputs and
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
/// Wave134: missing vs null vs mistyped are distinct error classes.
fn field<'a>(input: &'a Value, key: &str) -> Result<&'a Value, OrganelleError> {
    input
        .get(key)
        .ok_or_else(|| err(format!("{key}: missing required field")))
}
#[allow(dead_code)]
fn req_array<'a>(input: &'a Value, key: &str) -> Result<&'a Vec<Value>, OrganelleError> {
    let v = field(input, key)?;
    v.as_array()
        .ok_or_else(|| err(format!("{key}: expected array, got {}", shape(v))))
}
#[allow(dead_code)]
fn f64_list(v: &Value, name: &str) -> Result<Vec<f64>, OrganelleError> {
    let arr = v
        .as_array()
        .ok_or_else(|| err(format!("{name}: expected array, got {}", shape(v))))?;
    arr.iter()
        .enumerate()
        .map(|(i, x)| {
            if x.as_u64().is_some_and(|u| u > (1u64 << 53))
                || x.as_i64().is_some_and(|i| i.unsigned_abs() > (1u64 << 53))
            {
                return Err(err(format!(
                    "{name}[{i}]: integer beyond exact f64 range (2^53)"
                )));
            }
            x.as_f64().filter(|f| f.is_finite()).ok_or_else(|| {
                err(format!(
                    "{name}[{i}]: expected finite number, got {}",
                    shape(x)
                ))
            })
        })
        .collect()
}
#[allow(dead_code)]
fn num(input: &Value, key: &str) -> Result<f64, OrganelleError> {
    let v = field(input, key)?;
    // Integers beyond 2^53 round through f64; reject rather than
    // silently accept the rounded value.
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
    let a = f64_list(v, "point")?;
    if a.len() != 2 {
        return Err(err("point must be [x, y]"));
    }
    Ok((a[0], a[1]))
}

fn check_keys(input: &Value, allowed: &[&str]) -> Result<(), OrganelleError> {
    let obj = input
        .as_object()
        .ok_or_else(|| err(format!("object input required, got {}", shape(input))))?;
    if let Some(k) = obj.keys().find(|k| !allowed.contains(&k.as_str())) {
        return Err(err(format!("unknown field {}", echo(k))));
    }
    Ok(())
}

fn check_beam_inputs(theta: f64, center: f64, width: f64) -> Result<(), OrganelleError> {
    if !theta.is_finite() || !center.is_finite() || !width.is_finite() {
        return Err(err("finite numbers required"));
    }
    if width <= 0.0 {
        return Err(err("width must be positive"));
    }
    Ok(())
}
fn scaled_z(theta: f64, center: f64, width: f64) -> f64 {
    // theta-center can overflow while (theta-center)/width is modest.
    let diff = theta - center;
    if diff.is_finite() {
        diff / width
    } else {
        theta / width - center / width
    }
}
pub fn gaussian_beam(theta: f64, center: f64, width: f64) -> Result<f64, OrganelleError> {
    check_beam_inputs(theta, center, width)?;
    let z = scaled_z(theta, center, width);
    // |z| >= 40: exp(-z^2/2) underflows to 0 anyway; avoids inf*inf NaN paths.
    if !z.is_finite() || z.abs() >= 40.0 {
        return Ok(0.0);
    }
    Ok((-0.5 * z * z).exp())
}
pub fn fisher_score(theta: f64, center: f64, width: f64, eps: f64) -> Result<f64, OrganelleError> {
    check_beam_inputs(theta, center, width)?;
    if !eps.is_finite() || eps <= 0.0 || eps > 1.0 {
        return Err(err("eps out of range"));
    }
    let intensity = gaussian_beam(theta, center, width)?.max(eps);
    // (theta-center)/width^2 == z/width: avoids width^2 over/underflow.
    let z = scaled_z(theta, center, width);
    let factor = z / width;
    let score = intensity * factor * factor;
    if !score.is_finite() {
        return Err(err("score out of range"));
    }
    Ok(score)
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "beam" => {
            check_keys(input, &["theta", "center", "width"])?;
            Ok(serde_json::json!({"intensity": gaussian_beam(
            num(input, "theta")?, num(input, "center")?, num(input, "width")?)?}))
        }
        "score" => {
            check_keys(input, &["theta", "center", "width", "eps"])?;
            // Optional eps parsed first (wave65): mistyped eps must not
            // be masked by required-field errors.
            let eps = num_or(input, "eps", 1e-12)?;
            Ok(serde_json::json!({"score": fisher_score(
            num(input, "theta")?, num(input, "center")?, num(input, "width")?,
            eps)?}))
        }
        "best_angle" => {
            check_keys(input, &["candidates", "center", "width"])?;
            // Wave99: scalars parsed first (mistyped center/width must
            // not be masked by candidate errors) and cap checked before
            // converting candidates.
            let (center, width) = (num(input, "center")?, num(input, "width")?);
            let cands_arr = req_array(input, "candidates")?;
            if cands_arr.len() > 100_000 {
                return Err(err("candidates out of range"));
            }
            if cands_arr.is_empty() {
                return Err(err("candidates required"));
            }
            let cands = f64_list(&input["candidates"], "candidates")?;
            let mut best = cands[0];
            let mut best_key = (
                fisher_score(best, center, width, 1e-12)?,
                -scaled_z(best, center, width).abs(),
            );
            for t in &cands[1..] {
                let key = (
                    fisher_score(*t, center, width, 1e-12)?,
                    -scaled_z(*t, center, width).abs(),
                );
                if key > best_key {
                    best = *t;
                    best_key = key;
                }
            }
            Ok(
                serde_json::json!({"theta": if best == 0.0 { 0.0 } else { best },
                "score": best_key.0}),
            )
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
        name: "fisher".to_string(),
        codon: "fi".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference Fisher localization organelle (ALGOS fisher_localization.py port)"
            .to_string(),
        contracts: vec![
            Contract {
                op: "beam".to_string(),
                description: "Gaussian beam intensity".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["theta","center","width"],"properties":{"theta":{"type":"number","description":"finite (handler-enforced)"},"center":{"type":"number","description":"finite (handler-enforced)"},"width":{"type":"number","minimum":0,"description":"finite > 0 (handler-enforced exclusive bound)"}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "score".to_string(),
                description: "Fisher score".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["theta","center","width"],"properties":{"theta":{"type":"number","description":"finite (handler-enforced)"},"center":{"type":"number","description":"finite (handler-enforced)"},"width":{"type":"number","minimum":0,"description":"finite > 0 (handler-enforced exclusive bound)"},"eps":{"type":"number","minimum":0,"maximum":1,"description":"finite in (0,1], default 1e-12 (handler-enforced)"}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "best_angle".to_string(),
                description: "Candidate maximizing Fisher score".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["candidates","center","width"],"properties":{"candidates":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"number"},"description":"finite numbers, integers within 2^53 exact range (handler-enforced)"},"center":{"type":"number","description":"finite (handler-enforced)"},"width":{"type":"number","minimum":0,"description":"finite > 0 (handler-enforced exclusive bound)"}}}),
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
