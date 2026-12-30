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

fn check_fields(input: &Value, allowed: &[&str]) -> Result<(), OrganelleError> {
    let obj = input
        .as_object()
        .ok_or_else(|| err("object input required"))?;
    for k in obj.keys() {
        if !allowed.contains(&k.as_str()) {
            return Err(err(format!("unknown field {k}")));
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
    let a = v.as_array().ok_or_else(|| err("number array required"))?;
    if a.len() > 100_000 {
        return Err(err("dimension exceeds 100000"));
    }
    a.iter()
        .map(|x| {
            exact_f64(x)
                .filter(|f| f.is_finite())
                .ok_or_else(|| err("finite exact numbers required"))
        })
        .collect()
}
#[allow(dead_code)]
fn num(input: &Value, key: &str) -> Result<f64, OrganelleError> {
    exact_f64(&input[key])
        .filter(|f| f.is_finite())
        .ok_or_else(|| err(format!("{key} required (finite number)")))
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

fn draw(input: &Value, key: &str) -> Result<f64, OrganelleError> {
    if let Some(seed) = input.get("seed") {
        if seed.as_i64().is_none() {
            return Err(err("seed must be an integer"));
        }
    }
    if let Some(r) = input.get(key) {
        let r = exact_f64(r)
            .filter(|f| f.is_finite())
            .ok_or_else(|| err(format!("{key} must be a finite exact number")))?;
        if !(0.0..=1.0).contains(&r) {
            return Err(err(format!("{key} must be in [0, 1]")));
        }
        Ok(nz(r))
    } else {
        let seed = input["seed"]
            .as_i64()
            .ok_or_else(|| err("seed required (integer; Python str/None seeds rejected)"))?;
        Ok(PyRandom::new(seed as i128).random())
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
                Some(v) => v.as_i64().ok_or_else(|| err("k must be integer 1 or 2"))?,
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
            let x = f64_list(&input["x"])?;
            let g = f64_list(&input["g_best"])?;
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
            let t = input["t"].as_i64().ok_or_else(|| err("t required"))?;
            let t_max = input["t_max"]
                .as_i64()
                .ok_or_else(|| err("t_max required"))?;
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
            let x = f64_list(&input["x"])?;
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
            let x = f64_list(&input["x"])?;
            if x.is_empty() || lo > hi {
                return Err(err("clamp requires non-empty x and lower <= upper"));
            }
            Ok(
                serde_json::json!({"x": x.iter().map(|xi| nz(xi.min(hi).max(lo))).collect::<Vec<_>>()}),
            )
        }
        _ => Err(OrganelleError::not_found(format!("unknown op {op}"))),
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
                input_schema: serde_json::json!({"type":"object","required":["x","g_best"],"additionalProperties":false,"properties":{"x":{"type":"array","maxItems":100000},"g_best":{"type":"array","maxItems":100000},"k":{"type":"integer","minimum":1,"maximum":2},"r1":{"type":"number","minimum":0,"maximum":1},"seed":{"type":"integer"}}}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "evasion_delta".to_string(),
                description: "Exponential evasion schedule".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["t","t_max"],"additionalProperties":false,"properties":{"t":{"type":"integer"},"t_max":{"type":"integer"},"delta_max":{"type":"number"},"alpha":{"type":"number"}}}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "predator".to_string(),
                description: "Predator evasion step".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["x","delta"],"additionalProperties":false,"properties":{"x":{"type":"array","maxItems":100000},"delta":{"type":"number"},"r2":{"type":"number","minimum":0,"maximum":1},"seed":{"type":"integer"}}}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "clamp".to_string(),
                description: "Clamp vector to [lower, upper]".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["x","lower","upper"],"additionalProperties":false,"properties":{"x":{"type":"array","maxItems":100000},"lower":{"type":"number"},"upper":{"type":"number"}}}),
                mutation_class: None,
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
