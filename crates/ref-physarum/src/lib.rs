//! ref-physarum (codon `ph`) — exact port of
//! remote-migrations/diogenes/ALGOS/physarum_network.py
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
/// Wave103: canonical identity (<=4096 chars, no control/invisible/bidi).
fn canonical(s: &str) -> bool {
    !s.trim().is_empty()
        && s.trim() == s
        && s.chars().count() <= 4096
        && !s.chars().any(|c| c.is_control() || is_invisible(c))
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
fn exact_f64(v: &Value) -> Option<f64> {
    // Integers beyond 2^53 would round silently through f64; refuse them.
    if let Some(i) = v.as_i64() {
        if i.unsigned_abs() > 9_007_199_254_740_992 {
            return None;
        }
    } else if let Some(u) = v.as_u64() {
        if u > 9_007_199_254_740_992 {
            return None;
        }
    }
    v.as_f64().filter(|f| f.is_finite())
}
fn num(input: &Value, key: &str) -> Result<f64, OrganelleError> {
    let v = field(input, key)?;
    exact_f64(v).ok_or_else(|| {
        err(format!(
            "{key}: expected finite number (integers <=2^53), got {}",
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

fn check_keys(input: &Value, allowed: &[&str]) -> Result<(), OrganelleError> {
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

fn decompose(x: f64) -> (f64, i32) {
    // x = m * 2^e with |m| in [1, 2); x must be finite and non-zero.
    let bits = x.to_bits();
    let field = ((bits >> 52) & 0x7ff) as i32;
    if field == 0 {
        let (m, e) = decompose(x * 18446744073709551616.0); // 2^64, subnormal lift
        return (m, e - 64);
    }
    let m = f64::from_bits((bits & !(0x7ffu64 << 52)) | (1023u64 << 52));
    (m, field - 1023)
}
fn compose(mut m: f64, mut e: i32) -> f64 {
    while e > 0 {
        let step = e.min(512);
        m *= 2f64.powi(step);
        e -= step;
        if !m.is_finite() {
            return m;
        }
    }
    while e < 0 {
        let step = (-e).min(512);
        m /= 2f64.powi(step);
        e += step;
        if m == 0.0 {
            return m;
        }
    }
    m
}
/// a*b/c computed in exponent space so intermediate overflow/underflow
/// cannot lose a finite result. Zero factors give +0.
fn scaled_mul_div(a: f64, b: f64, c: f64) -> f64 {
    if a == 0.0 || b == 0.0 {
        return 0.0;
    }
    let (ma, ea) = decompose(a);
    let (mb, eb) = decompose(b);
    let (mc, ec) = decompose(c);
    compose(ma * mb / mc, ea + eb - ec)
}
fn scaled_mul3(a: f64, b: f64, c: f64) -> f64 {
    if a == 0.0 || b == 0.0 || c == 0.0 {
        return 0.0;
    }
    let (ma, ea) = decompose(a);
    let (mb, eb) = decompose(b);
    let (mc, ec) = decompose(c);
    compose(ma * mb * mc, ea + eb + ec)
}
pub fn flux(c: f64, len: f64, pa: f64, pb: f64, eps: f64) -> Result<f64, OrganelleError> {
    if ![c, len, pa, pb, eps].iter().all(|x| x.is_finite()) {
        return Err(err("finite numbers required"));
    }
    if c < 0.0 {
        return Err(err("conductance must be non-negative"));
    }
    if len <= 0.0 {
        return Err(err("edge_length must be positive"));
    }
    if eps <= 0.0 {
        return Err(err("eps must be positive"));
    }
    let len_eff = len.max(eps);
    let diff = pa - pb;
    let out = if c == 0.0 || diff == 0.0 {
        0.0
    } else if diff.is_finite() {
        scaled_mul_div(c, diff, len_eff)
    } else {
        // pa-pb overflowed: split into per-pressure terms.
        scaled_mul_div(c, pa, len_eff) - scaled_mul_div(c, pb, len_eff)
    };
    if out.is_finite() {
        Ok(if out == 0.0 { 0.0 } else { out })
    } else {
        Err(err("flux not finite"))
    }
}
pub fn update_conductance(
    c: f64,
    q: f64,
    dt: f64,
    gain: f64,
    decay: f64,
) -> Result<f64, OrganelleError> {
    if ![c, q, dt, gain, decay].iter().all(|x| x.is_finite()) {
        return Err(err("finite numbers required"));
    }
    if c < 0.0 {
        return Err(err("conductance must be non-negative"));
    }
    if dt < 0.0 || decay < 0.0 || gain < 0.0 {
        return Err(err("dt, gain and decay must be non-negative"));
    }
    if dt == 0.0 {
        return Ok(if c == 0.0 { 0.0 } else { c });
    }
    // Scaled terms: zero gain/decay and tiny dt cannot turn an
    // overflowing intermediate into NaN/inf when the result is finite.
    let gain_term = scaled_mul3(dt, gain, q.abs());
    let decay_term = scaled_mul3(dt, decay, c);
    // Difference of terms first: c + gain - decay left-to-right can
    // overflow to inf even when the true result is finite.
    // Wave103: each term can itself overflow to inf while their
    // difference is finite (inf-inf=NaN); align exponents then.
    let out = if gain_term.is_finite() && decay_term.is_finite() {
        if gain_term >= decay_term {
            c + (gain_term - decay_term)
        } else {
            (c - (decay_term - gain_term)).max(0.0)
        }
    } else {
        fn term(a: f64, b: f64, d: f64) -> (f64, i32) {
            if a == 0.0 || b == 0.0 || d == 0.0 {
                return (0.0, 0);
            }
            let (ma, ea) = decompose(a);
            let (mb, eb) = decompose(b);
            let (md, ed) = decompose(d);
            (ma * mb * md, ea + eb + ed)
        }
        let (mg, eg) = term(dt, gain, q.abs());
        let (md, ed) = term(dt, decay, c);
        let e = eg.max(ed);
        let diff = compose(mg * 2f64.powi(eg - e) - md * 2f64.powi(ed - e), e);
        if diff >= 0.0 {
            c + diff
        } else {
            (c + diff).max(0.0)
        }
    };
    if out.is_finite() {
        Ok(if out == 0.0 { 0.0 } else { out })
    } else {
        Err(err("conductance not finite"))
    }
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "flux" => {
            check_keys(
                input,
                &[
                    "conductance",
                    "edge_length",
                    "pressure_a",
                    "pressure_b",
                    "eps",
                ],
            )?;
            let eps = num_or(input, "eps", 1e-12)?;
            // Wave103: range errors before required-field/compute
            // errors so they are not masked.
            if eps <= 0.0 {
                return Err(err("eps must be positive"));
            }
            Ok(serde_json::json!({"flux": flux(num(input, "conductance")?,
            num(input, "edge_length")?, num(input, "pressure_a")?,
            num(input, "pressure_b")?, eps)?}))
        }
        "update" => {
            check_keys(input, &["conductance", "q", "dt", "gain", "decay"])?;
            let dt = num_or(input, "dt", 1.0)?;
            let gain = num_or(input, "gain", 1.0)?;
            let decay = num_or(input, "decay", 0.05)?;
            if dt < 0.0 || gain < 0.0 || decay < 0.0 {
                return Err(err("dt, gain and decay must be non-negative"));
            }
            Ok(serde_json::json!({"conductance": update_conductance(
            num(input, "conductance")?, num(input, "q")?, dt, gain, decay)?}))
        }
        "step" => {
            check_keys(
                input,
                &[
                    "conductance",
                    "edge_length",
                    "pressure_a",
                    "pressure_b",
                    "eps",
                    "dt",
                    "gain",
                    "decay",
                ],
            )?;
            let eps = num_or(input, "eps", 1e-12)?;
            let dt = num_or(input, "dt", 1.0)?;
            let gain = num_or(input, "gain", 1.0)?;
            let decay = num_or(input, "decay", 0.05)?;
            if eps <= 0.0 {
                return Err(err("eps must be positive"));
            }
            if dt < 0.0 || gain < 0.0 || decay < 0.0 {
                return Err(err("dt, gain and decay must be non-negative"));
            }
            let c = num(input, "conductance")?;
            let q = flux(
                c,
                num(input, "edge_length")?,
                num(input, "pressure_a")?,
                num(input, "pressure_b")?,
                eps,
            )?;
            Ok(
                serde_json::json!({"flux": q, "conductance": update_conductance(c, q,
                dt, gain, decay)?}),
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
        name: "physarum".to_string(),
        codon: "ph".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference physarum network organelle (ALGOS physarum_network.py port)"
            .to_string(),
        contracts: vec![
            Contract {
                op: "flux".to_string(),
                description: "Flux from conductance/length/pressure diff; conductance >= 0, edge_length > 0 exclusive, eps > 0 exclusive, integers within 2^53".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"conductance":{"type":"number","minimum":0},"edge_length":{"type":"number","minimum":0},"pressure_a":{"type":"number"},"pressure_b":{"type":"number"},"eps":{"type":"number","minimum":0,"default":1e-12}},"required":["conductance","edge_length","pressure_a","pressure_b"]}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "update".to_string(),
                description: "Conductance update from |flux|; conductance >= 0, dt default 1, gain default 1, decay default 0.05, integers within 2^53".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"conductance":{"type":"number","minimum":0},"q":{"type":"number"},"dt":{"type":"number","minimum":0,"default":1},"gain":{"type":"number","minimum":0,"default":1},"decay":{"type":"number","minimum":0,"default":0.05}},"required":["conductance","q"]}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "step".to_string(),
                description: "Flux + conductance update (labelled composition); conductance >= 0, edge_length > 0 exclusive, eps > 0 exclusive, dt default 1, decay default 0.05, integers within 2^53".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"conductance":{"type":"number","minimum":0},"edge_length":{"type":"number","minimum":0},"pressure_a":{"type":"number"},"pressure_b":{"type":"number"},"eps":{"type":"number","minimum":0,"default":1e-12},"dt":{"type":"number","minimum":0,"default":1},"gain":{"type":"number","minimum":0,"default":1},"decay":{"type":"number","minimum":0,"default":0.05}},"required":["conductance","edge_length","pressure_a","pressure_b"]}),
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
