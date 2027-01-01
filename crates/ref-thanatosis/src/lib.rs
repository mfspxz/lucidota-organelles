//! ref-thanatosis (codon `tn`) — exact port of
//! remote-migrations/diogenes/ALGOS/thanatosis.py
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

/// Wave137: extended invisible set (variation selectors incl.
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
/// Wave137: name the actual JSON shape; non-object inputs and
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
/// Wave137: missing vs null vs mistyped are distinct error classes.
#[allow(dead_code)]
fn field<'a>(input: &'a Value, key: &str) -> Result<&'a Value, OrganelleError> {
    input
        .get(key)
        .ok_or_else(|| err(format!("{key}: missing required field")))
}
#[allow(dead_code)]
/// Wave102: canonical identity (<=4096 chars, no control/invisible/bidi).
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
fn num(input: &Value, key: &str) -> Result<f64, OrganelleError> {
    // Wave137: missing vs null vs mistyped distinct; integers beyond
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
/// Wave137: integer fields distinguish missing/null/mistyped.
fn int_field(input: &Value, key: &str) -> Result<i64, OrganelleError> {
    let v = field(input, key)?;
    v.as_i64().ok_or_else(|| {
        err(format!(
            "{key}: expected integer (Python str/None seeds rejected), got {}",
            shape(v)
        ))
    })
}
#[allow(dead_code)]
fn point(v: &Value) -> Result<(f64, f64), OrganelleError> {
    let a = f64_list(v)?;
    if a.len() != 2 {
        return Err(err("point must be [x, y]"));
    }
    Ok((a[0], a[1]))
}

// CPython random.Random (int seed) exact port, minimal subset: MT19937
// init_by_array + random() (same code as batch3 ref-bandit/ref-hdc).
pub struct PyRandom {
    mt: [u32; 624],
    idx: usize,
}
impl PyRandom {
    pub fn new(seed: i128) -> Self {
        let mut r = PyRandom {
            mt: [0; 624],
            idx: 624,
        };
        let mut key: Vec<u32> = Vec::new();
        let mut s = seed.unsigned_abs();
        if s == 0 {
            key.push(0);
        }
        while s > 0 {
            key.push((s & 0xffff_ffff) as u32);
            s >>= 32;
        }
        r.init_by_array(&key);
        r
    }
    fn init_genrand(&mut self, s: u32) {
        self.mt[0] = s;
        for i in 1..624 {
            self.mt[i] = 1812433253u32
                .wrapping_mul(self.mt[i - 1] ^ (self.mt[i - 1] >> 30))
                .wrapping_add(i as u32);
        }
        self.idx = 624;
    }
    fn init_by_array(&mut self, key: &[u32]) {
        self.init_genrand(19650218);
        let (mut i, mut j) = (1usize, 0usize);
        for _ in 0..624.max(key.len()) {
            self.mt[i] = (self.mt[i]
                ^ ((self.mt[i - 1] ^ (self.mt[i - 1] >> 30)).wrapping_mul(1664525)))
            .wrapping_add(key[j])
            .wrapping_add(j as u32);
            i += 1;
            j += 1;
            if i >= 624 {
                self.mt[0] = self.mt[623];
                i = 1;
            }
            if j >= key.len() {
                j = 0;
            }
        }
        for _ in 0..623 {
            self.mt[i] = (self.mt[i]
                ^ ((self.mt[i - 1] ^ (self.mt[i - 1] >> 30)).wrapping_mul(1566083941)))
            .wrapping_sub(i as u32);
            i += 1;
            if i >= 624 {
                self.mt[0] = self.mt[623];
                i = 1;
            }
        }
        self.mt[0] = 0x8000_0000;
    }
    pub fn genrand_uint32(&mut self) -> u32 {
        if self.idx >= 624 {
            for i in 0..624 {
                let y = (self.mt[i] & 0x8000_0000) | (self.mt[(i + 1) % 624] & 0x7fff_ffff);
                self.mt[i] =
                    self.mt[(i + 397) % 624] ^ (y >> 1) ^ if y & 1 == 1 { 0x9908_b0df } else { 0 };
            }
            self.idx = 0;
        }
        let mut y = self.mt[self.idx];
        self.idx += 1;
        y ^= y >> 11;
        y ^= (y << 7) & 0x9d2c_5680;
        y ^= (y << 15) & 0xefc6_0000;
        y ^= y >> 18;
        y
    }
    pub fn random(&mut self) -> f64 {
        let a = (self.genrand_uint32() >> 5) as f64;
        let b = (self.genrand_uint32() >> 6) as f64;
        (a * 67108864.0 + b) / 9007199254740992.0
    }
}

pub fn acceptance(delta_e: f64, temperature: f64) -> f64 {
    // Direct API: non-finite inputs or negative temperature fail closed
    // instead of yielding NaN.
    if !delta_e.is_finite() || !temperature.is_finite() || temperature < 0.0 {
        return 0.0;
    }
    if delta_e < 0.0 {
        1.0
    } else if temperature <= 0.0 {
        0.0
    } else {
        (-delta_e / temperature).exp()
    }
}
pub fn cooling(k: i64, t0: f64, alpha: f64) -> Result<f64, OrganelleError> {
    if k < 0 || !t0.is_finite() || t0 < 0.0 || !(0.0..=1.0).contains(&alpha) {
        return Err(err("invalid cooling parameters"));
    }
    // k as i32 truncates for k > i32::MAX (powi of a wrapped negative
    // exponent gave inf/JSON null); powf is exact enough there and
    // underflows to 0 for alpha < 1.
    let factor = if k <= i32::MAX as i64 {
        alpha.powi(k as i32)
    } else {
        alpha.powf(k as f64)
    };
    // Wave102: alpha^k underflows (subnormal/0) for large k while
    // t0*alpha^k is still representable; log-domain fallback only
    // in that regime.
    if factor < f64::MIN_POSITIVE && t0 > 1.0 && alpha > 0.0 && alpha < 1.0 && k > 0 {
        return Ok((t0.ln() + k as f64 * alpha.ln()).exp());
    }
    Ok(t0 * factor)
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
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "acceptance" => {
            check_fields(input, &["delta_e", "temperature"])?;
            let temperature = num(input, "temperature")?;
            if temperature < 0.0 {
                return Err(err("temperature must be >= 0"));
            }
            Ok(serde_json::json!({"probability": acceptance(
                num(input, "delta_e")?, temperature)}))
        }
        "cooling" => {
            check_fields(input, &["k", "t0", "alpha"])?;
            // Optionals first: mistyped t0/alpha must not be masked by k.
            let t0 = num_or(input, "t0", 1.0)?;
            let alpha = num_or(input, "alpha", 0.95)?;
            Ok(serde_json::json!({"temperature": cooling(
            int_field(input, "k")?,
            t0, alpha)? + 0.0}))
        }
        "decide" => {
            check_fields(
                input,
                &["delta_e", "k", "t0", "alpha", "seed", "dormancy_floor"],
            )?;
            // Optionals first: mistyped t0/alpha/dormancy_floor must not
            // be masked by missing delta_e/k/seed.
            let t0 = num_or(input, "t0", 1.0)?;
            let alpha = num_or(input, "alpha", 0.95)?;
            let dormancy_floor = num_or(input, "dormancy_floor", 0.05)?;
            if dormancy_floor < 0.0 {
                return Err(err("dormancy_floor must be >= 0"));
            }
            // Wave102: seed before delta_e/cooling; invalid k/alpha
            // masked a mistyped seed.
            let seed = int_field(input, "seed")?;
            let delta_e = num(input, "delta_e")?;
            let temp = cooling(int_field(input, "k")?, t0, alpha)?;
            let p = acceptance(delta_e, temp);
            let draw = PyRandom::new(seed as i128).random();
            Ok(serde_json::json!({"accept": draw <= p, "probability": p,
                "temperature": temp + 0.0,
                "dormant": temp <= dormancy_floor && delta_e >= 0.0}))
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
        name: "thanatosis".to_string(),
        codon: "tn".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference thanatosis organelle (ALGOS thanatosis.py port)".to_string(),
        contracts: vec![
            Contract {
                op: "acceptance".to_string(),
                description: "Annealing acceptance probability".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"delta_e":{"type":"number"},"temperature":{"type":"number","minimum":0}},"required":["delta_e","temperature"]}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "cooling".to_string(),
                description: "Geometric cooling temperature".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"k":{"type":"integer","minimum":0,"maximum":9223372036854775807i64},"t0":{"type":"number","minimum":0,"default":1.0},"alpha":{"type":"number","minimum":0,"maximum":1,"default":0.95}},"required":["k"]}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "decide".to_string(),
                description: "Dormancy decision with seeded draw".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"delta_e":{"type":"number"},"k":{"type":"integer","minimum":0,"maximum":9223372036854775807i64},"t0":{"type":"number","minimum":0,"default":1.0},"alpha":{"type":"number","minimum":0,"maximum":1,"default":0.95},"seed":{"type":"integer","minimum":-9223372036854775808i64,"maximum":9223372036854775807i64},"dormancy_floor":{"type":"number","minimum":0,"default":0.05}},"required":["delta_e","k","seed"]}),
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
