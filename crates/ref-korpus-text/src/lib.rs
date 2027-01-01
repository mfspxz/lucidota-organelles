//! ref-korpus-text (codon `kt`) — exact port of
//! remote-migrations/diogenes/ALGOS/korpus_text.py
//! (batch8 lane Z). ReadOnly, Proven.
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
fn f64_list(v: &Value) -> Result<Vec<f64>, OrganelleError> {
    // Wave138: element index+type distinct.
    let arr = v
        .as_array()
        .ok_or_else(|| err(format!("values: expected array, got {}", shape(v))))?;
    arr.iter()
        .enumerate()
        .map(|(i, x)| {
            exact(x).filter(|f| f.is_finite()).ok_or_else(|| {
                err(format!(
                    "values[{i}]: expected finite number (integers <=2^53), got {}",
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

#[allow(dead_code)]
fn matrix(v: &Value) -> Result<Vec<Vec<f64>>, OrganelleError> {
    v.as_array()
        .ok_or_else(|| err("matrix (array of number arrays) required"))?
        .iter()
        .map(f64_list)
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
    let v = field(input, key)?;
    v.as_str()
        .map(String::from)
        .ok_or_else(|| err(format!("{key}: expected string, got {}", shape(v))))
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
fn cap_str(s: &str, what: &str) -> Result<(), OrganelleError> {
    if s.chars().count() > 1_000_000 {
        return Err(err(format!("{what} exceeds 1000000 chars")));
    }
    Ok(())
}

const B2_IV: [u64; 8] = [
    0x6a09e667f3bcc908,
    0xbb67ae8584caa73b,
    0x3c6ef372fe94f82b,
    0xa54ff53a5f1d36f1,
    0x510e527fade682d1,
    0x9b05688c2b3e6c1f,
    0x1f83d9abfb41bd6b,
    0x5be0cd19137e2179,
];
const B2_SIGMA: [[usize; 16]; 12] = [
    [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15],
    [14, 10, 4, 8, 9, 15, 13, 6, 1, 12, 0, 2, 11, 7, 5, 3],
    [11, 8, 12, 0, 5, 2, 15, 13, 10, 14, 3, 6, 7, 1, 9, 4],
    [7, 9, 3, 1, 13, 12, 11, 14, 2, 6, 5, 10, 4, 0, 15, 8],
    [9, 0, 5, 7, 2, 4, 10, 15, 14, 1, 11, 12, 6, 8, 3, 13],
    [2, 12, 6, 10, 0, 11, 8, 3, 4, 13, 7, 5, 15, 14, 1, 9],
    [12, 5, 1, 15, 14, 13, 4, 10, 0, 7, 6, 3, 9, 2, 8, 11],
    [13, 11, 7, 14, 12, 1, 3, 9, 5, 0, 15, 4, 8, 6, 2, 10],
    [6, 15, 14, 9, 11, 3, 0, 8, 12, 2, 13, 7, 1, 4, 10, 5],
    [10, 2, 8, 4, 7, 6, 1, 5, 15, 11, 9, 14, 3, 12, 13, 0],
    [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15],
    [14, 10, 4, 8, 9, 15, 13, 6, 1, 12, 0, 2, 11, 7, 5, 3],
];
fn blake2b(outlen: usize, data: &[u8]) -> Vec<u8> {
    let mut h = B2_IV;
    h[0] ^= 0x0101_0000 ^ (outlen as u64); // keylen 0, fanout 1, depth 1
    let compress = |h: &mut [u64; 8], block: &[u8], t: u128, last: bool| {
        let mut m = [0u64; 16];
        for i in 0..16 {
            m[i] = u64::from_le_bytes(block[i * 8..i * 8 + 8].try_into().unwrap());
        }
        let mut v = [0u64; 16];
        v[..8].copy_from_slice(h);
        v[8..].copy_from_slice(&B2_IV);
        v[12] ^= t as u64;
        v[13] ^= (t >> 64) as u64;
        if last {
            v[14] = !v[14];
        }
        fn g(v: &mut [u64; 16], a: usize, b: usize, c: usize, d: usize, x: u64, y: u64) {
            v[a] = v[a].wrapping_add(v[b]).wrapping_add(x);
            v[d] = (v[d] ^ v[a]).rotate_right(32);
            v[c] = v[c].wrapping_add(v[d]);
            v[b] = (v[b] ^ v[c]).rotate_right(24);
            v[a] = v[a].wrapping_add(v[b]).wrapping_add(y);
            v[d] = (v[d] ^ v[a]).rotate_right(16);
            v[c] = v[c].wrapping_add(v[d]);
            v[b] = (v[b] ^ v[c]).rotate_right(63);
        }
        for s in &B2_SIGMA {
            g(&mut v, 0, 4, 8, 12, m[s[0]], m[s[1]]);
            g(&mut v, 1, 5, 9, 13, m[s[2]], m[s[3]]);
            g(&mut v, 2, 6, 10, 14, m[s[4]], m[s[5]]);
            g(&mut v, 3, 7, 11, 15, m[s[6]], m[s[7]]);
            g(&mut v, 0, 5, 10, 15, m[s[8]], m[s[9]]);
            g(&mut v, 1, 6, 11, 12, m[s[10]], m[s[11]]);
            g(&mut v, 2, 7, 8, 13, m[s[12]], m[s[13]]);
            g(&mut v, 3, 4, 9, 14, m[s[14]], m[s[15]]);
        }
        for i in 0..8 {
            h[i] ^= v[i] ^ v[i + 8];
        }
    };
    let mut offset = 0usize;
    while data.len() - offset > 128 {
        compress(
            &mut h,
            &data[offset..offset + 128],
            (offset + 128) as u128,
            false,
        );
        offset += 128;
    }
    let mut block = [0u8; 128];
    let rem = &data[offset..];
    block[..rem.len()].copy_from_slice(rem);
    compress(&mut h, &block, data.len() as u128, true);
    let mut out = Vec::with_capacity(64);
    for word in h {
        out.extend_from_slice(&word.to_le_bytes());
    }
    out.truncate(outlen);
    out
}

fn hash_seed_token(seed: u32, token: &str) -> u64 {
    let mut data = seed.to_be_bytes().to_vec();
    data.extend_from_slice(token.as_bytes());
    u64::from_be_bytes(blake2b(8, &data).try_into().unwrap())
}
fn normalize(text: &str) -> String {
    // re.sub(r"\s+", " ", text).strip().lower()
    // Wave138: extended invisibles inside a word minted lookalike
    // shingles beside the plain word; strip them before tokenizing.
    let stripped: String = text.chars().filter(|c| !is_invisible(*c)).collect();
    stripped
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "minhash" => {
            check_fields(input, &["text", "k"])?;
            let k = match input.get("k") {
                None => 64usize,
                Some(v) => v
                    .as_u64()
                    .filter(|k| (1..=4096).contains(k))
                    .ok_or_else(|| err(format!("k must be int in [1,4096], got {}", shape(v))))?
                    as usize,
            };
            let text = text_of(input, "text")?;
            cap_str(&text, "text")?;
            let norm = normalize(&text);
            let words: Vec<&str> = norm.split_whitespace().collect();
            // dedup on word windows; join only after the work cap passes
            let mut windows: Vec<&[&str]> = Vec::new();
            if words.len() < 5 {
                if !words.is_empty() {
                    windows.push(&words[..]);
                }
            } else {
                for i in 0..words.len() - 4 {
                    windows.push(&words[i..i + 5]);
                }
            }
            windows.sort();
            windows.dedup();
            // Wave107: work is bytes hashed, not shingle count: one
            // 50k-char shingle at k=4096 hashed ~200MB under the old cap.
            let shingle_bytes: usize = windows
                .iter()
                .map(|w| w.iter().map(|s| s.len()).sum::<usize>() + w.len().saturating_sub(1))
                .sum();
            if k as u128 * shingle_bytes as u128 > 10_000_000 {
                return Err(err("work cap: k * shingle bytes exceeds 10000000"));
            }
            let shingles: Vec<String> = windows.iter().map(|w| w.join(" ")).collect();
            let sig: Vec<String> = if shingles.is_empty() {
                vec![u64::MAX.to_string(); k]
            } else {
                (0..k as u32)
                    .map(|i| {
                        shingles
                            .iter()
                            .map(|t| hash_seed_token(i, t))
                            .min()
                            .unwrap()
                            .to_string()
                    })
                    .collect()
            };
            Ok(serde_json::json!({"signature": sig, "shingle_count": shingles.len()}))
        }
        "entropy" => {
            check_fields(input, &["text"])?;
            let text = text_of(input, "text")?;
            cap_str(&text, "text")?;
            if text.is_empty() {
                return Ok(serde_json::json!({"entropy": 0.0}));
            }
            let chars: Vec<char> = text.chars().take(10000).collect();
            let mut counts: std::collections::BTreeMap<char, usize> = Default::default();
            for c in &chars {
                *counts.entry(*c).or_insert(0) += 1;
            }
            let total = chars.len() as f64;
            let entropy: f64 = -counts
                .values()
                .map(|&c| {
                    let p = c as f64 / total;
                    p * p.log2()
                })
                .sum::<f64>();
            Ok(serde_json::json!({"entropy": if entropy == 0.0 { 0.0 } else { entropy }}))
        }
        "vector_literal" => {
            check_fields(input, &["values", "int16_max"])?;
            // kernel.mini_embeddings absent from tree: quantized values +
            // INT16_MAX supplied by caller; formatting exact.
            let max = num_or(input, "int16_max", 32767.0)?;
            if max <= 0.0 {
                return Err(err("int16_max must be > 0"));
            }
            let _values_v = field(input, "values")?;
            if input["values"].as_array().map(|a| a.len()).unwrap_or(0) > 100_000 {
                return Err(err("values exceeds 100000 entries"));
            }
            if input["values"].as_array().is_some_and(|a| a.is_empty()) {
                return Err(err("values must be non-empty"));
            }
            let values = f64_list(&input["values"])?;
            let mut parts = Vec::with_capacity(values.len());
            let mut total_chars = 2usize;
            for v in &values {
                let q = v / max;
                if !q.is_finite() {
                    return Err(err("quantized value overflow: non-finite quotient"));
                }
                let part = format!("{:.8}", if q == 0.0 { 0.0 } else { q });
                // Wave107: tiny negatives rounded to -0.00000000.
                let part = if part == "-0.00000000" {
                    "0.00000000".to_string()
                } else {
                    part
                };
                total_chars += part.len() + 1;
                if total_chars > 1_000_000 {
                    return Err(err("vector_literal exceeds 1000000 chars"));
                }
                parts.push(part);
            }
            let lit = format!("[{}]", parts.join(","));
            Ok(serde_json::json!({"vector_literal": lit}))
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
        name: "korpus-text".to_string(),
        codon: "kt".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference KORPUS text math organelle (ALGOS korpus_text.py port)".to_string(),
        contracts: vec![
            Contract {
                op: "minhash".to_string(),
                description: "MinHash signature of normalized text (width-5 shingles)".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["text"],"properties":{"text":{"type":"string","maxLength":1000000},"k":{"type":"integer","minimum":1,"maximum":4096,"default":64}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "entropy".to_string(),
                description: "Shannon entropy (bits) of text chars, first 10000".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["text"],"properties":{"text":{"type":"string","maxLength":1000000}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "vector_literal".to_string(),
                description: "CKDOG vector literal from supplied quantized embedding".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["values"],"properties":{"values":{"type":"array","minItems":1,"maxItems":100000,"description":"finite numbers, integers at most 2^53 exact (handler-enforced)","items":{"type":"number"}},"int16_max":{"type":"number","minimum":0,"default":32767,"description":">0 exclusive (handler-enforced)"}}}),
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
