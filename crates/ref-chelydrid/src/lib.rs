//! ref-chelydrid (codon `ch`) — exact port of
//! remote-migrations/diogenes/ALGOS/chelydrid_ambush.py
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

/// Wave138: extended invisible set (variation selectors incl.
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
/// Wave138: name the actual JSON shape; non-object inputs and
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
/// Wave138: missing vs null vs mistyped are distinct error classes.
#[allow(dead_code)]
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
    // Wave138: element index+type distinct (missing/null/mistyped).
    let arr = v
        .as_array()
        .ok_or_else(|| err(format!("force_series: expected array, got {}", shape(v))))?;
    arr.iter()
        .enumerate()
        .map(|(i, x)| {
            if x.as_u64().is_some_and(|u| u > (1u64 << 53))
                || x.as_i64().is_some_and(|i| i.unsigned_abs() > (1u64 << 53))
            {
                return Err(err(format!(
                    "force_series[{i}]: integer beyond exact f64 range (2^53)"
                )));
            }
            x.as_f64().filter(|f| f.is_finite()).ok_or_else(|| {
                err(format!(
                    "force_series[{i}]: expected finite number, got {}",
                    shape(x)
                ))
            })
        })
        .collect()
}
#[allow(dead_code)]
fn num(input: &Value, key: &str) -> Result<f64, OrganelleError> {
    // Wave138: missing vs null vs mistyped distinct; integers beyond
    // 2^53 in magnitude would round silently through as_f64.
    let v = field(input, key)?;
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
/// Product of `num` divided by product of `den` as (mantissa,
/// exponent), so differences of huge terms align before composing.
fn scaled_term(num: &[f64], den: &[f64]) -> (f64, i32) {
    if num.contains(&0.0) {
        return (0.0, 0);
    }
    let (mut m, mut e) = (1.0f64, 0i32);
    for x in num {
        let (mx, ex) = decompose(*x);
        m *= mx;
        e += ex;
    }
    for x in den {
        let (mx, ex) = decompose(*x);
        m /= mx;
        e -= ex;
    }
    (m, e)
}
/// Wave103: difference of two exponent-space terms; composing each
/// first gave inf-inf=NaN when both overflowed but the difference
/// is finite, and NaN.max(0.0) then silently zeroed velocity.
fn scaled_diff(a: (f64, i32), b: (f64, i32)) -> f64 {
    let e = a.1.max(b.1);
    compose(a.0 * 2f64.powi(a.1 - e) - b.0 * 2f64.powi(b.1 - e), e)
}

pub fn integrate_strike(
    force: &[f64],
    dt: f64,
    m: f64,
    cd: f64,
    rho: f64,
    area: f64,
    v0: f64,
) -> Result<(f64, f64, f64), OrganelleError> {
    if dt <= 0.0 || m <= 0.0 || cd < 0.0 || rho < 0.0 || area < 0.0 || v0 < 0.0 {
        return Err(err("invalid strike parameters"));
    }
    if ![dt, m, cd, rho, area, v0].iter().all(|v| v.is_finite())
        || force.iter().any(|f| !f.is_finite())
    {
        return Err(err("strike parameters must be finite"));
    }
    if force.len() > 1_000_000 {
        return Err(err("force_series capped at 1000000"));
    }
    let (mut v, mut x, mut peak) = (v0, 0.0, v0);
    for f in force {
        let drag = cd * rho * area * v * v.abs() / (2.0 * m);
        let direct = (f / m - drag) * dt;
        // Intermediate overflow (f/m, cd*rho*...) must not lose a
        // finite increment; fall back to exponent-space arithmetic.
        let increment = if direct.is_finite() {
            direct
        } else {
            scaled_diff(
                scaled_term(&[*f, dt], &[m]),
                scaled_term(&[cd, rho, area, v, v.abs(), dt], &[2.0, m]),
            )
        };
        v = (v + increment).max(0.0);
        x += v * dt;
        peak = peak.max(v);
    }
    if ![v, x, peak].iter().all(|n| n.is_finite()) {
        return Err(err("strike result is not finite"));
    }
    Ok((v, x, peak))
}
pub fn pulse_force(peak_force: f64, steps: i64) -> Result<Vec<f64>, OrganelleError> {
    if peak_force < 0.0 || !peak_force.is_finite() || !(1..=1_000_000).contains(&steps) {
        return Err(err(
            "peak_force non-negative and steps in [1, 1000000] required",
        ));
    }
    let mid = (steps - 1) as f64 / 2.0;
    let denom = mid.max(1.0);
    Ok((0..steps)
        .map(|i| peak_force * (1.0 - (i as f64 - mid).abs() / denom).max(0.0))
        .collect())
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "integrate" => {
            check_keys(
                input,
                &[
                    "force_series",
                    "dt",
                    "m_head",
                    "drag_cd",
                    "fluid_density",
                    "area",
                    "v0",
                ],
            )?;
            // Optionals first: mistyped drag/fluid/area/v0 must not be
            // masked by force_series/dt/m_head errors.
            let drag_cd = num_or(input, "drag_cd", 0.3)?;
            let fluid_density = num_or(input, "fluid_density", 1000.0)?;
            let area = num_or(input, "area", 0.001)?;
            let v0 = num_or(input, "v0", 0.0)?;
            // Wave103: dt/m_head before force element conversion;
            // their type errors were masked by element errors.
            let dt = num(input, "dt")?;
            let m_head = num(input, "m_head")?;
            let _force_v = field(input, "force_series")?;
            // Force cap before element conversion/cloning.
            if input["force_series"]
                .as_array()
                .is_some_and(|a| a.len() > 1_000_000)
            {
                return Err(err("force_series exceeds 1000000 cap"));
            }
            let (v, x, peak) = integrate_strike(
                &f64_list(&input["force_series"])?,
                dt,
                m_head,
                drag_cd,
                fluid_density,
                area,
                v0,
            )?;
            Ok(serde_json::json!({"velocity": v, "distance": x, "peak_velocity": peak}))
        }
        "pulse" => {
            check_keys(input, &["peak_force", "steps"])?;
            let steps_v = field(input, "steps")?;
            let steps = steps_v
                .as_i64()
                .ok_or_else(|| err(format!("steps: expected integer, got {}", shape(steps_v))))?;
            Ok(serde_json::json!({"force_series": pulse_force(
            num(input, "peak_force")?,
            steps)?}))
        }
        "burst" => {
            check_keys(
                input,
                &["work_value", "cost_drag", "urgency_force", "steps"],
            )?;
            let steps = match input.get("steps") {
                None => 12i64,
                Some(v) => v
                    .as_i64()
                    .ok_or_else(|| err(format!("steps: expected integer, got {}", shape(v))))?,
            };
            // work_value before urgency/cost so its type error is not
            // masked by theirs.
            let work_value = num(input, "work_value")?;
            let urgency = num(input, "urgency_force")?;
            let cost_drag = num(input, "cost_drag")?;
            if urgency < 0.0 || cost_drag < 0.0 {
                return Err(err("urgency_force and cost_drag must be non-negative"));
            }
            let series = pulse_force(urgency, steps)?;
            let (_, x, _) = integrate_strike(&series, 0.01, 1.0, cost_drag, 1.0, 1.0, 0.0)?;
            let raw_score = work_value * x;
            let score = if raw_score == 0.0 { 0.0 } else { raw_score };
            if !score.is_finite() {
                return Err(err("burst score is not finite"));
            }
            Ok(serde_json::json!({"score": score, "distance": x}))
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
        name: "chelydrid".to_string(),
        codon: "ch".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference chelydrid ambush organelle (ALGOS chelydrid_ambush.py port)"
            .to_string(),
        contracts: vec![
            Contract {
                op: "integrate".to_string(),
                description: "Strike integration under quadratic drag".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"force_series":{"type":"array","maxItems":1000000,"description":"finite numbers, integers at most 2^53 exact (handler-enforced)","items":{"type":"number"}},"dt":{"type":"number","minimum":0,"description":">0 exclusive (handler-enforced)"},"m_head":{"type":"number","minimum":0,"description":">0 exclusive (handler-enforced)"},"drag_cd":{"type":"number","minimum":0,"default":0.3},"fluid_density":{"type":"number","minimum":0,"default":1000},"area":{"type":"number","minimum":0,"default":0.001},"v0":{"type":"number","minimum":0,"default":0}},"required":["force_series","dt","m_head"]}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "pulse".to_string(),
                description: "Triangular pulse force series".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"peak_force":{"type":"number","minimum":0},"steps":{"type":"integer","minimum":1,"maximum":1000000}},"required":["peak_force","steps"]}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "burst".to_string(),
                description: "Burst admission score (composition of pulse+integrate)".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"work_value":{"type":"number"},"cost_drag":{"type":"number","minimum":0},"urgency_force":{"type":"number","minimum":0},"steps":{"type":"integer","minimum":1,"maximum":1000000,"default":12}},"required":["work_value","cost_drag","urgency_force"]}),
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
