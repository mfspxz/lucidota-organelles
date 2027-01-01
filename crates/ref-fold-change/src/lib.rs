//! ref-fold-change (codon `fd`) — exact port of
//! remote-migrations/diogenes/ALGOS/fold_change_detection.py
//! (batch4 lane Q). ReadOnly, Proven.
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
    if arr.len() > 100000 {
        return Err(err(format!("{name} out of range (cap 100000)")));
    }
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

#[derive(Clone, Copy)]
pub struct Params {
    pub dt: f64,
    pub gain: f64,
    pub decay_x: f64,
    pub decay_y: f64,
    pub eps: f64,
}
fn params(input: &Value) -> Result<Params, OrganelleError> {
    Ok(Params {
        dt: num_or(input, "dt", 1.0)?,
        gain: num_or(input, "gain", 1.0)?,
        decay_x: num_or(input, "decay_x", 1.0)?,
        decay_y: num_or(input, "decay_y", 1.0)?,
        eps: num_or(input, "eps", 1e-12)?,
    })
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
/// a*b/c with exponent splitting, for when b/c or a*(b/c) overflows
/// but the true product is finite (e.g. 1e-308 * 1e308 / 1e-12 = 1e12).
fn scaled_mul_div(a: f64, b: f64, c: f64) -> f64 {
    fn decomp(v: f64) -> (f64, i32) {
        let mut v = v.abs();
        let mut adj = 0;
        if v < f64::MIN_POSITIVE {
            v *= 2f64.powi(64);
            adj = -64;
        }
        let bits = v.to_bits();
        let exp = ((bits >> 52) & 0x7ff) as i32 - 1023 + adj;
        let mant = f64::from_bits((bits & !(0x7ff << 52)) | (1023 << 52));
        (mant, exp)
    }
    if a == 0.0 || b == 0.0 {
        return 0.0;
    }
    let (ma, ea) = decomp(a);
    let (mb, eb) = decomp(b);
    let (mc, ec) = decomp(c);
    let e = ea + eb - ec;
    let sign = a.signum() * b.signum() * c.signum();
    sign * (ma * mb / mc) * 2f64.powi(e / 2) * 2f64.powi(e - e / 2)
}
/// Wave100: a - b*c via exponent alignment, for when b*c overflows
/// but the difference is finite (1.7e308 - 2*1e308 = -3e307).
/// Direct path is used whenever it is finite, preserving exactness.
fn sub_mul(a: f64, b: f64, c: f64) -> f64 {
    let direct = a - b * c;
    if direct.is_finite() || b == 0.0 || c == 0.0 {
        return direct;
    }
    fn decomp(v: f64) -> (f64, i32) {
        let mut v = v.abs();
        let mut adj = 0;
        if v < f64::MIN_POSITIVE {
            v *= 2f64.powi(64);
            adj = -64;
        }
        let bits = v.to_bits();
        let exp = ((bits >> 52) & 0x7ff) as i32 - 1023 + adj;
        let mant = f64::from_bits((bits & !(0x7ff << 52)) | (1023 << 52));
        (mant, exp)
    }
    // product term: mantissa in [1,4), signed
    let (mb, eb) = decomp(b);
    let (mc, ec) = decomp(c);
    let prod_mant = -(b.signum() * c.signum()) * mb * mc;
    let prod_exp = eb + ec;
    let (a_mant, a_exp) = if a == 0.0 {
        (0.0, prod_exp)
    } else {
        let (m, e) = decomp(a);
        (a.signum() * m, e)
    };
    let top = prod_exp.max(a_exp);
    let mant = prod_mant * 2f64.powi(prod_exp - top) + a_mant * 2f64.powi(a_exp - top);
    if mant == 0.0 {
        return 0.0;
    }
    mant * 2f64.powi(top / 2) * 2f64.powi(top - top / 2)
}
pub fn step(u: f64, x: f64, y: f64, p: Params) -> Result<(f64, f64), OrganelleError> {
    if ![u, x, y, p.dt, p.gain, p.decay_x, p.decay_y, p.eps]
        .iter()
        .all(|v| v.is_finite())
    {
        return Err(err("finite numbers required"));
    }
    if p.dt < 0.0 || p.dt > 1e6 {
        return Err(err("dt out of range"));
    }
    if p.eps <= 0.0 || p.eps > 1.0 {
        return Err(err("eps out of range"));
    }
    if p.gain.abs() > 1e6 || p.decay_x.abs() > 1e6 || p.decay_y.abs() > 1e6 {
        return Err(err("gain/decay out of range"));
    }
    if p.dt == 0.0 {
        return Ok((x + 0.0, y + 0.0)); // identity; 0 * inf terms are not NaN
    }
    let denom = x.abs().max(p.eps);
    let ratio = u / denom;
    let gain_term = if p.gain == 0.0 {
        0.0
    } else {
        let direct = p.gain * ratio;
        if direct.is_finite() {
            direct
        } else {
            scaled_mul_div(p.gain, u, denom)
        }
    };
    let dy = sub_mul(gain_term, p.decay_y, y);
    let dx = sub_mul(u, p.decay_x, x);
    // x + dt*dx likewise: product may overflow while the sum is finite.
    let out = (sub_mul(x, -p.dt, dx), sub_mul(y, -p.dt, dy));
    if !out.0.is_finite() || !out.1.is_finite() {
        return Err(err("state out of range"));
    }
    Ok(out)
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "step" => {
            check_keys(
                input,
                &["u", "x", "y", "dt", "gain", "decay_x", "decay_y", "eps"],
            )?;
            let p = params(input)?;
            let (x, y) = step(num(input, "u")?, num(input, "x")?, num(input, "y")?, p)?;
            Ok(serde_json::json!({"x": x, "y": y}))
        }
        "series" => {
            check_keys(
                input,
                &[
                    "inputs", "x0", "y0", "dt", "gain", "decay_x", "decay_y", "eps",
                ],
            )?;
            let p = params(input)?;
            // x0/y0 before inputs: a mistyped optional must not be
            // masked by inputs shape/cap errors (wave67).
            let (mut x, mut y) = (num_or(input, "x0", 1.0)?, num_or(input, "y0", 0.0)?);
            let _ = req_array(input, "inputs")?;
            let inputs = f64_list(&input["inputs"], "inputs")?;
            let mut out = Vec::new();
            for u in &inputs {
                let r = step(*u, x, y, p)?;
                x = r.0;
                y = r.1;
                out.push(serde_json::json!([x, y]));
            }
            Ok(serde_json::json!({"series": out, "n": inputs.len()}))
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
        name: "fold-change".to_string(),
        codon: "fd".to_string(),
        version: "1.0.0".to_string(),
        description:
            "Reference fold-change detection organelle (ALGOS fold_change_detection.py port)"
                .to_string(),
        contracts: vec![
            Contract {
                op: "step".to_string(),
                description: "One Euler step of the feed-forward fold-change state".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["u","x","y"],"properties":{"u":{"type":"number"},"x":{"type":"number"},"y":{"type":"number"},"dt":{"type":"number","minimum":0,"maximum":1000000,"description":"default 1 (handler-enforced)"},"gain":{"type":"number","minimum":-1000000,"maximum":1000000,"description":"default 1 (handler-enforced)"},"decay_x":{"type":"number","minimum":-1000000,"maximum":1000000,"description":"default 1 (handler-enforced)"},"decay_y":{"type":"number","minimum":-1000000,"maximum":1000000,"description":"default 1 (handler-enforced)"},"eps":{"type":"number","minimum":0,"maximum":1,"description":"finite in (0,1], default 1e-12 (handler-enforced)"}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "series".to_string(),
                description: "Response series over inputs from (x0, y0)".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["inputs"],"properties":{"inputs":{"type":"array","items":{"type":"number"},"maxItems":100000,"description":"finite numbers, integers within 2^53 exact range (handler-enforced)"},"x0":{"type":"number","description":"finite, default 1 (handler-enforced)"},"y0":{"type":"number","description":"finite, default 0 (handler-enforced)"},"dt":{"type":"number","minimum":0,"maximum":1000000,"description":"default 1 (handler-enforced)"},"gain":{"type":"number","minimum":-1000000,"maximum":1000000,"description":"default 1 (handler-enforced)"},"decay_x":{"type":"number","minimum":-1000000,"maximum":1000000,"description":"default 1 (handler-enforced)"},"decay_y":{"type":"number","minimum":-1000000,"maximum":1000000,"description":"default 1 (handler-enforced)"},"eps":{"type":"number","minimum":0,"maximum":1,"description":"finite in (0,1], default 1e-12 (handler-enforced)"}}}),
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
