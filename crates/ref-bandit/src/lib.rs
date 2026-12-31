//! ref-bandit (codon `ba`) — exact port of ALGOS/bandit_router.py (LinUCB-lite/Thompson/epsilon-greedy select + policy update) incl. CPython MT19937 Random/betavariate sequence for int seeds; module-global policy becomes explicit input/output state. ReadOnly, Proven.
use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
use organelle_manifest::{
    Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
    MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
};
use serde_json::Value;
use std::sync::Arc;
fn err(msg: impl Into<String>) -> OrganelleError {
    OrganelleError::new("rejected", msg)
}

fn str_list(v: &Value) -> Result<Vec<String>, OrganelleError> {
    v.as_array()
        .ok_or_else(|| err("string array required"))?
        .iter()
        .map(|x| {
            x.as_str()
                .map(|s| s.to_string())
                .ok_or_else(|| err("string array required"))
        })
        .collect()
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

// ---- CPython random.Random exact port (int seeds only; str/bytes seeds
// hash via sha512 in CPython and are rejected at the input boundary). ----
pub struct PyRandom {
    mt: [u32; 624],
    idx: usize,
    gauss_next: Option<f64>,
}
impl PyRandom {
    pub fn new(seed: i128) -> Self {
        let mut r = PyRandom {
            mt: [0; 624],
            idx: 624,
            gauss_next: None,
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
    pub fn getrandbits(&mut self, k: u32) -> u64 {
        // Wave113: k=0 shifted a u32 by 32 (panic in debug) and
        // k in 33..64 returned a full 64-bit value.
        if k == 0 {
            0
        } else if k <= 32 {
            (self.genrand_uint32() >> (32 - k)) as u64
        } else if k >= 64 {
            ((self.genrand_uint32() as u64) << 32) | self.genrand_uint32() as u64
        } else {
            let hi = (self.genrand_uint32() >> (64 - k)) as u64;
            (hi << 32) | self.genrand_uint32() as u64
        }
    }
    pub fn random(&mut self) -> f64 {
        let a = (self.genrand_uint32() >> 5) as f64;
        let b = (self.genrand_uint32() >> 6) as f64;
        (a * 67108864.0 + b) / 9007199254740992.0
    }
    pub fn randbelow(&mut self, n: usize) -> usize {
        let k = usize::BITS - n.leading_zeros();
        loop {
            let r = self.getrandbits(k) as usize;
            if r < n {
                return r;
            }
        }
    }
    pub fn gauss(&mut self, mu: f64, sigma: f64) -> f64 {
        if let Some(z) = self.gauss_next.take() {
            return mu + z * sigma;
        }
        let z = self.random() * std::f64::consts::TAU;
        let g2rad = (-2.0 * (1.0 - self.random()).ln()).sqrt();
        self.gauss_next = Some(z.sin() * g2rad);
        mu + z.cos() * g2rad * sigma
    }
    pub fn gammavariate(&mut self, alpha: f64, beta: f64) -> f64 {
        const SG_MAGICCONST: f64 = 2.504077396776274; // 1 + log(4.5)
        if alpha > 1.0 {
            let ainv = (2.0 * alpha - 1.0).sqrt();
            let bbb = alpha - 4.0f64.ln();
            let ccc = alpha + ainv;
            loop {
                let u1 = self.random();
                if !(1e-7 < u1 && u1 < 0.9999999) {
                    continue;
                }
                let u2 = 1.0 - self.random();
                let v = (u1 / (1.0 - u1)).ln() / ainv;
                let x = alpha * v.exp();
                let z = u1 * u1 * u2;
                let r = bbb + ccc * v - x;
                if r + SG_MAGICCONST - 4.5 * z >= 0.0 || r >= z.ln() {
                    return x * beta;
                }
            }
        } else if alpha == 1.0 {
            -(1.0 - self.random()).ln() * beta
        } else {
            loop {
                let u = self.random();
                let b = (std::f64::consts::E + alpha) / std::f64::consts::E;
                let p = b * u;
                let x = if p <= 1.0 {
                    p.powf(1.0 / alpha)
                } else {
                    -((b - p) / alpha).ln()
                };
                let u1 = self.random();
                if p > 1.0 {
                    if u1 <= x.powf(alpha - 1.0) {
                        return x * beta;
                    }
                } else if u1 <= (-x).exp() {
                    return x * beta;
                }
            }
        }
    }
    pub fn betavariate(&mut self, alpha: f64, beta: f64) -> f64 {
        let y = self.gammavariate(alpha, 1.0);
        if y != 0.0 {
            y / (y + self.gammavariate(beta, 1.0))
        } else {
            0.0
        }
    }
}

// Policy state is explicit input/output (Python module-global _POLICY
// becomes a supplied {action: [total_reward, n]} map; update returns the
// new map). Selection math + CPython Random sequence are exact ports.
pub type Policy = std::collections::HashMap<String, [f64; 2]>;

fn check_fields(input: &Value, allowed: &[&str]) -> Result<(), OrganelleError> {
    let obj = input
        .as_object()
        .ok_or_else(|| err("input must be an object"))?;
    for k in obj.keys() {
        if !allowed.contains(&k.as_str()) {
            return Err(err("unknown field"));
        }
    }
    Ok(())
}

fn exact(v: &Value) -> Option<f64> {
    // Integer magnitude compared before f64 conversion: integers beyond
    // 2^53 would silently round through as_f64.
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
fn nz(x: f64) -> f64 {
    if x == 0.0 {
        0.0
    } else {
        x
    }
}

fn invisible(c: char) -> bool {
    // Wave113: bidi/invisible lookalikes passed the controls-only check.
    c.is_control()
        || matches!(
            c,
            '\u{00ad}' | '\u{061c}' | '\u{180e}' | '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{202a}'
                ..='\u{202e}' | '\u{2060}' | '\u{feff}'
        )
}
fn unpadded(s: &str, what: &str) -> Result<(), OrganelleError> {
    if s.trim().is_empty() || s.trim() != s || s.chars().count() > 4096 || s.chars().any(invisible)
    {
        return Err(err(format!(
            "{what} must be non-blank unpadded, <=4096 chars, no controls"
        )));
    }
    Ok(())
}
fn policy_from(input: &Value) -> Result<Policy, OrganelleError> {
    let mut p = Policy::new();
    match input.get("policy") {
        None => Ok(p),
        Some(v) => {
            let o = v
                .as_object()
                .ok_or_else(|| err("policy must be an object"))?;
            if o.len() > 100_000 {
                return Err(err("policy exceeds 100000 entries"));
            }
            if o.keys().map(|k| k.chars().count()).sum::<usize>() > 1_000_000 {
                return Err(err("policy identity chars exceed 1000000"));
            }
            for (k, v) in o {
                unpadded(k, "policy action ids")?;
                let a = v
                    .as_array()
                    .filter(|a| a.len() == 2)
                    .ok_or_else(|| err("policy entries must be [total_reward, n]"))?;
                let total = exact(&a[0])
                    .filter(|x| x.is_finite())
                    .ok_or_else(|| err("policy total_reward must be finite"))?;
                let n = exact(&a[1])
                    .filter(|x| {
                        x.is_finite() && *x >= 0.0 && *x <= 1_000_000_000.0 && x.fract() == 0.0
                    })
                    .ok_or_else(|| err("policy n must be an integer in [0, 1000000000]"))?;
                if n == 0.0 && total != 0.0 {
                    return Err(err("policy total_reward nonzero with n=0"));
                }
                if n > 0.0 && !(total / n).is_finite() {
                    return Err(err("policy reward (total/n) not finite"));
                }
                p.insert(k.clone(), [nz(total), n]);
            }
            Ok(p)
        }
    }
}
fn reward(policy: &Policy, a: &str) -> f64 {
    let s = policy.get(a).copied().unwrap_or([0.0, 0.0]);
    if s[1] != 0.0 {
        nz(s[0] / s[1])
    } else {
        0.0
    }
}
fn policy_json(policy: &Policy) -> Value {
    let mut keys: Vec<&String> = policy.keys().collect();
    keys.sort();
    let mut o = serde_json::Map::new();
    for k in keys {
        o.insert(k.clone(), serde_json::json!(policy[k]));
    }
    Value::Object(o)
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "update" => {
            check_fields(input, &["policy", "updates"])?;
            let mut policy = policy_from(input)?;
            let updates = input["updates"]
                .as_array()
                .ok_or_else(|| err("updates required"))?;
            if updates.len() > 100_000 {
                return Err(err("updates exceed 100000 entries"));
            }
            // Wave113: no total identity budget over updates.
            if updates
                .iter()
                .filter_map(|u| u["action_id"].as_str())
                .map(|a| a.chars().count())
                .sum::<usize>()
                > 1_000_000
            {
                return Err(err("updates identity chars exceed 1000000"));
            }
            for u in updates {
                check_fields(u, &["action_id", "reward"])?;
                let action = u["action_id"]
                    .as_str()
                    .ok_or_else(|| err("action_id required (non-blank string)"))?;
                unpadded(action, "action_id")?;
                let r = exact(&u["reward"])
                    .filter(|x| x.is_finite())
                    .ok_or_else(|| err("reward required (finite number)"))?;
                let s = policy.entry(action.to_string()).or_insert([0.0, 0.0]);
                // Wave113: n past 1e9 produced a policy its own input
                // validation rejects on re-entry.
                if s[1] >= 1_000_000_000.0 {
                    return Err(err("policy n exceeds 1000000000"));
                }
                let total = nz(s[0] + nz(r));
                if !total.is_finite() {
                    return Err(err("policy total_reward overflow"));
                }
                s[0] = total;
                s[1] += 1.0;
            }
            let rewards: serde_json::Map<String, Value> = policy
                .keys()
                .map(|k| (k.clone(), serde_json::json!(reward(&policy, k))))
                .collect();
            Ok(serde_json::json!({"policy": policy_json(&policy), "rewards": rewards}))
        }
        "select" => {
            check_fields(
                input,
                &[
                    "policy",
                    "actions",
                    "algorithm",
                    "epsilon",
                    "seed",
                    "context",
                ],
            )?;
            let algorithm = match input.get("algorithm") {
                None => "linucb",
                Some(v) => match v.as_str() {
                    Some(a @ ("linucb" | "epsilon_greedy" | "thompson")) => a,
                    _ => return Err(err("algorithm must be linucb, epsilon_greedy, or thompson")),
                },
            };
            let epsilon = match input.get("epsilon") {
                None => 0.1,
                Some(v) => exact(v)
                    .filter(|e| e.is_finite() && (0.0..=1.0).contains(e))
                    .ok_or_else(|| err("epsilon must be a number in [0,1]"))?,
            };
            let seed = match input.get("seed") {
                None => 7,
                Some(v) => v.as_i64().ok_or_else(|| err("seed must be an integer"))?,
            };
            // Context norm in scaled parts (max, ratio) so huge finite
            // values do not overflow x*x into inf exploration scores.
            let (ctx_max, ctx_ratio) = match input.get("context") {
                None => (1.0, 1.0),
                Some(v) => {
                    let o = v
                        .as_object()
                        .ok_or_else(|| err("context must be an object"))?;
                    if o.len() > 100_000 {
                        return Err(err("context exceeds 100000 entries"));
                    }
                    if o.keys().map(|k| k.chars().count()).sum::<usize>() > 1_000_000 {
                        return Err(err("context identity chars exceed 1000000"));
                    }
                    for k in o.keys() {
                        unpadded(k, "context keys")?;
                    }
                    if o.is_empty() {
                        (1.0, 1.0)
                    } else {
                        let mut vals = Vec::with_capacity(o.len());
                        for x in o.values() {
                            vals.push(
                                exact(x)
                                    .filter(|x| x.is_finite())
                                    .ok_or_else(|| err("context values must be finite numbers"))?,
                            );
                        }
                        let m = vals.iter().fold(0.0f64, |a, x| a.max(x.abs()));
                        if m == 0.0 {
                            (0.0, 0.0)
                        } else {
                            let ratio = vals.iter().map(|x| (x / m) * (x / m)).sum::<f64>().sqrt();
                            (m, ratio)
                        }
                    }
                }
            };
            let policy = policy_from(input)?;
            // Borrowed shape/identity budget before cloning actions.
            let raw_actions = input["actions"]
                .as_array()
                .ok_or_else(|| err("string array required"))?;
            if raw_actions.len() > 100_000 {
                return Err(err("actions exceed 100000 entries"));
            }
            if raw_actions
                .iter()
                .filter_map(|a| a.as_str())
                .map(|a| a.chars().count())
                .sum::<usize>()
                > 1_000_000
            {
                return Err(err("actions identity chars exceed 1000000"));
            }
            let actions = str_list(&input["actions"])?;
            if actions.is_empty() {
                return Err(err("actions required"));
            }
            let mut seen = std::collections::HashSet::new();
            for a in &actions {
                unpadded(a, "actions")?;
                if !seen.insert(a.clone()) {
                    return Err(err("actions must be unique non-blank strings"));
                }
            }
            let mut rng = PyRandom::new(seed as i128);
            let chosen: String = if algorithm == "epsilon_greedy" && rng.random() < epsilon {
                actions[rng.randbelow(actions.len())].clone()
            } else if algorithm == "thompson" {
                // Python max() keeps the first maximal element; draws in order.
                // Beta params capped at 1e6: beyond that the gamma sampler
                // is numerically meaningless and can fail to terminate.
                let mut best: Option<(String, f64)> = None;
                for a in &actions {
                    let r = reward(&policy, a);
                    let alpha = (1.0 + r.max(0.0)).min(1e6);
                    let beta = (1.0 + (1.0 - r).max(0.0)).min(1e6);
                    let draw = rng.betavariate(alpha, beta);
                    if best.as_ref().map(|(_, s)| draw > *s).unwrap_or(true) {
                        best = Some((a.clone(), draw));
                    }
                }
                best.unwrap().0
            } else {
                // (action, score, halved score): when scores overflow
                // to inf, compare halved sums so ordering survives.
                let mut best: Option<(String, f64, f64)> = None;
                for a in &actions {
                    let n = policy.get(a).copied().unwrap_or([0.0, 0.0])[1];
                    let exploration =
                        ((0.1 / (1.0 + n).sqrt()) * ctx_max * ctx_ratio).min(f64::MAX);
                    let r = reward(&policy, a);
                    let score = r + exploration;
                    let halved = r / 2.0 + exploration / 2.0;
                    let better = match &best {
                        None => true,
                        Some((_, bs, bh)) => {
                            if score.is_finite() && bs.is_finite() {
                                score > *bs
                            } else {
                                halved > *bh
                            }
                        }
                    };
                    if better {
                        best = Some((a.clone(), score, halved));
                    }
                }
                best.unwrap().0
            };
            let n_chosen = policy.get(&chosen).copied().unwrap_or([0.0, 0.0])[1];
            Ok(serde_json::json!({"action_id": chosen,
                "propensity": 1.0 / actions.len() as f64,
                "expected_reward": reward(&policy, &chosen),
                "confidence_bound": 1.0 / (1.0 + n_chosen).sqrt(),
                "algorithm": algorithm}))
        }
        _ => Err(OrganelleError::not_found("unknown op".to_string())),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "bandit".to_string(), codon: "ba".to_string(),
        version: "1.0.0".to_string(), description: "Reference bandit router organelle (ALGOS bandit_router.py port)".to_string(),
        contracts: vec![Contract { op: "update".to_string(), description: "Fold reward updates into supplied policy state, return new policy".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["updates"],"properties":{"policy":{"type":"object","additionalProperties":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"number"}}},"updates":{"type":"array","maxItems":100000,"items":{"type":"object","additionalProperties":false,"required":["action_id","reward"],"properties":{"action_id":{"type":"string","maxLength":4096},"reward":{"type":"number"}}}}}}), mutation_class: None, required_capability: None },
Contract { op: "select".to_string(), description: "LinUCB-lite/Thompson/epsilon-greedy action selection; seed int, policy/context optional".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["actions"],"properties":{"policy":{"type":"object","additionalProperties":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"number"}}},"actions":{"type":"array","maxItems":100000,"items":{"type":"string","maxLength":4096}},"algorithm":{"type":"string","enum":["linucb","epsilon_greedy","thompson"],"default":"linucb"},"epsilon":{"type":"number","minimum":0,"maximum":1,"default":0.1},"seed":{"type":"integer","default":7},"context":{"type":"object","additionalProperties":{"type":"number"}}}}), mutation_class: None, required_capability: None }],
        authority: Authority { mutation_class: MutationClass::ReadOnly,
            declared_valence: Valence::Proven, required_capability: None,
            granted_capabilities: vec![] },
        transports: Transport::all().to_vec(),
        receipt_policy: ReceiptPolicy { content_addressed: true,
            algorithm: RECEIPT_ALGORITHM.to_string(), chain: true },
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
