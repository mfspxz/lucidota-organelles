//! ref-capybara (codon `ca`) — exact port of
//! remote-migrations/diogenes/ALGOS/capybara_optimization.py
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
#[allow(dead_code)]
/// Wave105: canonical identity (<=4096 chars, no control/invisible/bidi).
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
fn ident(s: &str) -> bool {
    !s.trim().is_empty() && s.trim() == s
}

fn nz(v: f64) -> f64 {
    v + 0.0
}
#[allow(dead_code)]
fn f64_list(v: &Value) -> Result<Vec<f64>, OrganelleError> {
    f64_list_named(v, "x")
}
fn f64_list_named(v: &Value, what: &str) -> Result<Vec<f64>, OrganelleError> {
    let a = v
        .as_array()
        .ok_or_else(|| err(format!("{what}: expected number array, got {}", shape(v))))?;
    if a.len() > 100_000 {
        return Err(err("dimension exceeds 100000"));
    }
    a.iter()
        .enumerate()
        .map(|(i, x)| {
            exact_f64(x).filter(|f| f.is_finite()).ok_or_else(|| {
                err(format!(
                    "{what}[{i}]: expected finite exact number (integers within 2^53), got {}",
                    shape(x)
                ))
            })
        })
        .collect()
}
#[allow(dead_code)]
fn num(input: &Value, key: &str) -> Result<f64, OrganelleError> {
    let v = field(input, key)?;
    exact_f64(v).filter(|f| f.is_finite()).ok_or_else(|| {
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

fn seed_i128(v: &Value) -> Option<i128> {
    // Wave105: Python int seeds are arbitrary precision and PyRandom
    // takes i128; seeds outside i64 were rejected.
    v.as_i64()
        .map(i128::from)
        .or_else(|| v.as_u64().map(i128::from))
}
fn draw(input: &Value, key: &str) -> Result<f64, OrganelleError> {
    if let Some(seed) = input.get("seed") {
        if seed_i128(seed).is_none() {
            return Err(err(format!("seed: expected integer, got {}", shape(seed))));
        }
    }
    if let Some(r) = input.get(key) {
        let r = exact_f64(r).filter(|f| f.is_finite()).ok_or_else(|| {
            err(format!(
                "{key}: expected finite exact number, got {}",
                shape(r)
            ))
        })?;
        if !(0.0..=1.0).contains(&r) {
            return Err(err(format!("{key} must be in [0, 1]")));
        }
        Ok(nz(r))
    } else {
        let seed_v = field(input, "seed")?;
        let seed = seed_i128(seed_v)
            .ok_or_else(|| err(format!("seed: expected integer, got {}", shape(seed_v))))?;
        Ok(PyRandom::new(seed).random())
    }
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "social" => {
            check_fields(input, &["x", "g_best", "k", "r1", "seed"])?;
            // Optionals validated before required vectors so a mistyped
            // k/r1/seed is never masked by malformed x.
            let k = match input.get("k") {
                None => 1,
                Some(v) => v
                    .as_i64()
                    .ok_or_else(|| err(format!("k: expected integer 1 or 2, got {}", shape(v))))?,
            };
            if k != 1 && k != 2 {
                return Err(err("k is normally 1 or 2"));
            }
            let r = draw(input, "r1")?;
            if let Some(a) = input["x"].as_array() {
                if a.len() > 100_000 {
                    return Err(err("dimension exceeds 100000"));
                }
            }
            // Wave105: shape precheck from borrowed lengths before
            // converting every element of both vectors.
            if let (Some(a), Some(b)) = (input["x"].as_array(), input["g_best"].as_array()) {
                if a.is_empty() || a.len() != b.len() {
                    return Err(err("x and g_best must share non-empty dimension"));
                }
            }
            let x = f64_list_named(field(input, "x")?, "x")?;
            let g = f64_list_named(field(input, "g_best")?, "g_best")?;
            if x.is_empty() || x.len() != g.len() {
                return Err(err("x and g_best must share non-empty dimension"));
            }
            // Scaled form of xi + r*(gj - k*xi): cancelling extremes
            // stay finite instead of overflowing the difference.
            let out: Vec<f64> = x
                .iter()
                .zip(&g)
                .map(|(xi, gj)| {
                    let m = xi.abs().max(gj.abs());
                    if m == 0.0 {
                        nz(*xi)
                    } else {
                        nz(m * (xi / m + r * (gj / m - k as f64 * (xi / m))))
                    }
                })
                .collect();
            if out.iter().any(|v| !v.is_finite()) {
                return Err(err("social result non-finite"));
            }
            Ok(serde_json::json!({"x": out, "r1": r}))
        }
        "evasion_delta" => {
            check_fields(input, &["t", "t_max", "delta_max", "alpha"])?;
            let dm = num_or(input, "delta_max", 1.0)?;
            let alpha = num_or(input, "alpha", 3.0)?;
            let t = field(input, "t")?
                .as_i64()
                .ok_or_else(|| err(format!("t: expected integer, got {}", shape(&input["t"]))))?;
            let t_max = field(input, "t_max")?.as_i64().ok_or_else(|| {
                err(format!(
                    "t_max: expected integer, got {}",
                    shape(&input["t_max"])
                ))
            })?;
            if t.unsigned_abs() > 9_007_199_254_740_992
                || t_max.unsigned_abs() > 9_007_199_254_740_992
            {
                return Err(err("t/t_max must be exact integers within 2^53"));
            }
            if t < 0 || t_max <= 0 || dm < 0.0 || alpha < 0.0 {
                return Err(err("invalid evasion schedule"));
            }
            Ok(
                serde_json::json!({"delta": nz(dm * (-alpha * t.min(t_max) as f64 / t_max as f64).exp())}),
            )
        }
        "predator" => {
            check_fields(input, &["x", "delta", "r2", "seed"])?;
            let delta = num(input, "delta")?;
            let x = f64_list_named(field(input, "x")?, "x")?;
            if x.is_empty() {
                return Err(err("x must be non-empty"));
            }
            if delta < 0.0 {
                return Err(err("delta must be non-negative"));
            }
            let r = draw(input, "r2")?;
            let step = (2.0 * r - 1.0) * delta;
            let out: Vec<f64> = x.iter().map(|xi| nz(xi + step * xi)).collect();
            if out.iter().any(|v| !v.is_finite()) {
                return Err(err("predator result non-finite"));
            }
            Ok(serde_json::json!({"x": out, "r2": r}))
        }
        "clamp" => {
            check_fields(input, &["x", "lower", "upper"])?;
            let lo = num(input, "lower")?;
            let hi = num(input, "upper")?;
            let x = f64_list_named(field(input, "x")?, "x")?;
            if x.is_empty() || lo > hi {
                return Err(err("clamp requires non-empty x and lower <= upper"));
            }
            Ok(
                serde_json::json!({"x": x.iter().map(|xi| nz(xi.min(hi).max(lo))).collect::<Vec<_>>()}),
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
        name: "capybara".to_string(),
        codon: "ca".to_string(),
        version: "1.0.0".to_string(),
        description:
            "Reference capybara optimization organelle (ALGOS capybara_optimization.py port)"
                .to_string(),
        contracts: vec![
            Contract {
                op: "social".to_string(),
                description: "Social interaction step toward g_best".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["x","g_best"],"additionalProperties":false,"properties":{"x":{"description":"finite elements, integers within 2^53; x and g_best equal non-empty length where both present","type":"array","minItems":1,"maxItems":100000,"items":{"type":"number"}},"g_best":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"number"}},"k":{"type":"integer","minimum":1,"maximum":2,"default":1},"r1":{"type":"number","minimum":0,"maximum":1},"seed":{"description":"integer seed (i64/u64 range); required when the draw value is absent","type":"integer"}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "evasion_delta".to_string(),
                description: "Exponential evasion schedule".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["t","t_max"],"additionalProperties":false,"properties":{"t":{"description":"integer within 2^53","type":"integer","minimum":0},"t_max":{"type":"integer","minimum":1},"delta_max":{"type":"number","minimum":0,"default":1.0},"alpha":{"type":"number","minimum":0,"default":3.0}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "predator".to_string(),
                description: "Predator evasion step".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["x","delta"],"additionalProperties":false,"properties":{"x":{"description":"finite elements, integers within 2^53; x and g_best equal non-empty length where both present","type":"array","minItems":1,"maxItems":100000,"items":{"type":"number"}},"delta":{"type":"number","minimum":0},"r2":{"type":"number","minimum":0,"maximum":1},"seed":{"description":"integer seed (i64/u64 range); required when the draw value is absent","type":"integer"}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "clamp".to_string(),
                description: "Clamp vector to [lower, upper]".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["x","lower","upper"],"additionalProperties":false,"properties":{"x":{"description":"finite elements, integers within 2^53; x and g_best equal non-empty length where both present","type":"array","minItems":1,"maxItems":100000,"items":{"type":"number"}},"lower":{"type":"number"},"upper":{"type":"number"}}}),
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
