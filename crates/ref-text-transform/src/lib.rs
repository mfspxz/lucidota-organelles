//! org-015 — Reference organelle: text-transform (codon `tt`).
//!
//! Pure, deterministic string transforms. Declared valence: Proven — every
//! output is exactly recomputable from the input.

use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
use organelle_manifest::{
    Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
    MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
};
use serde_json::Value;
use std::sync::Arc;

fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "text-transform".to_string(),
        codon: "tt".to_string(),
        version: "1.0.0".to_string(),
        description: "reference pure text-transform organelle".to_string(),
        contracts: vec![Contract {
            op: "transform".to_string(),
            description: "apply a named transform to text".to_string(),
            input_schema: serde_json::json!({
                "type": "object", "required": ["text", "mode"],
                "additionalProperties": false,
                "properties": {
                    "text": {"type": "string", "maxLength": 1000000},
                    "mode": {"type": "string", "maxLength": 16, "enum": ["upper","lower","reverse","slug","words","lines","trim"]}
                }
            }),
            mutation_class: None,
            required_capability: None,
        }],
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

pub struct TextTransform {
    manifest: OrganelleManifest,
}

pub fn organelle() -> Arc<dyn Organelle> {
    Arc::new(TextTransform {
        manifest: manifest(),
    })
}

fn count_lines(s: &str) -> usize {
    if s.is_empty() {
        return 0;
    }
    let mut n = 0usize;
    let mut chars = s.chars().peekable();
    let mut last_was_terminator = false;
    while let Some(c) = chars.next() {
        match c {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                n += 1;
                last_was_terminator = true;
            }
            // Wave89: Unicode line/paragraph separators and NEL are
            // line terminators too, not ordinary characters.
            // Wave122: VT/FF are line terminators too (splitlines class).
            '\n' | '\u{b}' | '\u{c}' | '\u{2028}' | '\u{2029}' | '\u{85}' => {
                n += 1;
                last_was_terminator = true;
            }
            _ => last_was_terminator = false,
        }
    }
    if last_was_terminator {
        n
    } else {
        n + 1
    }
}

fn slug(s: &str) -> String {
    s.to_lowercase()
        .chars()
        // Wave122: combining marks and word joiners are dropped,
        // not separators — decomposed "résumé" must slug by its
        // letters, and a joiner's purpose is joining.
        .filter(|c| !is_combining_mark(*c) && *c != '\u{2060}')
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect::<String>()
        .split('-')
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join("-")
}

/// Combining diacritical marks (the common blocks; full Unicode
/// general-category data is not in std, so this is a bounded
/// subset, stated plainly).
fn is_combining_mark(c: char) -> bool {
    matches!(c,
        '\u{0300}'..='\u{036f}'
        | '\u{1ab0}'..='\u{1aff}'
        | '\u{1dc0}'..='\u{1dff}'
        | '\u{20d0}'..='\u{20ff}'
        | '\u{fe20}'..='\u{fe2f}')
}

fn invisible(c: char) -> bool {
    // Wave122: canonical invisible/bidi lookalike set (wave121 set
    // plus bidi isolates U+2066..=U+2069).
    c.is_control()
        || matches!(
            c,
            '\u{00ad}' | '\u{061c}' | '\u{180e}' | '\u{200b}' | '\u{200e}' | '\u{200f}'
                | '\u{202a}'..='\u{202e}' | '\u{2060}' | '\u{2066}'..='\u{2069}' | '\u{feff}'
        )
}

/// Wave89: error echoes are bounded/masked — an unknown op/field/mode
/// must not reflect megabytes or terminal controls into logs/receipts.
/// Wave122: the mask covers the invisible/bidi set and truncation
/// is marked.
fn bounded(s: &str) -> String {
    let mut out: String = s
        .chars()
        .take(64)
        .map(|c| if invisible(c) { '?' } else { c })
        .collect();
    if s.chars().nth(64).is_some() {
        out.push_str("...");
    }
    out
}

