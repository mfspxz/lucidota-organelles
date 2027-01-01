//! ref-bounded-capture (codon `bt`) — bounded stream capture: middle
//! truncation with loss metadata. Acquired wave2 lane3 cap300 from unmapped
//! `algo:straitjacket-bounded-stream-capture` ("bounded capture, middle
//! truncation with loss metadata"). Output never exceeds max_chars (Unicode
//! scalars); the marker states omitted count + sha256 of the full text, so
//! loss is explicit and verifiable, never silent.
use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
use organelle_manifest::{
    Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
    MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
};
use serde_json::Value;
use std::sync::Arc;
fn err(m: impl Into<String>) -> OrganelleError {
    OrganelleError::new("rejected", m)
}

/// Wave129: extended invisible set (variation selectors incl.
/// supplement, tag chars, Hangul fillers, grapheme joiner, braille
/// blank, ...) — the wave94/95 set let these mint lookalike
/// identities and leak through error echoes.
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
fn type_name(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}
/// Wave129: missing vs null vs mistyped were conflated into one
/// message; distinguish them (schema `required` is not `null`).
fn field<'a>(input: &'a Value, key: &str) -> Result<&'a Value, OrganelleError> {
    match input.get(key) {
        None => Err(err(format!("{key}: missing (required)"))),
        Some(Value::Null) => Err(err(format!("{key}: null not allowed"))),
        Some(v) => Ok(v),
    }
}

