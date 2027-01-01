//! ref-liquid-time (codon `lt`) — exact port of
//! remote-migrations/diogenes/ALGOS/liquid_time_constant.py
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

fn exact_f64(v: &Value) -> Option<f64> {
    if let Some(u) = v.as_u64() {
        if u > 9_007_199_254_740_992 {
            return None;
        }
    }
    if let Some(i) = v.as_i64() {
        if i.unsigned_abs() > 9_007_199_254_740_992 {
            return None;
        }
    }
    v.as_f64()
}

/// Wave142: extended invisible set (variation selectors incl.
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
/// Wave142: name the actual JSON shape; missing vs null vs mistyped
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
#[allow(dead_code)]
fn f64_list(v: &Value, what: &str) -> Result<Vec<f64>, OrganelleError> {
    let a = v
        .as_array()
        .ok_or_else(|| err(format!("{what}: expected array, got {}", shape(v))))?;
    if a.len() > 100_000 {
        return Err(err("number array too large"));
    }
    a.iter()
        .enumerate()
        .map(|(i, x)| {
            exact_f64(x).filter(|f| f.is_finite()).ok_or_else(|| {
                err(format!(
                    "{what}[{i}]: expected finite exact number, got {}",
                    shape(x)
                ))
            })
        })
        .collect()
}
#[allow(dead_code)]
fn num(input: &Value, key: &str) -> Result<f64, OrganelleError> {
    let v = field(input, key)?;
    exact_f64(v)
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

#[allow(dead_code)]
fn matrix(v: &Value, what: &str) -> Result<Vec<Vec<f64>>, OrganelleError> {
    let rows = v
        .as_array()
        .ok_or_else(|| err(format!("{what}: expected array, got {}", shape(v))))?;
    if rows.len() > 100_000
        || rows
            .iter()
            .map(|r| r.as_array().map_or(0, |a| a.len()))
            .sum::<usize>()
            > 100_000
    {
        return Err(err("matrix too large"));
    }
    rows.iter()
        .enumerate()
        .map(|(i, r)| f64_list(r, &format!("{what}[{i}]")))
        .collect()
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
fn matvec(w: &[Vec<f64>], x: &[f64]) -> Vec<f64> {
    w.iter()
        .map(|row| row.iter().zip(x).map(|(a, b)| a * b).sum())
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

fn sigmoid1(v: f64) -> f64 {
    if v >= 0.0 {
        1.0 / (1.0 + (-v).exp())
    } else {
        v.exp() / (1.0 + v.exp())
    }
}
fn gate(input: &Value, x: &[f64], inp: &[f64]) -> Result<Vec<f64>, OrganelleError> {
    if x.is_empty() || inp.is_empty() {
        return Err(err("x and I must be non-empty"));
    }
    let w = matrix(field(input, "W")?, "W")?;
    let b = f64_list(field(input, "b")?, "b")?;
    // Exact shapes: zip-truncation silently dropped units/inputs.
    if w.len() != x.len()
        || b.len() != x.len()
        || w.iter().any(|row| row.len() != x.len() + inp.len())
    {
        return Err(err("W must be [hidden][hidden+input], b must be [hidden]"));
    }
    let concat: Vec<f64> = x.iter().chain(inp).cloned().collect();
    let mut out = Vec::new();
    for (s, bi) in matvec(&w, &concat).iter().zip(&b) {
        let pre = s + bi;
        if pre.is_nan() {
            return Err(err("gate preactivation is NaN"));
        }
        out.push(sigmoid1(pre));
    }
    Ok(out)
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
/// a*b/c in exponent space (Wave107: dt/tau overflow made xi=0 NaN).
fn scaled_mul_div(a: f64, b: f64, c: f64) -> f64 {
    if a == 0.0 || b == 0.0 {
        return 0.0;
    }
    let (ma, ea) = decompose(a);
    let (mb, eb) = decompose(b);
    let (mc, ec) = decompose(c);
    compose(ma * mb / mc, ea + eb - ec)
}
/// tau/(1+tau*f) without overflow (Wave107: tau*f=inf gave term 0
/// instead of ~1/f; f=0 gives tau exactly).
fn tau_term(tau: f64, f: f64) -> f64 {
    if f == 0.0 {
        tau
    } else if tau * f <= 1.0 {
        tau / (1.0 + tau * f)
    } else {
        let inv_f = 1.0 / f;
        inv_f / (1.0 + inv_f / tau)
    }
}
fn step(input: &Value, x: &[f64], inp: &[f64], dt: f64) -> Result<(Vec<f64>, f64), OrganelleError> {
    let tau = num(input, "tau")?;
    let a = f64_list(field(input, "A")?, "A")?;
    if tau <= 0.0 {
        return Err(err("tau must be > 0"));
    }
    if dt <= 0.0 {
        return Err(err("dt must be > 0"));
    }
    if a.len() != x.len() {
        return Err(err("A must be [hidden]"));
    }
    let f = gate(input, x, inp)?;
    // Wave107: xi*(1-dt*f) - xi*dt/tau + dt*f*ai with the decay term in
    // exponent space and a scaled three-term sum; dt/tau overflow with
    // xi=0 previously produced NaN for a finite result.
    let x_new: Vec<f64> = x
        .iter()
        .zip(&f)
        .zip(&a)
        .map(|((xi, fi), ai)| {
            let terms = [
                xi * (1.0 - dt * fi),
                -scaled_mul_div(*xi, dt, tau),
                dt * fi * ai,
            ];
            let m = terms.iter().fold(0.0f64, |acc, t| acc.max(t.abs()));
            if m == 0.0 || !m.is_finite() {
                terms.iter().sum()
            } else {
                m * terms.iter().map(|t| t / m).sum::<f64>()
            }
        })
        .collect();
    // Divide each term before summing: the mean of huge terms overflowed.
    let n = f.len() as f64;
    let tau_sys = f.iter().map(|fi| tau_term(tau, *fi) / n).sum::<f64>();
    if x_new.iter().any(|v| !v.is_finite()) || !tau_sys.is_finite() {
        return Err(err("step produced non-finite output"));
    }
    Ok((x_new, tau_sys))
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "sigmoid" => {
            check_fields(input, &["x"])?;
            let x = f64_list(field(input, "x")?, "x")?;
            if x.is_empty() {
                return Err(err("x must be non-empty"));
            }
            Ok(serde_json::json!({"y":
                x.iter().map(|v| sigmoid1(*v)).collect::<Vec<_>>()}))
        }
        "f" => {
            check_fields(input, &["x", "I", "W", "b"])?;
            Ok(serde_json::json!({"f": gate(input,
            &f64_list(field(input, "x")?, "x")?, &f64_list(field(input, "I")?, "I")?)?}))
        }
        "step" => {
            check_fields(input, &["x", "I", "W", "b", "tau", "A", "dt"])?;
            let dt = num_or(input, "dt", 0.1)?;
            let (x_new, tau_sys) = step(
                input,
                &f64_list(field(input, "x")?, "x")?,
                &f64_list(field(input, "I")?, "I")?,
                dt,
            )?;
            Ok(serde_json::json!({"x_new": x_new, "tau_sys": tau_sys}))
        }
        "forward" => {
            check_fields(
                input,
                &["I_seq", "W", "b", "tau", "A", "dt", "x0", "x", "I"],
            )?; // x/I: legacy step-shaped input, preserved
                // Legacy x/I are preserved as field names only; mistyped
                // values are rejected, never silently ignored.
            for key in ["x", "I"] {
                if let Some(v) = input.get(key) {
                    f64_list(v, key)?;
                }
            }
            // Optional x0 validated before required sequence/params.
            let x0_early = match input.get("x0") {
                Some(v) => {
                    let x0 = f64_list(v, "x0")?;
                    if let Some(a) = input["A"].as_array() {
                        if x0.len() != a.len() {
                            return Err(err("x0 must be [hidden]"));
                        }
                    }
                    Some(x0)
                }
                None => None,
            };
            let dt = num_or(input, "dt", 0.1)?;
            let seq = matrix(field(input, "I_seq")?, "I_seq")?;
            if seq.is_empty() || seq.iter().any(|r| r.is_empty() || r.len() != seq[0].len()) {
                return Err(err("I_seq must be non-empty with equal non-empty rows"));
            }
            let hidden = f64_list(field(input, "A")?, "A")?.len();
            let work = seq
                .len()
                .saturating_mul(hidden)
                .saturating_mul(hidden.saturating_add(seq[0].len()));
            if work > 10_000_000 {
                return Err(err("forward work too large"));
            }
            if hidden == 0 {
                return Err(err("A must be non-empty"));
            }
            let mut x = if let Some(x0) = x0_early {
                if x0.len() != hidden {
                    return Err(err("x0 must be [hidden]"));
                }
                x0
            } else {
                vec![0.0; hidden]
            };
            let (mut xs, mut taus) = (Vec::new(), Vec::new());
            for inp in &seq {
                let (nx, ts) = step(input, &x, inp, dt)?;
                x = nx;
                xs.push(x.clone());
                taus.push(ts);
            }
            Ok(serde_json::json!({"X": xs, "tau_sys_seq": taus}))
        }
        "init" => {
            check_fields(input, &[])?;
            Err(err(
                "numpy default_rng init not ported; supply explicit W/b/tau/A",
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
        name: "liquid-time".to_string(),
        codon: "lt".to_string(),
        version: "1.0.0".to_string(),
        description:
            "Reference liquid time-constant organelle (ALGOS liquid_time_constant.py port)"
                .to_string(),
        contracts: vec![
            Contract {
                op: "sigmoid".to_string(),
                description: "Stable sigmoid; integers within 2^53".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["x"],"additionalProperties":false,"properties":{"x":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"number"}}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "f".to_string(),
                description: "Gate f = sigmoid(W[x;I]+b); W is [hidden][hidden+input]; integers within 2^53".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["x","I","W","b"],"additionalProperties":false,"properties":{"x":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"number"}},"I":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"number"}},"W":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"number"}}},"b":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"number"}}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "step".to_string(),
                description: "One Euler LTC step; tau > 0 exclusive; dt > 0 exclusive; W is [hidden][hidden+input]; integers within 2^53".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["x","I","W","b","tau","A"],"additionalProperties":false,"properties":{"x":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"number"}},"I":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"number"}},"W":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"number"}}},"b":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"number"}},"tau":{"type":"number","minimum":0},"A":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"number"}},"dt":{"type":"number","minimum":0,"default":0.1}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "forward".to_string(),
                description: "LTC over input sequence; tau > 0 exclusive; dt > 0 exclusive; W is [hidden][hidden+input]; I_seq equal non-empty rows; 10000000 forward work; legacy x/I validated but ignored; integers within 2^53".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["I_seq","W","b","tau","A"],"additionalProperties":false,"properties":{"I_seq":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"number"}}},"W":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"number"}}},"b":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"number"}},"tau":{"type":"number","minimum":0},"A":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"number"}},"dt":{"type":"number","minimum":0,"default":0.1},"x0":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"number"}},"x":{"type":"array","maxItems":100000,"items":{"type":"number"}},"I":{"type":"array","maxItems":100000,"items":{"type":"number"}}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "init".to_string(),
                description: "numpy RNG init; init always rejected".to_string(),
                input_schema: serde_json::json!({"type":"object","required":[],"additionalProperties":false,"properties":{}}),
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
