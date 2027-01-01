//! ref-minhash (codon `mh`) — exact port of remote-migrations/diogenes/ALGOS/minhash.py (BLAKE2b-8 seeded hashes, signature/similarity/shingles). ReadOnly, Proven.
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

/// Wave136: extended invisible set (variation selectors incl.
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
/// Wave136: name the actual JSON shape; non-object inputs and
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
/// Wave136: missing vs null vs mistyped are distinct error classes.
#[allow(dead_code)]
fn field<'a>(input: &'a Value, key: &str) -> Result<&'a Value, OrganelleError> {
    field_named(input, key, key)
}
#[allow(dead_code)]
fn field_named<'a>(input: &'a Value, key: &str, name: &str) -> Result<&'a Value, OrganelleError> {
    input
        .get(key)
        .ok_or_else(|| err(format!("{name}: missing required field")))
}
/// Wave104: canonical identity (<=4096 chars, no control/invisible/bidi).
fn canonical(s: &str) -> bool {
    !s.trim().is_empty()
        && s.trim() == s
        && s.chars().count() <= 4096
        && !s.chars().any(|c| c.is_control() || is_invisible(c))
}

fn str_list(v: &Value, name: &str) -> Result<Vec<String>, OrganelleError> {
    v.as_array()
        .ok_or_else(|| {
            err(format!(
                "{name}: expected string or array of strings, got {}",
                shape(v)
            ))
        })?
        .iter()
        .enumerate()
        .map(|(i, x)| {
            x.as_str()
                .map(|s| s.to_string())
                .ok_or_else(|| err(format!("{name}[{i}]: expected string, got {}", shape(x))))
        })
        .collect()
}

