//! ref-serpentina (codon `sr`) — exact port of
//! remote-migrations/diogenes/ALGOS/serpentina_self_righting.py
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
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "assess" => {
            check_keys(
                input,
                &[
                    "length",
                    "width",
                    "height",
                    "mass",
                    "b",
                    "k",
                    "neck_lever",
                    "max_index",
                ],
            )?;
            let (l, w, h, m) = (
                num(input, "length")?,
                num(input, "width")?,
                num(input, "height")?,
                num(input, "mass")?,
            );
            // Optionals parsed before dimension validation (wave64):
            // a mistyped optional must not be masked by a dimension error.
            let b = num_or(input, "b", 1.0 / 3.0)?;
            let k = num_or(input, "k", 0.35)?;
            let lever = num_or(input, "neck_lever", 1.0)?;
            let max_index = num_or(input, "max_index", 10.0)?;
            if l.min(w).min(h) <= 0.0 {
                return Err(err("dimensions must be positive"));
            }
            if m <= 0.0 || lever <= 0.0 {
                return Err(err("mass and neck_lever must be positive"));
            }
            if b < 0.0 || k < 0.0 {
                return Err(err("b and k must be non-negative"));
            }
            if max_index <= 0.0 {
                return Err(err("max_index must be positive"));
            }
            // Log/scaled forms: the naive products overflow to inf (JSON
            // null) or underflow to 0 for huge/tiny equal dimensions,
            // whose true indices are exactly 1.
            let sphericity = ((w.ln() + h.ln() - 2.0 * l.ln()) / 3.0).exp();
            let s = l.max(w).max(h);
            let flatness = (l / s + w / s) / (2.0 * (h / s));
            // Direct terms can be +/-inf cancelling exactly (huge b,k);
            // fall back to a scaled exponent instead of rejecting.
            let (tb, tk) = (b * m.ln(), k * flatness);
            let exponent = if tb.is_finite() && tk.is_finite() {
                tb + tk - lever.ln()
            } else {
                let scale = b.max(k);
                scale * ((b / scale) * m.ln() + (k / scale) * flatness) - lever.ln()
            };
            let righting = exponent.exp();
            if !sphericity.is_finite()
                || sphericity == 0.0
                || !flatness.is_finite()
                || !righting.is_finite()
                || righting == 0.0
            {
                return Err(err("indices out of finite range"));
            }
            Ok(serde_json::json!({"sphericity_index": sphericity,
                "flatness_index": flatness, "righting_time_index": righting,
                "recovery_priority": (righting / max_index).clamp(0.0, 1.0)}))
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
        name: "serpentina".to_string(),
        codon: "sr".to_string(),
        version: "1.0.0".to_string(),
        description:
            "Reference serpentina self-righting organelle (ALGOS serpentina_self_righting.py port)"
                .to_string(),
        contracts: vec![Contract {
            op: "assess".to_string(),
            description:
                "Sphericity/flatness/righting-time/recovery-priority (labelled composition)"
                    .to_string(),
            input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["length","width","height","mass"],"properties":{"length":{"type":"number","minimum":0,"description":"finite > 0 (handler-enforced exclusive bound)"},"width":{"type":"number","minimum":0,"description":"finite > 0 (handler-enforced exclusive bound)"},"height":{"type":"number","minimum":0,"description":"finite > 0 (handler-enforced exclusive bound)"},"mass":{"type":"number","minimum":0,"description":"finite > 0 (handler-enforced exclusive bound)"},"b":{"type":"number","minimum":0,"description":"finite >= 0, default 1/3 (handler-enforced)"},"k":{"type":"number","minimum":0,"description":"finite >= 0, default 0.35 (handler-enforced)"},"neck_lever":{"type":"number","minimum":0,"description":"finite > 0, default 1 (handler-enforced)"},"max_index":{"type":"number","minimum":0,"description":"finite > 0, default 10 (handler-enforced)"}}}),
            mutation_class: Some(MutationClass::ReadOnly),
            required_capability: None,
        }],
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
