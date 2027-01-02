//! ref-string-sim (codon `ss`) — inventory A20 Jaro-Winkler + A21 Normalized
//! Levenshtein. Ported from pattern-analysis-10x/waves/w2/rust/src/sim.rs:9-25
//! (thin strsim wrappers, same strsim dep). ReadOnly, Proven.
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

/// Wave155: extended invisible set (variation selectors incl.
/// supplement, tag chars, Hangul fillers, grapheme joiner, braille
/// blank, ...) leaked through error echoes / identity checks;
/// truncation is marked with U+2026.
fn invisible(c: char) -> bool {
    c.is_control()
        || matches!(c,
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
        .map(|c| if invisible(c) { '?' } else { c })
        .collect();
    if s.chars().count() > 64 {
        out.push('\u{2026}');
    }
    out
}
/// Wave155: name the actual JSON shape; missing vs null vs mistyped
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
fn check_fields(input: &Value, allowed: &[&str]) -> Result<(), OrganelleError> {
    let obj = input
        .as_object()
        .ok_or_else(|| err(format!("input must be an object, got {}", shape(input))))?;
    for k in obj.keys() {
        if !allowed.contains(&k.as_str()) {
            return Err(err(format!("unknown field {}", echo(k))));
        }
    }
    Ok(())
}
pub fn jaro_winkler(a: &str, b: &str) -> f64 {
    strsim::jaro_winkler(a, b)
}
pub fn jaro(a: &str, b: &str) -> f64 {
    strsim::jaro(a, b)
}
pub fn normalized_levenshtein(a: &str, b: &str) -> f64 {
    strsim::normalized_levenshtein(a, b)
}
pub fn basename(path: &str) -> &str {
    // Wave120: Windows separators too; a trailing separator still
    // yields "" (pinned wave25). Wave155: a Windows drive-relative
    // prefix (C:foo.rs) is not part of the basename.
    let bytes = path.as_bytes();
    let path = if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        &path[2..]
    } else {
        path
    };
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "similarity" => {
            check_fields(input, &["a", "b"])?;
            let a_v = field(input, "a")?;
            let a = a_v
                .as_str()
                .ok_or_else(|| err(format!("a must be a string, got {}", shape(a_v))))?;
            let b_v = field(input, "b")?;
            let b = b_v
                .as_str()
                .ok_or_else(|| err(format!("b must be a string, got {}", shape(b_v))))?;
            // Levenshtein/Jaro are quadratic; cap length (chars) against hang class.
            for (key, v) in [("a", a), ("b", b)] {
                if v.chars().count() > 4096 {
                    return Err(err(format!("{key} out of range: max 4096 chars")));
                }
            }
            Ok(
                serde_json::json!({"jaro_winkler": jaro_winkler(a, b), "jaro": jaro(a, b),
                "normalized_levenshtein": normalized_levenshtein(a, b)}),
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
        name: "string-sim".to_string(), codon: "ss".to_string(),
        version: "1.0.0".to_string(), description: "Reference string similarity organelle: Jaro-Winkler + normalized Levenshtein (inventory A20/A21); basename drive-relative aware; error echoes no invisible/control; missing/null/mistyped fields distinct".to_string(),
        contracts: vec![
            Contract { op: "similarity".to_string(), description: "jaro_winkler, jaro, normalized_levenshtein in [0,1]".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["a","b"],"properties":{"a":{"type":"string","maxLength":4096},"b":{"type":"string","maxLength":4096}}}),
                mutation_class: Some(MutationClass::ReadOnly), required_capability: None }
        ],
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
    use super::*;
    #[test]
    fn known_values() {
        assert_eq!(jaro_winkler("abc", "abc"), 1.0);
        assert!((jaro_winkler("MARTHA", "MARHTA") - 0.961).abs() < 0.001);
        assert!((jaro_winkler("DWAYNE", "DUANE") - 0.84).abs() < 0.01);
        assert_eq!(basename("a/b/c.rs"), "c.rs");
    }

    #[test]
    fn manifest_validates() {
        let m = serde_json::to_value(manifest()).unwrap();
        assert!(organelle_manifest::validate_manifest_json(&m).is_ok());
    }
}