use sha2::{Digest, Sha256};
pub fn sha(s: &str) -> String {
    Sha256::digest(s.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
pub const MAX_TEXT_CHARS: usize = 1_000_000;
pub const MAX_MAX_CHARS: usize = 1_000_000;
fn is_extender(c: char) -> bool {
    // Wave129: Indic marks (nukta, vowel signs, virama-adjacent) and
    // other Mn/Mc ranges were missing, so cuts landed inside
    // Devanagari/Bengali/etc. clusters.
    matches!(c, '\u{0300}'..='\u{036f}' | '\u{0483}'..='\u{0489}'
        | '\u{0900}'..='\u{0902}' | '\u{093a}' | '\u{093c}'
        | '\u{093e}'..='\u{0940}' | '\u{0941}'..='\u{0948}'
        | '\u{0949}'..='\u{094c}' | '\u{094d}' | '\u{0951}'..='\u{0957}'
        | '\u{0962}'..='\u{0963}' | '\u{0981}' | '\u{09bc}'
        | '\u{09be}'..='\u{09c0}' | '\u{09c1}'..='\u{09c4}'
        | '\u{09cd}' | '\u{09e2}'..='\u{09e3}' | '\u{0a01}'..='\u{0a02}'
        | '\u{0a3c}' | '\u{0a41}'..='\u{0a42}' | '\u{0a47}'..='\u{0a48}'
        | '\u{0a4b}'..='\u{0a4d}' | '\u{0a51}' | '\u{0a70}'..='\u{0a71}'
        | '\u{0a75}' | '\u{0a81}'..='\u{0a82}' | '\u{0abc}'
        | '\u{0abe}'..='\u{0ac0}' | '\u{0ac1}'..='\u{0ac5}'
        | '\u{0ac7}'..='\u{0ac8}' | '\u{0acd}' | '\u{0ae2}'..='\u{0ae3}'
        | '\u{0b01}' | '\u{0b3c}' | '\u{0b3e}'..='\u{0b40}'
        | '\u{0b41}'..='\u{0b44}' | '\u{0b4d}' | '\u{0b56}'..='\u{0b57}'
        | '\u{0b62}'..='\u{0b63}' | '\u{0b82}' | '\u{0bbe}'..='\u{0bc0}'
        | '\u{0bcd}' | '\u{0c00}' | '\u{0c3e}'..='\u{0c40}'
        | '\u{0c41}'..='\u{0c44}' | '\u{0c4d}' | '\u{0c62}'..='\u{0c63}'
        | '\u{0c81}' | '\u{0cbc}' | '\u{0cbe}'..='\u{0cc0}'
        | '\u{0cc1}'..='\u{0cc4}' | '\u{0ccd}' | '\u{0ce2}'..='\u{0ce3}'
        | '\u{0d01}' | '\u{0d3e}'..='\u{0d40}' | '\u{0d41}'..='\u{0d44}'
        | '\u{0d4d}' | '\u{0d62}'..='\u{0d63}' | '\u{0dca}'
        | '\u{17c6}' | '\u{17c9}'..='\u{17d3}'
        | '\u{1d165}'..='\u{1d169}' | '\u{1d16d}'..='\u{1d172}'
        | '\u{1d17b}'..='\u{1d182}' | '\u{1d185}'..='\u{1d18b}'
        | '\u{1d1aa}'..='\u{1d1ad}' | '\u{1d242}'..='\u{1d244}'
        | '\u{0591}'..='\u{05bd}' | '\u{0610}'..='\u{061a}'
        | '\u{064b}'..='\u{065f}' | '\u{0670}' | '\u{06d6}'..='\u{06dc}'
        | '\u{0e31}' | '\u{0e34}'..='\u{0e3a}' | '\u{0e47}'..='\u{0e4e}'
        | '\u{1ab0}'..='\u{1aff}' | '\u{1dc0}'..='\u{1dff}'
        | '\u{20d0}'..='\u{20ff}' | '\u{fe00}'..='\u{fe0f}'
        | '\u{fe20}'..='\u{fe2f}' | '\u{1f3fb}'..='\u{1f3ff}'
        | '\u{e0020}'..='\u{e007f}' | '\u{e0100}'..='\u{e01ef}')
}
fn split_safe(chars: &[char], idx: usize) -> bool {
    if idx == 0 || idx >= chars.len() {
        return true;
    }
    let (prev, next) = (chars[idx - 1], chars[idx]);
    if is_extender(next) || next == '\u{200d}' || prev == '\u{200d}' {
        return false;
    }
    // Wave129: linker/virama joins the following consonant into the
    // cluster (Indic conjuncts), and Prepend characters (UAX #29
    // GB9b) join the following character; splitting after either
    // breaks the cluster even though the next char is a base.
    if matches!(prev,
        '\u{0600}'..='\u{0605}' | '\u{06dd}' | '\u{070f}' | '\u{08e2}'
        | '\u{0d4e}' | '\u{094d}' | '\u{09cd}' | '\u{0a4d}' | '\u{0acd}'
        | '\u{0b4d}' | '\u{0bcd}' | '\u{0c4d}' | '\u{0ccd}' | '\u{0d4d}'
        | '\u{0dca}' | '\u{17d1}' | '\u{17d3}' | '\u{1b45}' | '\u{a98b}'
        | '\u{a9c0}' | '\u{aaf6}' | '\u{110bd}' | '\u{110cd}'
        | '\u{111c2}'..='\u{111c5}' | '\u{111c8}'..='\u{111cb}')
    {
        return false;
    }
    if prev == '\r' && next == '\n' {
        return false;
    }
    // Regional-indicator pairs (flags) must not split.
    let is_ri = |c: char| ('\u{1f1e6}'..='\u{1f1ff}').contains(&c);
    if is_ri(prev) && is_ri(next) {
        let run = chars[..idx].iter().rev().take_while(|c| is_ri(**c)).count();
        if run % 2 == 1 {
            return false;
        }
    }
    true
}
pub fn capture(text: &str, max_chars: usize) -> Result<Value, OrganelleError> {
    if !(32..=MAX_MAX_CHARS).contains(&max_chars) {
        return Err(err("capture: max_chars 32..=1000000 (marker must fit)"));
    }
    if text.chars().count() > MAX_TEXT_CHARS {
        return Err(err("capture: text <= 1000000 chars"));
    }
    let chars: Vec<char> = text.chars().collect();
    let digest = sha(text);
    if chars.len() <= max_chars {
        return Ok(
            serde_json::json!({"captured":text,"truncated":false,"original_chars":chars.len(),
          "captured_chars":chars.len(),"omitted_chars":0,"head_chars":chars.len(),
          "tail_chars":0,"sha256":digest}),
        );
    }
    // marker length depends on omitted digits; iterate to fixed point
    let mut omitted = chars.len();
    let mut iterations = 0usize;
    let (head, tail, marker) = loop {
        iterations += 1;
        if iterations > 64 {
            return Err(err("capture: loss marker did not converge"));
        }
        let marker = if max_chars >= 128 {
            format!("\n[... {omitted} chars omitted sha256:{digest} ...]\n")
        } else {
            format!("[{omitted} omitted {}]", &digest[..8])
        };
        if marker.chars().count() >= max_chars {
            return Err(err("capture: max_chars too small for loss marker"));
        }
        let budget = max_chars - marker.chars().count();
        // Wave94: scalar splits could cut a grapheme cluster (head
        // ending on a bare base, tail starting with a combining mark
        // rendering onto the marker). Shrink head/tail to cluster
        // boundaries; the omitted count absorbs the difference.
        let mut head = budget / 2;
        while head > 0 && !split_safe(&chars, head) {
            head -= 1;
        }
        let mut tail = budget - head;
        while tail > 0 && !split_safe(&chars, chars.len() - tail) {
            tail -= 1;
        }
        let actual = chars.len() - head - tail;
        if actual == omitted {
            break (head, tail, marker);
        }
        omitted = actual;
    };
    let captured: String = chars[..head].iter().collect::<String>()
        + &marker
        + &chars[chars.len() - tail..].iter().collect::<String>();
    Ok(
        serde_json::json!({"captured":captured,"truncated":true,"original_chars":chars.len(),
      "captured_chars":captured.chars().count(),"omitted_chars":omitted,
      "head_chars":head,"tail_chars":tail,"sha256":digest}),
    )
}
/// Verify a capture against its original: digest, bound, head/tail fidelity.
pub fn verify(original: &str, captured: &str, max_chars: usize) -> Result<Value, OrganelleError> {
    if captured.chars().count() > MAX_TEXT_CHARS {
        return Err(err("verify: captured <= 1000000 chars"));
    }
    let expect = capture(original, max_chars)?;
    Ok(
        serde_json::json!({"valid":expect["captured"].as_str()==Some(captured),
      "sha256":sha(original),"within_bound":captured.chars().count()<=max_chars}),
    )
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    // Wave61: unknown op was masked by field errors (not not_found),
    // unknown/typo'd fields were silently ignored, and integral-float
    // max_chars was refused.
    let allowed: &[&str] = match op {
        "capture" => &["text", "max_chars"],
        "verify" => &["text", "max_chars", "captured"],
        _ => {
            return Err(OrganelleError::not_found(format!(
                "unknown op {}",
                echo(op)
            )))
        }
    };
    let obj = input
        .as_object()
        .ok_or_else(|| err("input: object required"))?;
    if let Some(k) = obj.keys().find(|k| !allowed.contains(&k.as_str())) {
        return Err(err(format!("unknown field {}", echo(k))));
    }
    let text_v = field(input, "text")?;
    let text = text_v
        .as_str()
        .ok_or_else(|| err(format!("text: string required, got {}", type_name(text_v))))?;
    let max_v = field(input, "max_chars")?;
    let max = max_v
        .as_u64()
        .or_else(|| {
            max_v
                .as_f64()
                .filter(|f| f.is_finite() && f.fract() == 0.0 && *f >= 0.0)
                .map(|f| f as u64)
        })
        .ok_or_else(|| {
            err(format!(
                "max_chars: integer required, got {}",
                type_name(max_v)
            ))
        })? as usize;
    match op {
        "capture" => capture(text, max),
        _ => {
            let captured_v = field(input, "captured")?;
            verify(
                text,
                captured_v.as_str().ok_or_else(|| {
                    err(format!(
                        "captured: string required, got {}",
                        type_name(captured_v)
                    ))
                })?,
                max,
            )
        }
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(), name: "bounded-capture".to_string(), codon: "bt".to_string(),
        version: "1.0.0".to_string(), description: "Bounded capture: middle truncation with explicit loss metadata + sha256 (straitjacket.bounded-stream-capture)".to_string(),
        contracts: vec![Contract { op: "capture".to_string(), description: "truncate middle to bound with loss marker".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["text","max_chars"],"properties":{"text":{"type":"string","maxLength":1000000},"max_chars":{"type":"integer","minimum":32,"maximum":1000000}}}), mutation_class: Some(MutationClass::ReadOnly), required_capability: None },
            Contract { op: "verify".to_string(), description: "verify capture fidelity against original".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["text","max_chars","captured"],"properties":{"text":{"type":"string","maxLength":1000000},"max_chars":{"type":"integer","minimum":32,"maximum":1000000},"captured":{"type":"string","maxLength":1000000}}}), mutation_class: Some(MutationClass::ReadOnly), required_capability: None }],
        authority: Authority { mutation_class: MutationClass::ReadOnly, declared_valence: Valence::Proven, required_capability: None, granted_capabilities: vec![] },
        transports: Transport::all().to_vec(),
        receipt_policy: ReceiptPolicy { content_addressed: true, algorithm: RECEIPT_ALGORITHM.into(), chain: true },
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
        _c: &CallContext,
        _h: &dyn HostRef,
        op: &str,
        input: Value,
    ) -> Result<Value, OrganelleError> {
        handle_op(op, &input)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn manifest_validates() {
        assert!(organelle_manifest::validate_manifest_json(
            &serde_json::to_value(manifest()).unwrap()
        )
        .is_ok());
    }
    #[test]
    fn fits_unchanged() {
        let o = capture("hello", 32).unwrap();
        assert_eq!(o["captured"], "hello");
        assert_eq!(o["truncated"], false);
        assert_eq!(o["omitted_chars"], 0);
    }
    #[test]
    fn bound_never_exceeded_and_loss_explicit() {
        let text = "a".repeat(500) + "MIDDLE" + &"z".repeat(500);
        for max in [32usize, 64, 100, 257] {
            let o = capture(&text, max).unwrap();
            assert!(
                o["captured_chars"].as_u64().unwrap() <= (max as u64),
                "max {max}"
            );
            assert_eq!(
                o["captured"].as_str().unwrap().chars().count() as u64,
                o["captured_chars"].as_u64().unwrap()
            );
            assert!(o["omitted_chars"].as_u64().unwrap() > 0);
            assert!(o["captured"]
                .as_str()
                .unwrap()
                .contains(&o["sha256"].as_str().unwrap()[..8]));
        }
    }
    #[test]
    fn unicode_scalar_safe() {
        let text = "\u{1f980}".repeat(200);
        let o = capture(&text, 64).unwrap();
        assert!(o["captured_chars"].as_u64().unwrap() <= 64);
    }
    #[test]
    fn verify_catches_tamper() {
        let text = "x".repeat(1000);
        let o = capture(&text, 64).unwrap();
        let cap = o["captured"].as_str().unwrap().to_string();
        assert_eq!(verify(&text, &cap, 64).unwrap()["valid"], true);
        assert_eq!(
            verify(&text, &cap.replace('x', "y"), 64).unwrap()["valid"],
            false
        );
    }
    #[test]
    fn fail_closed() {
        assert!(capture("hi", 10).is_err());
        assert!(handle_op("x", &serde_json::json!({"text":"a","max_chars":64})).is_err());
    }
}