// ---- BLAKE2b (RFC 7693), unkeyed, variable output length: exact port of
// hashlib.blake2b(data, digest_size=8) semantics used by minhash.py. ----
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
pub const MAX64: u64 = u64::MAX;
fn hash_seed_token(seed: u32, token: &str) -> u64 {
    let mut data = seed.to_be_bytes().to_vec();
    data.extend_from_slice(token.as_bytes());
    u64::from_be_bytes(blake2b(8, &data).try_into().unwrap())
}
pub fn signature(tokens: &[String], k: usize) -> Result<Vec<u64>, OrganelleError> {
    if k == 0 || k > 100_000 {
        return Err(err("k must be in 1..=100000"));
    }
    let toks: std::collections::HashSet<&str> = tokens
        .iter()
        .map(|t| t.as_str())
        .filter(|t| !t.is_empty())
        .collect();
    if toks.is_empty() {
        return Ok(vec![MAX64; k]);
    }
    if k.checked_mul(toks.len()).is_none_or(|n| n > 10_000_000) {
        return Err(err("signature work k*tokens exceeds 10000000 cap"));
    }
    // Wave104: work counted tokens, not bytes hashed; long
    // tokens multiplied the real hashing work unbounded.
    let token_bytes: usize = toks.iter().map(|t| t.len()).sum();
    if k.checked_mul(token_bytes).is_none_or(|n| n > 64_000_000) {
        return Err(err("signature hash byte work exceeds 64000000 budget"));
    }
    Ok((0..k as u32)
        .map(|i| toks.iter().map(|t| hash_seed_token(i, t)).min().unwrap())
        .collect())
}
pub fn similarity(sig_a: &[u64], sig_b: &[u64]) -> Result<f64, OrganelleError> {
    if sig_a.len() != sig_b.len() {
        return Err(err("signatures must have equal length"));
    }
    if sig_a.is_empty() {
        return Err(err("signatures must not be empty"));
    }
    Ok(sig_a.iter().zip(sig_b).filter(|(a, b)| a == b).count() as f64 / sig_a.len() as f64)
}
pub fn shingles(text: &str, width: usize) -> Result<Vec<String>, OrganelleError> {
    if width == 0 {
        return Err(err("width must be positive"));
    }
    let words: Vec<&str> = text.split_whitespace().collect();
    // Wave104: invisible/bidi lookalike words were distinct
    // shingles beside the plain word.
    if words.iter().any(|w| !canonical(w)) {
        return Err(err("shingle words must be canonical identity"));
    }
    let mut set: std::collections::HashSet<String> = std::collections::HashSet::new();
    if words.len() < width {
        if !words.is_empty() {
            set.insert(words.join(" "));
        }
    } else {
        for i in 0..=(words.len() - width) {
            set.insert(words[i..i + width].join(" "));
        }
    }
    let mut out: Vec<String> = set.into_iter().collect();
    out.sort();
    Ok(out)
}
fn int_or(input: &Value, key: &str, default: u64, max: u64) -> Result<usize, OrganelleError> {
    match input.get(key) {
        None => Ok(default as usize),
        Some(v) => v
            .as_u64()
            .filter(|n| *n >= 1 && *n <= max)
            .map(|n| n as usize)
            .ok_or_else(|| {
                err(format!(
                    "{key} must be an integer in 1..={max}, got {}",
                    shape(v)
                ))
            }),
    }
}
fn tokens_from(input: &Value, key: &str) -> Result<Vec<String>, OrganelleError> {
    // width is validated even for list tokens (was silently ignored) and
    // before the required field, so a mistyped width is never masked.
    let width = int_or(input, "width", 5, 100_000)?;
    let value = field(input, key)?;
    if let Some(text) = value.as_str() {
        cap_chars(text, key)?;
        let sh = shingles(text, width)?;
        cap_len(sh.len(), "tokens")?;
        return Ok(sh);
    }
    if let Some(arr) = value.as_array() {
        cap_len(arr.len(), "tokens")?;
    }
    let toks = str_list(value, key)?;
    // Empty tokens are established valid input (filtered by signature());
    // whitespace-only or padded tokens are distinct identities, rejected.
    // Wave104: canonical identity; invisible/bidi lookalike
    // tokens were distinct set members beside the plain token.
    if toks
        .iter()
        .any(|t| !t.is_empty() && (!canonical(t) || t.chars().any(|c| c.is_whitespace())))
    {
        return Err(err(
            "tokens must be non-blank, unpadded, <=4096 chars, no whitespace/control",
        ));
    }
    Ok(toks)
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
fn cap_chars(s: &str, what: &str) -> Result<(), OrganelleError> {
    if s.chars().count() > 1_000_000 {
        return Err(err(format!("{what} exceeds 1000000 char cap")));
    }
    Ok(())
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "signature" => {
            check_fields(input, &["tokens", "width", "k"])?;
            let k = int_or(input, "k", 128, 100_000)?;
            let toks = tokens_from(input, "tokens")?;
            let sig = signature(&toks, k)?;
            let distinct: std::collections::HashSet<&str> = toks
                .iter()
                .map(|t| t.as_str())
                .filter(|t| !t.is_empty())
                .collect();
            Ok(serde_json::json!({"signature": sig, "k": k, "n_tokens": distinct.len()}))
        }
        "similarity" => {
            if input.get("sig_a").is_some() || input.get("sig_b").is_some() {
                check_fields(input, &["sig_a", "sig_b"])?;
                for key in ["sig_a", "sig_b"] {
                    if let Some(arr) = input[key].as_array() {
                        cap_len(arr.len(), key)?;
                    }
                }
                let get = |key: &str| -> Result<Vec<u64>, OrganelleError> {
                    field(input, key)?
                        .as_array()
                        .ok_or_else(|| {
                            err(format!("{key}: expected array, got {}", shape(&input[key])))
                        })?
                        .iter()
                        .enumerate()
                        .map(|(i, v)| {
                            v.as_u64().ok_or_else(|| {
                                err(format!("{key}[{i}]: expected u64, got {}", shape(v)))
                            })
                        })
                        .collect()
                };
                let (a, b) = (get("sig_a")?, get("sig_b")?);
                return Ok(serde_json::json!({"similarity": similarity(&a, &b)?, "k": a.len()}));
            }
            check_fields(input, &["a", "b", "width", "k"])?;
            let k = int_or(input, "k", 128, 100_000)?;
            let a = signature(&tokens_from(input, "a")?, k)?;
            let b = signature(&tokens_from(input, "b")?, k)?;
            Ok(serde_json::json!({"similarity": similarity(&a, &b)?, "k": k}))
        }
        "shingles" => {
            check_fields(input, &["text", "width"])?;
            let width = int_or(input, "width", 5, 100_000)?;
            let text = field(input, "text")?.as_str().ok_or_else(|| {
                err(format!(
                    "text: expected string, got {}",
                    shape(&input["text"])
                ))
            })?;
            cap_chars(text, "text")?;
            let sh = shingles(text, width)?;
            Ok(serde_json::json!({"shingles": sh, "width": width}))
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
        name: "minhash".to_string(),
        codon: "mh".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference MinHash organelle (ALGOS minhash.py port)".to_string(),
        contracts: vec![
            Contract {
                op: "signature".to_string(),
                description: "MinHash signature of tokens (or text shingles); k/width optional"
                    .to_string(),
                input_schema: serde_json::json!({"type":"object","required":["tokens"],"additionalProperties":false,"properties":{"tokens":{"maxItems":100000,"description":"string text (shingled by width, at most 1000000 chars) or array of canonical tokens (non-blank unpadded, at most 4096 chars, no whitespace/control/invisible; empty tokens filtered), at most 100000 tokens (handler-enforced)"},"width":{"type":"integer","minimum":1,"maximum":100000,"default":5},"k":{"type":"integer","minimum":1,"maximum":100000,"default":128}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "similarity".to_string(),
                description: "Estimated Jaccard from signatures or token/text sets a/b".to_string(),
                input_schema: serde_json::json!({"type":"object","required":[],"additionalProperties":false,"properties":{"a":{"maxItems":100000,"description":"string text or canonical token array as signature.tokens; either a/b or sig_a/sig_b required (handler-enforced)"},"b":{"maxItems":100000,"description":"string text or canonical token array as signature.tokens (handler-enforced)"},"sig_a":{"type":"array","maxItems":100000,"items":{"type":"integer","minimum":0},"description":"u64 values 0..=18446744073709551615, equal length to sig_b, non-empty (handler-enforced)"},"sig_b":{"type":"array","maxItems":100000,"items":{"type":"integer","minimum":0},"description":"u64 values 0..=18446744073709551615, equal length to sig_a, non-empty (handler-enforced)"},"width":{"type":"integer","minimum":1,"maximum":100000,"default":5},"k":{"type":"integer","minimum":1,"maximum":100000,"default":128}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "shingles".to_string(),
                description: "Word shingles of text; width optional (default 5)".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["text"],"additionalProperties":false,"properties":{"text":{"type":"string","maxLength":1000000},"width":{"type":"integer","minimum":1,"maximum":100000,"default":5}}}),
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
