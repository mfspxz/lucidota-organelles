//! ref-hdc (codon `hd`) — exact port of remote-migrations/diogenes/ALGOS/hdc.py incl. CPython MT19937 Random for random/symbol vectors (seed int; symbol seed = sha256(symbol)[:8] big-endian, as Python). ReadOnly, Proven.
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
/// Wave142: canonical identity (non-blank unpadded, <=4096 chars, no
/// control/invisible/bidi lookalikes).
fn canonical(s: &str) -> bool {
    !s.trim().is_empty()
        && s.trim() == s
        && s.chars().count() <= 4096
        && !s.chars().any(|c| c.is_control() || is_invisible(c))
}

#[allow(dead_code)]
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
        if k == 0 {
            0
        } else if k <= 32 {
            (self.genrand_uint32() >> (32 - k)) as u64
        } else {
            ((self.genrand_uint32() as u64) << 32) | self.genrand_uint32() as u64
        }
    }
    pub fn random(&mut self) -> f64 {
        let a = (self.genrand_uint32() >> 5) as f64;
        let b = (self.genrand_uint32() >> 6) as f64;
        (a * 67108864.0 + b) / 9007199254740992.0
    }
    pub fn randbelow(&mut self, n: usize) -> usize {
        if n <= 1 {
            return 0;
        }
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

pub fn random_vector(dim: usize, seed: Option<i128>) -> Vec<i64> {
    // Python random.Random(None) seeds from OS entropy: unreproducible by
    // design; the organelle requires an explicit seed (input boundary).
    let mut rng = PyRandom::new(seed.unwrap_or(0));
    (0..dim)
        .map(|_| if rng.getrandbits(1) == 1 { 1 } else { -1 })
        .collect()
}
pub fn symbol_vector(symbol: &str, dim: usize) -> Vec<i64> {
    use sha2::Digest;
    let digest = sha2::Sha256::digest(symbol.as_bytes());
    let seed = u64::from_be_bytes(digest[..8].try_into().unwrap());
    random_vector(dim, Some(seed as i128))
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

fn vec_i64(v: &Value, what: &str) -> Result<Vec<i64>, OrganelleError> {
    let a = v
        .as_array()
        .ok_or_else(|| err(format!("{what}: expected array, got {}", shape(v))))?;
    if a.len() > 100_000 {
        return Err(err("vector exceeds 100000 elements"));
    }
    a.iter()
        .enumerate()
        .map(|(i, x)| {
            x.as_i64()
                .ok_or_else(|| err(format!("{what}[{i}]: expected integer, got {}", shape(x))))
        })
        .collect()
}
fn bipolar_prescan(v: &Value, what: &str) -> Result<(), OrganelleError> {
    // Wave111: every vector was converted before any bipolar check, so
    // a mistyped later vector masked a non-bipolar earlier one.
    if let Some(a) = v.as_array() {
        if a.is_empty() {
            return Err(err(format!("{what}: vector must not be empty")));
        }
        for (i, x) in a.iter().enumerate() {
            if let Some(n) = x.as_i64() {
                if n != 1 && n != -1 {
                    return Err(err(format!(
                        "{what}[{i}]: vector elements must be bipolar (+1/-1)"
                    )));
                }
            }
        }
    }
    Ok(())
}
fn bipolar(v: &[i64]) -> Result<(), OrganelleError> {
    if v.is_empty() {
        return Err(err("vector must not be empty"));
    }
    if v.iter().any(|x| *x != 1 && *x != -1) {
        return Err(err("vector elements must be bipolar (+1/-1)"));
    }
    Ok(())
}
fn dim_of(input: &Value) -> Result<usize, OrganelleError> {
    match input.get("dim") {
        None => Ok(10000),
        Some(v) => {
            let d = v
                .as_u64()
                .ok_or_else(|| err(format!("dim: expected integer, got {}", shape(v))))?;
            if d == 0 || d > 1_000_000 {
                return Err(err("dim out of range"));
            }
            Ok(d as usize)
        }
    }
}
pub fn bind(a: &[i64], b: &[i64]) -> Result<Vec<i64>, OrganelleError> {
    if a.len() != b.len() {
        return Err(err("vectors must have equal length"));
    }
    a.iter()
        .zip(b)
        .map(|(x, y)| {
            x.checked_mul(*y)
                .ok_or_else(|| err("vector element overflow"))
        })
        .collect()
}
pub fn bundle(vectors: &[Vec<i64>]) -> Result<Vec<i64>, OrganelleError> {
    if vectors.is_empty() {
        return Err(err("at least one vector is required"));
    }
    let dim = vectors[0].len();
    if vectors.iter().any(|v| v.len() != dim) {
        return Err(err("vectors must have equal length"));
    }
    // i128 sums: i64 overflow lost a finite majority sign.
    let mut sums = vec![0i128; dim];
    for v in vectors {
        for (i, x) in v.iter().enumerate() {
            sums[i] = sums[i]
                .checked_add(*x as i128)
                .ok_or_else(|| err("vector element overflow"))?;
        }
    }
    Ok(sums.iter().map(|&x| if x >= 0 { 1 } else { -1 }).collect())
}
pub fn permute(v: &[i64], shifts: i64) -> Vec<i64> {
    if v.is_empty() {
        return Vec::new();
    }
    let s = shifts.rem_euclid(v.len() as i64) as usize;
    if s == 0 {
        return v.to_vec();
    }
    let mut out = v[v.len() - s..].to_vec();
    out.extend_from_slice(&v[..v.len() - s]);
    out
}
pub fn hdc_similarity(a: &[i64], b: &[i64]) -> Result<f64, OrganelleError> {
    if a.len() != b.len() {
        return Err(err("vectors must have equal length"));
    }
    if a.is_empty() {
        return Err(err("vectors must not be empty"));
    }
    // i128 total: i64 overflow lost a finite similarity.
    let mut total: i128 = 0;
    for (x, y) in a.iter().zip(b) {
        total = total
            .checked_add((*x as i128) * (*y as i128))
            .ok_or_else(|| err("vector element overflow"))?;
    }
    Ok(total as f64 / a.len() as f64)
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "random_vector" => {
            check_fields(input, &["seed", "dim"])?;
            let dim = dim_of(input)?;
            // Wave111: Python int seeds are arbitrary precision; seeds
            // above i64::MAX (valid u64 JSON integers) were rejected.
            let seed_v = field(input, "seed")?;
            let seed: i128 = match seed_v.as_i64() {
                Some(s) => s as i128,
                None => seed_v
                    .as_u64()
                    .map(|s| s as i128)
                    .ok_or_else(|| err(format!("seed: expected integer, got {}", shape(seed_v))))?,
            };
            Ok(serde_json::json!({"vector": random_vector(dim, Some(seed)), "dim": dim}))
        }
        "symbol_vector" => {
            check_fields(input, &["symbol", "dim"])?;
            let dim = dim_of(input)?;
            let symbol_v = field(input, "symbol")?;
            let symbol = symbol_v
                .as_str()
                .ok_or_else(|| err(format!("symbol: expected string, got {}", shape(symbol_v))))?;
            if !canonical(symbol) {
                return Err(err(
                    "symbol: canonical identity required (non-blank unpadded, <=4096 chars, no controls)",
                ));
            }
            Ok(
                serde_json::json!({"vector": symbol_vector(symbol, dim), "dim": dim, "symbol": symbol}),
            )
        }
        "bind" => {
            check_fields(input, &["a", "b"])?;
            let (av, bv) = (field(input, "a")?, field(input, "b")?);
            bipolar_prescan(av, "a")?;
            bipolar_prescan(bv, "b")?;
            let (a, b) = (vec_i64(av, "a")?, vec_i64(bv, "b")?);
            bipolar(&a)?;
            bipolar(&b)?;
            Ok(serde_json::json!({"vector": bind(&a, &b)?}))
        }
        "bundle" => {
            check_fields(input, &["vectors"])?;
            let vectors_v = field(input, "vectors")?;
            let arr = vectors_v
                .as_array()
                .ok_or_else(|| err(format!("vectors: expected array, got {}", shape(vectors_v))))?;
            if arr.len() > 100_000 {
                return Err(err("vectors exceed 100000 entries"));
            }
            // Borrowed shape cap before converting any vector.
            let work: usize = arr
                .iter()
                .map(|v| v.as_array().map_or(0, |a| a.len()))
                .sum();
            if work > 10_000_000 {
                return Err(err("bundle work exceeds 10000000 elements"));
            }
            for (vi, v) in arr.iter().enumerate() {
                bipolar_prescan(v, &format!("vectors[{vi}]"))?;
            }
            let vecs: Vec<Vec<i64>> = arr
                .iter()
                .enumerate()
                .map(|(vi, v)| vec_i64(v, &format!("vectors[{vi}]")))
                .collect::<Result<_, _>>()?;
            for v in &vecs {
                bipolar(v)?;
            }
            Ok(serde_json::json!({"vector": bundle(&vecs)?}))
        }
        "permute" => {
            check_fields(input, &["vector", "shifts"])?;
            let shifts = match input.get("shifts") {
                None => 1,
                Some(v) => v
                    .as_i64()
                    .ok_or_else(|| err(format!("shifts: expected integer, got {}", shape(v))))?,
            };
            let vector_v = field(input, "vector")?;
            Ok(serde_json::json!({"vector": permute(&vec_i64(vector_v, "vector")?, shifts)}))
        }
        "similarity" => {
            check_fields(input, &["a", "b"])?;
            let (av, bv) = (field(input, "a")?, field(input, "b")?);
            bipolar_prescan(av, "a")?;
            bipolar_prescan(bv, "b")?;
            let (a, b) = (vec_i64(av, "a")?, vec_i64(bv, "b")?);
            bipolar(&a)?;
            bipolar(&b)?;
            Ok(serde_json::json!({"similarity": hdc_similarity(&a, &b)?}))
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
        name: "hdc".to_string(),
        codon: "hd".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference hyperdimensional computing organelle (ALGOS hdc.py port)"
            .to_string(),
        contracts: vec![
            Contract {
                op: "random_vector".to_string(),
                description:
                    "Bipolar random vector, CPython-Random-exact for int seed; dim optional; dim defaults to 10000"
                        .to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["seed"],"properties":{"seed":{"type":"integer"},"dim":{"type":"integer","minimum":1,"maximum":1000000,"default":10000}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "symbol_vector".to_string(),
                description: "Deterministic symbol vector (sha256-seeded); dim optional; dim defaults to 10000; canonical identity symbol"
                    .to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["symbol"],"properties":{"symbol":{"type":"string","minLength":1,"maxLength":4096},"dim":{"type":"integer","minimum":1,"maximum":1000000,"default":10000}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "bind".to_string(),
                description: "Elementwise product of bipolar vectors; equal length".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["a","b"],"properties":{"a":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"integer","enum":[-1,1]}},"b":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"integer","enum":[-1,1]}}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "bundle".to_string(),
                description: "Majority bundle of bipolar vectors (ties -> +1); equal length; 10000000 bundle work".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["vectors"],"properties":{"vectors":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"integer","enum":[-1,1]}}}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "permute".to_string(),
                description: "Cyclic shift; shifts optional; shifts defaults to 1; vector elements any integers, not bipolar".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["vector"],"properties":{"vector":{"type":"array","maxItems":100000,"items":{"type":"integer"}},"shifts":{"type":"integer","default":1}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "similarity".to_string(),
                description: "Cosine-equivalent bipolar similarity in [-1,1]; equal length".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["a","b"],"properties":{"a":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"integer","enum":[-1,1]}},"b":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"integer","enum":[-1,1]}}}}),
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