impl Organelle for TextTransform {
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
        if op != "transform" {
            return Err(OrganelleError::not_found(format!(
                "unknown op {}",
                bounded(op)
            )));
        }
        // Wave56: unknown/typo'd fields (locale, grapheme, separator...)
        // were silently ignored; the caller believed they applied.
        if let Some(obj) = input.as_object() {
            for k in obj.keys() {
                if k != "text" && k != "mode" {
                    return Err(OrganelleError::new(
                        "rejected",
                        format!("unknown field \"{}\" for op transform", bounded(k)),
                    ));
                }
            }
        }
        // Wave27: direct handle must not silently default missing/mistyped
        // required fields to "" (host schema gate is bypassable direct).
        // Wave89: mode (scalar) is validated before the text size cap,
        // so a mistyped/unknown mode is not masked by oversized text.
        let mode = input
            .get("mode")
            .and_then(|v| v.as_str())
            .ok_or_else(|| OrganelleError::new("rejected", "missing string field \"mode\""))?;
        if !matches!(
            mode,
            "upper" | "lower" | "reverse" | "slug" | "words" | "lines" | "trim"
        ) {
            return Err(OrganelleError::new(
                "rejected",
                format!("unknown mode {}", bounded(mode)),
            ));
        }
        let text = input
            .get("text")
            .and_then(|v| v.as_str())
            .ok_or_else(|| OrganelleError::new("rejected", "missing string field \"text\""))?;
        if text.len() > 1_000_000 {
            return Err(OrganelleError::new(
                "rejected",
                "text exceeds 1000000 bytes",
            ));
        }
        let result = match mode {
            "upper" => Value::String(text.to_uppercase()),
            "lower" => Value::String(text.to_lowercase()),
            "reverse" => Value::String(text.chars().rev().collect()),
            "slug" => Value::String(slug(text)),
            // Wave56: BOM / zero-width space are invisible padding;
            // char::is_whitespace does not cover them.
            // Wave122: trim strips the whole canonical invisible
            // set at the edges, not only BOM/ZWSP (wave56).
            "trim" => Value::String(
                text.trim_matches(|c: char| c.is_whitespace() || invisible(c))
                    .to_string(),
            ),
            // Wave89: BOM/ZWSP separate words, agreeing with trim.
            "words" => Value::from(
                text.split(|c: char| c.is_whitespace() || c == '\u{feff}' || c == '\u{200b}')
                    .filter(|w| !w.is_empty())
                    .count() as u64,
            ),
            // Wave56: CR and CRLF are line terminators too
            // (str::lines splits on LF / CRLF only).
            "lines" => Value::from(count_lines(text) as u64),
            _ => unreachable!("mode validated above"),
        };
        Ok(serde_json::json!({"mode": mode, "result": result}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use organelle_host::Host;

    fn call(mode: &str, text: &str) -> Value {
        let h = Host::new();
        h.register(organelle()).unwrap();
        let ctx = CallContext::new("test", vec![]);
        h.call(
            &ctx,
            "tt",
            "transform",
            serde_json::json!({"text": text, "mode": mode}),
        )
        .unwrap()
        .output
    }

    #[test]
    fn modes() {
        assert_eq!(call("upper", "hi")["result"], serde_json::json!("HI"));
        assert_eq!(call("lower", "HI")["result"], serde_json::json!("hi"));
        assert_eq!(call("reverse", "abc")["result"], serde_json::json!("cba"));
        assert_eq!(
            call("slug", "Hello,  World!")["result"],
            serde_json::json!("hello-world")
        );
        assert_eq!(call("trim", "  x  ")["result"], serde_json::json!("x"));
        assert_eq!(call("words", "a b  c")["result"], serde_json::json!(3));
        assert_eq!(call("lines", "a\nb\nc")["result"], serde_json::json!(3));
    }

    #[test]
    fn bad_mode_rejected_by_schema() {
        let h = Host::new();
        h.register(organelle()).unwrap();
        let ctx = CallContext::new("test", vec![]);
        let e = h
            .call(
                &ctx,
                "tt",
                "transform",
                serde_json::json!({"text": "x", "mode": "nope"}),
            )
            .unwrap_err();
        assert_eq!(e.verdict, organelle_host::CallVerdict::Rejected);
    }

    #[test]
    fn manifest_validates() {
        let m = serde_json::to_value(manifest()).unwrap();
        assert!(organelle_manifest::validate_manifest_json(&m).is_ok());
    }
}
