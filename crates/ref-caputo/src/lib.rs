//! ref-caputo (codon `cp`) — exact port of
//! remote-migrations/diogenes/ALGOS/caputo_fractional.py
//! (batch7 lane X). ReadOnly, Proven.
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

/// Wave145: extended invisible set (variation selectors incl.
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
/// Wave145: name the actual JSON shape; missing vs null vs mistyped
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
fn nz(x: f64) -> f64 {
    if x == 0.0 {
        0.0
    } else {
        x
    }
}

fn exact(v: &Value) -> Option<f64> {
    if let Some(u) = v.as_u64() {
        if u > 9_007_199_254_740_992 {
            return None;
        }
        return Some(u as f64);
    }
    if let Some(i) = v.as_i64() {
        if i.unsigned_abs() > 9_007_199_254_740_992 {
            return None;
        }
        return Some(i as f64);
    }
    v.as_f64()
}
#[allow(dead_code)]
fn f64_list_named(v: &Value, name: &str) -> Result<Vec<f64>, OrganelleError> {
    let arr = v
        .as_array()
        .ok_or_else(|| err(format!("{name} must be an array, got {}", shape(v))))?;
    if arr.len() > 100_000 {
        return Err(err(format!("{name} exceeds 100000 elements")));
    }
    arr.iter()
        .enumerate()
        .map(|(i, x)| {
            exact(x).filter(|f| f.is_finite()).ok_or_else(|| {
                err(format!(
                    "{name}[{i}] must be a finite number (integers within 2^53), got {}",
                    shape(x)
                ))
            })
        })
        .collect()
}
#[allow(dead_code)]
fn f64_list(v: &Value) -> Result<Vec<f64>, OrganelleError> {
    f64_list_named(v, "value")
}
#[allow(dead_code)]
fn num(input: &Value, key: &str) -> Result<f64, OrganelleError> {
    let v = field(input, key)?;
    exact(v).filter(|f| f.is_finite()).ok_or_else(|| {
        err(format!(
            "{key} must be a finite number (integers within 2^53), got {}",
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

#[allow(dead_code)]
fn matrix_named(v: &Value, name: &str) -> Result<Vec<Vec<f64>>, OrganelleError> {
    let rows = v
        .as_array()
        .ok_or_else(|| err(format!("{name} must be an array, got {}", shape(v))))?;
    if rows.len() > 100_000 {
        return Err(err(format!("{name} exceeds 100000 rows")));
    }
    let mut total = 0usize;
    for (i, r) in rows.iter().enumerate() {
        total += r
            .as_array()
            .ok_or_else(|| err(format!("{name}[{i}] must be an array, got {}", shape(r))))?
            .len();
        if total > 100_000 {
            return Err(err(format!("{name} exceeds 100000 elements")));
        }
    }
    let mut out = Vec::with_capacity(rows.len());
    for (i, r) in rows.iter().enumerate() {
        out.push(f64_list_named(r, &format!("{name}[{i}]"))?);
    }
    Ok(out)
}
#[allow(dead_code)]
fn matrix(v: &Value) -> Result<Vec<Vec<f64>>, OrganelleError> {
    matrix_named(v, "matrix")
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
    let v = field(input, key)?;
    v.as_str()
        .map(String::from)
        .ok_or_else(|| err(format!("{key} must be a string, got {}", shape(v))))
}
#[allow(dead_code)]
fn matvec(w: &[Vec<f64>], x: &[f64]) -> Vec<f64> {
    w.iter()
        .map(|row| {
            let pairs: Vec<(f64, f64)> = row.iter().zip(x).map(|(a, b)| (*a, *b)).collect();
            scaled_product_sum(&pairs)
        })
        .collect()
}
#[allow(dead_code)]
fn matmul(a: &[Vec<f64>], b: &[Vec<f64>]) -> Vec<Vec<f64>> {
    a.iter()
        .map(|row| {
            (0..b.first().map_or(0, |r| r.len()))
                .map(|j| row.iter().zip(b).map(|(x, brow)| x * brow[j]).sum())
                .collect()
        })
        .collect()
}
#[allow(dead_code)]
fn transpose(a: &[Vec<f64>]) -> Vec<Vec<f64>> {
    (0..a.first().map_or(0, |r| r.len()))
        .map(|j| a.iter().map(|row| row[j]).collect())
        .collect()
}
#[allow(dead_code)]
fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}
#[allow(dead_code)]
fn norm(a: &[f64]) -> f64 {
    dot(a, a).sqrt()
}

fn decompose(x: f64) -> (f64, i32) {
    let bits = x.to_bits();
    let field = ((bits >> 52) & 0x7ff) as i32;
    if field == 0 {
        let (m, e) = decompose(x * 18446744073709551616.0);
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
/// Sum of products a*b in exponent space (Wave108: matvec terms that
/// overflow individually but cancel to a finite sum gave NaN).
fn scaled_product_sum(pairs: &[(f64, f64)]) -> f64 {
    let mut terms: Vec<(f64, i32)> = Vec::new();
    for &(a, b) in pairs {
        if a == 0.0 || b == 0.0 {
            continue;
        }
        let (ma, ea) = decompose(a);
        let (mb, eb) = decompose(b);
        terms.push((ma * mb, ea + eb));
    }
    if terms.is_empty() {
        return 0.0;
    }
    let top = terms.iter().map(|t| t.1).max().unwrap();
    // Wave145: plain sum lost cancelling terms (1 + 1e16 - 1e16 = 0);
    // Neumaier compensation preserves them.
    let mut sum = 0.0f64;
    let mut comp = 0.0f64;
    for &(m, e) in &terms {
        let x = compose(m, e - top);
        let next = sum + x;
        if sum.abs() >= x.abs() {
            comp += (sum - next) + x;
        } else {
            comp += (x - next) + sum;
        }
        sum = next;
    }
    compose(sum + comp, top)
}
/// ln Gamma(z) for z > 0 (Wave108: Gamma(alpha) itself overflows for
/// alpha >~ 171 although decay/ssm results stay finite).
fn log_gamma(z: f64) -> f64 {
    const C: [f64; 9] = [
        0.999_999_999_999_809_9,
        676.5203681218851,
        -1259.1392167224028,
        771.323_428_777_653_1,
        -176.615_029_162_140_6,
        12.507343278686905,
        -0.13857109526572012,
        9.984_369_578_019_572e-6,
        1.5056327351493116e-7,
    ];
    if z < 0.5 {
        return std::f64::consts::PI.ln()
            - (std::f64::consts::PI * z).sin().abs().ln()
            - log_gamma(1.0 - z);
    }
    let zz = z - 1.0;
    let mut x = C[0];
    for (i, c) in C.iter().enumerate().skip(1) {
        x += c / (zz + i as f64);
    }
    let t = zz + 7.5;
    0.5 * (2.0 * std::f64::consts::PI).ln() + (zz + 0.5) * t.ln() - t + x.abs().ln()
}
fn gamma_lanczos(z0: f64) -> f64 {
    const C: [f64; 9] = [
        0.999_999_999_999_809_9,
        676.5203681218851,
        -1259.1392167224028,
        771.323_428_777_653_1,
        -176.615_029_162_140_6,
        12.507343278686905,
        -0.13857109526572012,
        9.984_369_578_019_572e-6,
        1.5056327351493116e-7,
    ];
    if z0 < 0.5 {
        return std::f64::consts::PI
            / ((std::f64::consts::PI * z0).sin() * gamma_lanczos(1.0 - z0));
    }
    let z = z0 - 1.0;
    let mut x = C[0];
    for (i, c) in C.iter().enumerate().skip(1) {
        x += c / (z + i as f64);
    }
    let t = z + 7.5;
    // log-domain: t^(z+0.5) overflowed for z>~143 although Gamma(z) is finite to z~171
    x.signum()
        * (0.5 * (2.0 * std::f64::consts::PI).ln() + (z + 0.5) * t.ln() - t + x.abs().ln()).exp()
}
fn decay(t: &[f64], alpha: f64, scale: f64) -> Vec<f64> {
    // Gamma(alpha) > 0 for alpha > 0; log-domain throughout so alpha
    // beyond the Gamma overflow point (~171) still decays correctly.
    t.iter()
        .map(|&x| {
            if scale == 0.0 {
                0.0
            } else if x == 0.0 {
                if alpha == 1.0 {
                    scale * (-log_gamma(alpha)).exp()
                } else {
                    0.0
                }
            } else {
                let exponent = if alpha > 1000.0 {
                    // Stirling, regrouped so alpha*ln(alpha) never forms:
                    // E = a(ln x - ln a + 1) - ln x + .5 ln a - .5 ln(2pi)
                    scale.abs().ln() + alpha * (x.ln() - alpha.ln() + 1.0) - x.ln()
                        + 0.5 * alpha.ln()
                        - 0.5 * (2.0 * std::f64::consts::PI).ln()
                        - 1.0 / (12.0 * alpha)
                } else {
                    scale.abs().ln() + (alpha - 1.0) * x.ln() - log_gamma(alpha)
                };
                scale.signum() * exponent.exp()
            }
        })
        .collect()
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "gamma" => {
            check_fields(input, &["z"])?;
            let z = num(input, "z")?;
            if z == 0.0 || (z < 0.0 && z.fract() == 0.0) {
                return Err(err("gamma pole at non-positive integers"));
            }
            let g = gamma_lanczos(z);
            if !g.is_finite() {
                return Err(err("gamma result non-finite"));
            }
            Ok(serde_json::json!({"gamma": nz(g)}))
        }
        "derivative" => {
            check_fields(input, &["f", "t", "alpha"])?;
            let alpha = num(input, "alpha")?;
            let f = f64_list_named(field(input, "f")?, "f")?;
            let t = f64_list_named(field(input, "t")?, "t")?;
            if f.len() as u128 * f.len() as u128 > 10_000_000 {
                return Err(err("derivative work cap exceeded"));
            }
            if f.len() != t.len() || f.is_empty() {
                return Err(err("f and t must match and be non-empty"));
            }
            if !(0.0 < alpha && alpha < 1.0) {
                return Err(err("alpha must be in (0, 1)"));
            }
            if t.windows(2).any(|w| w[1] <= w[0]) {
                return Err(err("t must be strictly increasing"));
            }
            let prefactor = 1.0 / gamma_lanczos(1.0 - alpha);
            let mut result = vec![0.0; f.len()];
            for k in 1..f.len() {
                // Terms in log space, summed relative to the largest:
                // f[j+1]/dt - f[j]/dt overflowed to inf-inf for constant
                // huge f, and (gap)^-alpha overflowed although times dt
                // the term is moderate (Wave108).
                let mut terms: Vec<(f64, f64)> = Vec::new();
                for j in 0..k {
                    let dt = t[j + 1] - t[j];
                    let f_prime = if dt.abs() >= f64::MIN_POSITIVE {
                        (0.5 * f[j + 1] - 0.5 * f[j]) / (0.5 * dt)
                    } else {
                        (f[j + 1] - f[j]) / dt
                    };
                    if f_prime == 0.0 {
                        continue;
                    }
                    let t_mid = 0.5 * t[j] + 0.5 * t[j + 1];
                    let mut gap = t[k] - t_mid;
                    if gap <= 0.0 {
                        gap = 0.5 * dt;
                    }
                    if gap <= 0.0 || !f_prime.is_finite() {
                        terms.push((f_prime.signum(), f64::INFINITY));
                        continue;
                    }
                    terms.push((
                        f_prime.signum(),
                        f_prime.abs().ln() + dt.ln() - alpha * gap.ln(),
                    ));
                }
                let acc = if terms.is_empty() {
                    0.0
                } else {
                    let top = terms.iter().map(|t| t.1).fold(f64::NEG_INFINITY, f64::max);
                    if !top.is_finite() {
                        f64::INFINITY
                    } else {
                        // Wave145: Neumaier compensation for cancelling terms.
                        let mut s = 0.0f64;
                        let mut comp = 0.0f64;
                        for &(sgn, l) in &terms {
                            let x = sgn * (l - top).exp();
                            let next = s + x;
                            if s.abs() >= x.abs() {
                                comp += (s - next) + x;
                            } else {
                                comp += (x - next) + s;
                            }
                            s = next;
                        }
                        (s + comp) * top.exp()
                    }
                };
                result[k] = prefactor * acc;
            }
            if result.iter().any(|v| !v.is_finite()) {
                return Err(err("derivative result non-finite"));
            }
            Ok(serde_json::json!({"derivative": result.iter().map(|v| nz(*v)).collect::<Vec<_>>()}))
        }
        "decay" => {
            check_fields(input, &["t", "alpha", "scale"])?;
            let scale = num_or(input, "scale", 1.0)?;
            let alpha = num(input, "alpha")?;
            let t = f64_list_named(field(input, "t")?, "t")?;
            if t.is_empty() || alpha <= 0.0 {
                return Err(err("decay requires non-empty t and alpha > 0"));
            }
            if t.iter().any(|&x| x < 0.0 || (x == 0.0 && alpha < 1.0)) {
                return Err(err("decay t must be >= 0 (and > 0 when alpha < 1)"));
            }
            let out = decay(&t, alpha, scale);
            if out.iter().any(|v| !v.is_finite()) {
                return Err(err("decay result non-finite"));
            }
            Ok(serde_json::json!({"decay": out.iter().map(|v| nz(*v)).collect::<Vec<_>>()}))
        }
        "ssm_step" => {
            check_fields(input, &["h_history", "x", "alpha", "A", "B", "C", "dt"])?;
            let dt = num_or(input, "dt", 0.1)?;
            let alpha = num(input, "alpha")?;
            let hist = matrix_named(field(input, "h_history")?, "h_history")?;
            let x = f64_list_named(field(input, "x")?, "x")?;
            let a = matrix_named(field(input, "A")?, "A")?;
            let b = matrix_named(field(input, "B")?, "B")?;
            let c = matrix_named(field(input, "C")?, "C")?;
            if alpha <= 0.0 || dt <= 0.0 {
                return Err(err("ssm_step requires alpha > 0 and dt > 0"));
            }
            if x.is_empty() || b.is_empty() || b.iter().any(|r| r.len() != x.len()) {
                return Err(err("B rows must match non-empty x"));
            }
            let dim = b.len();
            if a.len() != dim
                || a.iter().any(|r| r.len() != dim)
                || c.is_empty()
                || c.iter().any(|r| r.len() != dim)
                || hist.iter().any(|r| r.len() != dim)
            {
                return Err(err("A/C/h_history shapes must match B dimension"));
            }
            if hist.len() as u128 * (dim as u128) * (dim as u128) > 10_000_000 {
                return Err(err("ssm_step work cap exceeded"));
            }
            let bx = matvec(&b, &x);
            let h_new = if hist.is_empty() {
                bx.clone()
            } else {
                // Weights relative to the dominant offset, in log space:
                // (len-k)*dt overflowed to inf for huge dt, zeroing the
                // older entries (Wave108). dt cancels in the ratios.
                let base = if alpha > 1.0 { hist.len() as f64 } else { 1.0 };
                let mut w: Vec<f64> = (0..hist.len())
                    .map(|k| {
                        let ratio = (hist.len() - k) as f64 / base;
                        (-(alpha - 1.0).abs() * ratio.ln().abs()).exp()
                    })
                    .collect();
                let s: f64 = w.iter().sum();
                for v in w.iter_mut() {
                    *v /= s;
                }
                let dim = bx.len();
                let cands: Vec<Vec<f64>> = hist.iter().map(|hk| matvec(&a, hk)).collect();
                let mut h = vec![0.0; dim];
                for i in 0..dim {
                    let mut pairs: Vec<(f64, f64)> = Vec::new();
                    for k in 0..hist.len() {
                        pairs.push((w[k], cands[k][i]));
                        pairs.push((w[k], bx[i]));
                    }
                    h[i] = scaled_product_sum(&pairs);
                }
                h
            };
            let y_new = matvec(&c, &h_new);
            if h_new.iter().chain(&y_new).any(|v| !v.is_finite()) {
                return Err(err("ssm_step result non-finite"));
            }
            Ok(
                serde_json::json!({"h_new": h_new.iter().map(|v| nz(*v)).collect::<Vec<_>>(), "y_new": y_new.iter().map(|v| nz(*v)).collect::<Vec<_>>()}),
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
        name: "caputo".to_string(),
        codon: "cp".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference Caputo fractional organelle (ALGOS caputo_fractional.py port)"
            .to_string(),
        contracts: vec![
            Contract {
                op: "gamma".to_string(),
                description: "Lanczos Gamma(z); handler-enforced: gamma pole at non-positive integers, integers within 2^53".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["z"],"properties":{"z":{"type":"number"}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "derivative".to_string(),
                description: "Caputo derivative at each t; handler-enforced: alpha in (0,1) exclusive, equal-length non-empty f/t, strictly increasing t, integers within 2^53, 10000000 work cap".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["f","t","alpha"],"properties":{"f":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"number"}},"t":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"number"}},"alpha":{"type":"number","minimum":0,"maximum":1}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "decay".to_string(),
                description: "Power-law decay t^(alpha-1)/Gamma(alpha); handler-enforced: alpha > 0 exclusive, t >= 0 and t > 0 when alpha < 1, integers within 2^53".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["t","alpha"],"properties":{"t":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"number","minimum":0}},"alpha":{"type":"number","minimum":0},"scale":{"type":"number","default":1.0}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "ssm_step".to_string(),
                description: "Fractional SSM step over history; handler-enforced: alpha > 0 exclusive, dt > 0 exclusive, A/C/h_history shapes match B dimension, integers within 2^53, 10000000 work cap".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["h_history","x","alpha","A","B","C"],"properties":{"h_history":{"type":"array","items":{"type":"array","items":{"type":"number"}}},"x":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"number"}},"alpha":{"type":"number","minimum":0},"A":{"type":"array","items":{"type":"array","items":{"type":"number"}}},"B":{"type":"array","minItems":1,"items":{"type":"array","items":{"type":"number"}}},"C":{"type":"array","minItems":1,"items":{"type":"array","items":{"type":"number"}}},"dt":{"type":"number","minimum":0,"default":0.1}}}),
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
