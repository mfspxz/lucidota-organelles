//! ref-rsa (codon `rs`) — exact port of
//! remote-migrations/diogenes/ALGOS/rsa_cipher.py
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

/// Wave132: extended invisible set (variation selectors incl.
/// supplement, tag chars, Hangul fillers, grapheme joiner, braille
/// blank, ...) — the wave97 set leaked these through error echoes;
/// truncation is now marked with U+2026.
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
/// Wave132: name the actual JSON shape; non-object inputs and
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
    input[key]
        .as_f64()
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

fn powmod(base: u64, exp: u64, n: u64) -> u64 {
    let (mut b, mut e, mut r) = (base as u128 % n as u128, exp, 1u128);
    while e > 0 {
        if e & 1 == 1 {
            r = r * b % n as u128;
        }
        b = b * b % n as u128;
        e >>= 1;
    }
    r as u64
}
fn u64_field(input: &Value, key: &str) -> Result<u64, OrganelleError> {
    // Wave132: missing vs null vs mistyped are distinct.
    match input.get(key) {
        None => Err(err(format!("missing field {key}"))),
        Some(v) => v
            .as_u64()
            .ok_or_else(|| err(format!("{key}: expected u64 integer, got {}", shape(v)))),
    }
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
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "encrypt" => {
            check_keys(input, &["message", "e", "n"])?;
            let (m, e, n) = (
                u64_field(input, "message")?,
                u64_field(input, "e")?,
                u64_field(input, "n")?,
            );
            // n <= 3: every residue is a fixed point; e == 1 is identity.
            if n < 4 || e < 2 || m >= n {
                return Err(err("n >= 4, e >= 2 and message in [0, n) required"));
            }
            Ok(serde_json::json!({"ciphertext": powmod(m, e, n)}))
        }
        "decrypt" => {
            check_keys(input, &["ciphertext", "d", "n"])?;
            let (c, d, n) = (
                u64_field(input, "ciphertext")?,
                u64_field(input, "d")?,
                u64_field(input, "n")?,
            );
            if n < 4 || d < 2 || c >= n {
                return Err(err("n >= 4, d >= 2 and ciphertext in [0, n) required"));
            }
            Ok(serde_json::json!({"message": powmod(c, d, n)}))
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
        name: "rsa".to_string(),
        codon: "rs".to_string(),
        version: "1.0.0".to_string(),
        description:
            "Reference textbook RSA organelle (ALGOS rsa_cipher.py port, demos/tests only)"
                .to_string(),
        contracts: vec![
            Contract {
                op: "encrypt".to_string(),
                description: "pow(message, e, n)".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["message","e","n"],"properties":{"message":{"type":"integer","minimum":0,"maximum":18446744073709551615u64,"description":"message < n (handler-enforced)"},"e":{"type":"integer","minimum":2,"maximum":18446744073709551615u64},"n":{"type":"integer","minimum":4,"maximum":18446744073709551615u64}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "decrypt".to_string(),
                description: "pow(ciphertext, d, n)".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["ciphertext","d","n"],"properties":{"ciphertext":{"type":"integer","minimum":0,"maximum":18446744073709551615u64,"description":"ciphertext < n (handler-enforced)"},"d":{"type":"integer","minimum":2,"maximum":18446744073709551615u64},"n":{"type":"integer","minimum":4,"maximum":18446744073709551615u64}}}),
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
