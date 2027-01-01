//! ref-poikilotherm (codon `pk`) — exact port of
//! remote-migrations/diogenes/ALGOS/poikilotherm_schoolfield.py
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
            "{key}: expected finite number (integers within 2^53), got {}",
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

/// Wave140: extended invisible set (variation selectors incl.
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
/// Wave140: name the actual JSON shape; missing vs null vs mistyped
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
/// Wave107: canonical identity (non-blank unpadded, <=4096 chars, no
/// control/invisible/bidi lookalikes).
#[allow(dead_code)]
fn canonical(s: &str) -> bool {
    !s.trim().is_empty()
        && s.trim() == s
        && s.chars().count() <= 4096
        && !s.chars().any(|c| c.is_control() || is_invisible(c))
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
fn mul_div_exponent(a: f64, b: f64, c: f64) -> i32 {
    if a == 0.0 || b == 0.0 {
        return i32::MIN / 4;
    }
    decompose(a).1 + decompose(b).1 - decompose(c).1
}
fn scaled_mul_div_shift(a: f64, b: f64, c: f64, shift: i32) -> f64 {
    if a == 0.0 || b == 0.0 {
        return 0.0;
    }
    let (ma, ea) = decompose(a);
    let (mb, eb) = decompose(b);
    let (mc, ec) = decompose(c);
    compose(ma * mb / mc, ea + eb - ec + shift)
}
const K25: f64 = 298.15;
fn rate(temp_k: f64, input: &Value, activity: bool) -> Result<f64, OrganelleError> {
    let rho = num_or(input, "rho_25", 1.0)?;
    let dha = num_or(input, "delta_h_activation", 12000.0)?;
    let t_low = num_or(input, "t_low", 283.15)?;
    let t_high = num_or(input, "t_high", 307.15)?;
    let dhl = num_or(input, "delta_h_low", -45000.0)?;
    let dhh = num_or(input, "delta_h_high", 65000.0)?;
    let r = num_or(input, "r_cal", 1.987)?;
    // Direct rate keeps rejecting temp_k == 0 / t_low == 0 (existing
    // semantics); activity's absolute-zero endpoint uses the limit.
    if temp_k < 0.0 || (!activity && temp_k == 0.0) || rho < 0.0 {
        return Err(err(
            "temperature must be Kelvin-non-negative and rho_25 non-negative",
        ));
    }
    if r <= 0.0 {
        return Err(err("r_cal must be positive"));
    }
    if t_low < 0.0 || (!activity && t_low == 0.0) || t_high <= 0.0 || t_low >= t_high {
        return Err(err("t_low/t_high must satisfy 0 <= t_low < t_high"));
    }
    if rho == 0.0 {
        return Ok(0.0);
    }
    if temp_k == 0.0 {
        // Absolute-zero limit for non-negative activation enthalpy.
        if dha >= 0.0 {
            return Ok(0.0);
        }
        return Err(err("rate is not finite"));
    }
    // Exponents via scaled_mul_div so dha/r overflow cannot lose a
    // finite exponent; t_low == 0 is the absolute-zero limit term.
    let diff_a = (1.0 / K25) - (1.0 / temp_k);
    let diff_b = if t_low == 0.0 {
        0.0
    } else {
        (1.0 / t_low) - (1.0 / temp_k)
    };
    let diff_c = (1.0 / t_high) - (1.0 / temp_k);
    let a = scaled_mul_div(dha, diff_a, r);
    let b = if t_low == 0.0 {
        if dhl < 0.0 {
            f64::NEG_INFINITY
        } else if dhl == 0.0 {
            0.0
        } else {
            f64::INFINITY
        }
    } else {
        scaled_mul_div(dhl, diff_b, r)
    };
    let c = scaled_mul_div(dhh, diff_c, r);
    let numerator = rho * (temp_k / K25) * a.exp();
    let denominator = 1.0 + b.exp() + c.exp();
    let rate = numerator / denominator;
    // Wave107: direct path only when no factor overflowed/underflowed
    // out of range; exp(b)=inf previously returned exactly 0 for a
    // finite ~e^-91 ratio, and exp(a)=0 hid a finite ratio likewise.
    if rate.is_finite()
        && rate >= 0.0
        && numerator.is_finite()
        && denominator.is_finite()
        && a >= -700.0
        && b <= 700.0
        && c <= 700.0
    {
        return Ok(if rate == 0.0 { 0.0 } else { rate });
    }
    // Log-domain fallback: overflowing exp() factors can still have a
    // finite ratio (e.g. tiny rho against a huge activation exponent).
    let m = 0.0f64.max(b).max(c);
    if !m.is_finite() || !a.is_finite() {
        // Exponents themselves overflowed: rescale them by a common
        // power of two (exact) so the dominant-term comparison and
        // the log-domain ratio stay computable. The true ratio can
        // be finite (often 0) even when a and b are both infinite.
        if !(diff_a.is_finite() && diff_b.is_finite() && diff_c.is_finite()) {
            // 1/temp_k overflowed: dominant coefficients decide, but
            // only when 1/temp_k truly dominates the other terms.
            if temp_k * 2.0 < t_low && temp_k * 2.0 < t_high {
                let dominant = (-dha) - 0.0f64.max(-dhl).max(-dhh);
                if dominant < 0.0 {
                    return Ok(0.0);
                }
            }
            return Err(err("rate is not finite"));
        }
        let ea = mul_div_exponent(dha, diff_a, r);
        let eb = if t_low == 0.0 {
            if dhl > 0.0 {
                i32::MAX / 4
            } else {
                i32::MIN / 4
            }
        } else {
            mul_div_exponent(dhl, diff_b, r)
        };
        let ec = mul_div_exponent(dhh, diff_c, r);
        let shift = 60 - ea.max(eb).max(ec).max(0);
        let a_s = scaled_mul_div_shift(dha, diff_a, r, shift);
        let b_s = if t_low == 0.0 {
            // Wave107: b=+inf (dhl>0 at absolute zero) must enter the
            // rescaled comparison as a dominant finite exponent, not
            // inf (which made m_s=inf and the correction NaN).
            if b == f64::INFINITY {
                compose(1.0, 60)
            } else {
                b
            }
        } else {
            scaled_mul_div_shift(dhl, diff_b, r, shift)
        };
        let c_s = scaled_mul_div_shift(dhh, diff_c, r, shift);
        let m_s = 0.0f64.max(b_s).max(c_s);
        let corr = [0.0, b_s, c_s]
            .iter()
            .map(|t| compose(t - m_s, -shift).exp())
            .sum::<f64>()
            .ln();
        let log_rate = rho.ln() + (temp_k / K25).ln() + compose(a_s - m_s, -shift) - corr;
        if log_rate == f64::NEG_INFINITY {
            return Ok(0.0);
        }
        if !log_rate.is_finite() || log_rate > f64::MAX.ln() {
            return Err(err("rate is not finite"));
        }
        return Ok(log_rate.exp());
    }
    let lse = m + ((-m).exp() + (b - m).exp() + (c - m).exp()).ln();
    let log_rate = rho.ln() + (temp_k / K25).ln() + a - lse;
    if !log_rate.is_finite() || log_rate > f64::MAX.ln() {
        return Err(err("rate is not finite"));
    }
    Ok(log_rate.exp())
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "c_to_k" => {
            check_keys(input, &["celsius"])?;
            let celsius = num(input, "celsius")?;
            if celsius < -273.15 {
                return Err(err("celsius below absolute zero"));
            }
            Ok(serde_json::json!({"kelvin": celsius + 273.15}))
        }
        "rate" => {
            check_keys(
                input,
                &[
                    "temp_k",
                    "rho_25",
                    "delta_h_activation",
                    "t_low",
                    "t_high",
                    "delta_h_low",
                    "delta_h_high",
                    "r_cal",
                ],
            )?;
            for (k, d) in [
                ("rho_25", 1.0),
                ("delta_h_activation", 12000.0),
                ("t_low", 283.15),
                ("t_high", 307.15),
                ("delta_h_low", -45000.0),
                ("delta_h_high", 65000.0),
                ("r_cal", 1.987),
            ] {
                num_or(input, k, d)?;
            }
            Ok(serde_json::json!({"rate": rate(num(input, "temp_k")?, input, false)?}))
        }
        "activity" => {
            check_keys(
                input,
                &[
                    "temp_c",
                    "low_c",
                    "high_c",
                    "samples",
                    "rho_25",
                    "delta_h_activation",
                    "delta_h_low",
                    "delta_h_high",
                    "r_cal",
                ],
            )?;
            for (k, d) in [
                ("rho_25", 1.0),
                ("delta_h_activation", 12000.0),
                ("delta_h_low", -45000.0),
                ("delta_h_high", 65000.0),
                ("r_cal", 1.987),
            ] {
                num_or(input, k, d)?;
            }
            let low_c = num_or(input, "low_c", 5.0)?;
            let high_c = num_or(input, "high_c", 40.0)?;
            let samples = match input.get("samples") {
                None => 141i64,
                Some(v) => v
                    .as_i64()
                    .filter(|n| (2..=1_000_000).contains(n))
                    .ok_or_else(|| {
                        err(format!(
                            "samples: expected integer in [2, 1000000], got {}",
                            shape(v)
                        ))
                    })?,
            };
            let temp_c = num(input, "temp_c")?;
            if temp_c < -273.15 {
                return Err(err("temp_c below absolute zero"));
            }
            if low_c < -273.15 || high_c <= low_c {
                return Err(err("activity range must satisfy -273.15 <= low_c < high_c"));
            }
            let mut p = input.clone();
            p["t_low"] = serde_json::json!(low_c + 273.15);
            p["t_high"] = serde_json::json!(high_c + 273.15);
            let r = rate(temp_c + 273.15, &p, true)?;
            let mut max_rate = f64::NEG_INFINITY;
            for i in 0..samples {
                let t = low_c + (high_c - low_c) * i as f64 / (samples - 1).max(1) as f64;
                max_rate = max_rate.max(rate(t + 273.15, &p, true)?);
            }
            Ok(serde_json::json!({"activity": if max_rate <= 0.0 { 0.0 }
                else { (r / max_rate).clamp(0.0, 1.0) },
                "rate": r, "max_rate": max_rate}))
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
        name: "poikilotherm".to_string(),
        codon: "pk".to_string(),
        version: "1.0.0".to_string(),
        description:
            "Reference Schoolfield poikilotherm organelle (ALGOS poikilotherm_schoolfield.py port)"
                .to_string(),
        contracts: vec![
            Contract {
                op: "rate".to_string(),
                description: "Developmental rate at temp_k".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"temp_k":{"description":"temp_k > 0 for rate","type":"number","minimum":0},"rho_25":{"type":"number","minimum":0,"default":1},"delta_h_activation":{"type":"number","default":12000},"t_low":{"description":"0 < t_low < t_high for rate","type":"number","minimum":0,"default":283.15},"t_high":{"type":"number","minimum":0,"default":307.15},"delta_h_low":{"type":"number","default":-45000},"delta_h_high":{"type":"number","default":65000},"r_cal":{"description":"r_cal > 0","type":"number","minimum":0,"default":1.987}},"required":["temp_k"]}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "activity".to_string(),
                description: "Normalized activity gate 0..1".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"temp_c":{"type":"number","minimum":-273.15},"low_c":{"type":"number","minimum":-273.15,"default":5},"high_c":{"type":"number","minimum":-273.15,"default":40},"samples":{"type":"integer","minimum":2,"maximum":1000000,"default":141},"rho_25":{"type":"number","minimum":0,"default":1},"delta_h_activation":{"type":"number","default":12000},"delta_h_low":{"type":"number","default":-45000},"delta_h_high":{"type":"number","default":65000},"r_cal":{"description":"r_cal > 0","type":"number","minimum":0,"default":1.987}},"required":["temp_c"]}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "c_to_k".to_string(),
                description: "Celsius to Kelvin".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"celsius":{"type":"number","minimum":-273.15}},"required":["celsius"]}),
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
