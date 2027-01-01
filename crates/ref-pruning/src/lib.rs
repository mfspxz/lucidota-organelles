//! ref-pruning (codon `dp`) — exact port of
//! remote-migrations/diogenes/ALGOS/decreasing_pruning.py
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
fn cap_len(len: usize, what: &str) -> Result<(), OrganelleError> {
    if len > 100_000 {
        return Err(err(format!("{what} exceeds 100000 cap")));
    }
    Ok(())
}
pub fn prune_probability(t: f64, lam: f64, alpha: f64) -> Result<f64, OrganelleError> {
    // Wave14: NaN comparisons are false and f64::min(NaN, 1.0) == 1.0, so
    // NaN/inf inputs silently became probability 1.0.
    if !t.is_finite()
        || !lam.is_finite()
        || !alpha.is_finite()
        || t < 0.0
        || lam < 0.0
        || alpha < 0.0
    {
        return Err(err("t, lam, and alpha must be finite and non-negative"));
    }
    // Wave102: exp(-alpha*t) underflows (subnormal/0) for large
    // alpha*t while lam*exp(-alpha*t) is still representable;
    // log-domain fallback only in that regime.
    let e = (-alpha * t).exp();
    let p = if e < f64::MIN_POSITIVE && lam > 1.0 {
        (lam.ln() - alpha * t).exp().min(1.0)
    } else {
        (lam * e).min(1.0)
    };
    Ok(if p == 0.0 { 0.0 } else { p })
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    // Wave14: unknown ops are rejected as unknown, not as missing t.
    if !matches!(op, "probability" | "prune_edges") {
        return Err(OrganelleError::not_found(format!(
            "unknown op {}",
            echo(op)
        )));
    }
    check_fields(
        input,
        if op == "probability" {
            &["t", "lam", "alpha"][..]
        } else {
            &["t", "lam", "alpha", "edges", "seed"][..]
        },
    )?;
    // Optionals before t: a mistyped lam/alpha must not be masked by
    // a missing/mistyped t (wave68). Defaults 1.0 / 0.2 preserved.
    let (lam, alpha) = (num_or(input, "lam", 1.0)?, num_or(input, "alpha", 0.2)?);
    let t = num(input, "t")?;
    match op {
        "probability" => Ok(serde_json::json!({
            "probability": prune_probability(t, lam, alpha)?})),
        "prune_edges" => {
            // Seed and probability range before edges: edges shape/cap
            // errors must not mask them (wave68).
            let seed_v = field(input, "seed")?;
            let seed = seed_v.as_i64().ok_or_else(|| {
                err(format!(
                    "seed: expected integer (Python str/None seeds rejected), got {}",
                    shape(seed_v)
                ))
            })?;
            let p = prune_probability(t, lam, alpha)?;
            let edges_v = field(input, "edges")?;
            let edges = edges_v
                .as_array()
                .ok_or_else(|| err(format!("edges: expected array, got {}", shape(edges_v))))?;
            cap_len(edges.len(), "edges")?;
            // Wave102: passthrough total-size budget before cloning
            // kept edges into the output.
            fn value_bytes(v: &Value, budget: &mut usize) -> bool {
                let add = match v {
                    Value::String(s) => s.len() + 2,
                    Value::Array(a) => {
                        return a.iter().all(|x| value_bytes(x, budget));
                    }
                    Value::Object(o) => {
                        return o.iter().all(|(k, x)| {
                            *budget = budget.saturating_sub(k.len() + 3);
                            value_bytes(x, budget)
                        });
                    }
                    _ => 24,
                };
                *budget = budget.saturating_sub(add);
                *budget > 0
            }
            let mut budget = 10_000_000usize;
            if !edges.iter().all(|e| value_bytes(e, &mut budget)) {
                return Err(err("edges total size exceeds 10000000 budget"));
            }
            let mut rng = PyRandom::new(seed as i128);
            let kept: Vec<Value> = edges
                .iter()
                .filter(|_| rng.random() >= p)
                .cloned()
                .collect();
            Ok(serde_json::json!({"kept": kept, "probability": p,
                "n_in": edges.len(), "n_kept": kept.len()}))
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
        name: "pruning".to_string(),
        codon: "dp".to_string(),
        version: "1.0.0".to_string(),
        description:
            "Reference decreasing-rate pruning organelle (ALGOS decreasing_pruning.py port)"
                .to_string(),
        contracts: vec![
            Contract {
                op: "probability".to_string(),
                description: "min(1, lam*exp(-alpha*t))".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["t"],"properties":{"t":{"type":"number","minimum":0},"lam":{"type":"number","minimum":0,"default":1.0},"alpha":{"type":"number","minimum":0,"default":0.2}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "prune_edges".to_string(),
                description: "Keep edges where CPython Random(seed).random() >= p".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["edges","t","seed"],"properties":{"t":{"type":"number","minimum":0},"lam":{"type":"number","minimum":0,"default":1.0},"alpha":{"type":"number","minimum":0,"default":0.2},"edges":{"type":"array","maxItems":100000,"description":"passthrough values preserved; at most 100000 items and 10000000 total size budget (handler-enforced)"},"seed":{"type":"integer","minimum":-9223372036854775808i64,"maximum":9223372036854775807i64}}}),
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
