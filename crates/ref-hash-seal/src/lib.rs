//! org-017 — Reference organelle: hash-seal (codon `hs`).
//!
//! Seals any JSON value with its SHA-256 over canonical JSON, and verifies
//! seals. ReadOnly, Proven — verification is recomputation.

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
        name: "hash-seal".to_string(),
        codon: "hs".to_string(),
        version: "1.0.0".to_string(),
        description: "reference content-sealing organelle (sha256); strict invisible/missing-null-mistyped handling".to_string(),
        contracts: vec![
            Contract {
                op: "seal".to_string(),
                description: "seal a value with its sha256; strict invisible/missing-null-mistyped handling".to_string(),
                input_schema: serde_json::json!({
                    "type": "object", "required": ["data"],
                    "additionalProperties": false,
                    "properties": {"data": {"description": "any JSON value; canonical form capped at 1000000 bytes, 100000 nodes, depth 128; floats refused"}}
                }),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "verify".to_string(),
                description: "verify a seal against data; strict invisible/missing-null-mistyped handling".to_string(),
                input_schema: serde_json::json!({
                    "type": "object", "required": ["data", "sha256"],
                    "additionalProperties": false,
                    "properties": {"data": {}, "sha256": {"type": "string", "minLength": 64, "maxLength": 64, "pattern": "^[0-9a-f]{64}$"}}
                }),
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

/// Wave161: full extended invisible set (U+17B4/B5, U+2028/2029,
/// U+2060-206F, U+2800, U+E0100-E01EF completed).
fn is_invisible(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{ad}' | '\u{034f}' | '\u{061c}' | '\u{115f}' | '\u{1160}'
            | '\u{17b4}' | '\u{17b5}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
            | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{2800}'
            | '\u{3164}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}'
            | '\u{e0001}' | '\u{e0020}'..='\u{e007f}' | '\u{e0100}'..='\u{e01ef}')
}
fn bounded(s: &str) -> String {
    let mut out: String = s
        .chars()
        .take(64)
        .map(|c| if is_invisible(c) { '?' } else { c })
        .collect();
    if s.chars().nth(64).is_some() {
        out.push('\u{2026}');
    }
    out
}

/// Wave161: JSON shape name for missing/null/mistyped distinction.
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

pub struct HashSeal {
    manifest: OrganelleManifest,
}

/// Wave27: bound data before recursive canonical hashing (depth/node
/// caps, iterative walk). Explicit null remains valid data.
const MAX_DATA_BYTES: usize = 1_000_000;

/// Serialized content length of a JSON string (escapes counted,
/// surrounding quotes excluded so the pinned wave58 boundary — a
/// string of exactly MAX_DATA_BYTES chars seals — is preserved).
fn escaped_len(s: &str) -> usize {
    let mut n = 0usize;
    for c in s.chars() {
        n = n.saturating_add(match c {
            '"' | '\\' | '\n' | '\r' | '\t' | '\u{8}' | '\u{c}' => 2,
            c if (c as u32) < 0x20 => 6,
            c => c.len_utf8(),
        });
    }
    n
}

fn check_data(v: &Value) -> Result<(), OrganelleError> {
    let mut stack: Vec<(&Value, usize)> = vec![(v, 0)];
    let mut nodes = 0usize;
    // Wave58: node/depth caps alone let one unbounded string through.
    // Wave91: accounting is exact canonical bytes — escape expansion,
    // wide numbers and structural punctuation previously bypassed
    // MAX_DATA_BYTES (200k control chars sealed as 1.2M canonical).
    let mut bytes = 0usize;
    while let Some((cur, depth)) = stack.pop() {
        nodes += 1;
        if nodes > 100_000 {
            return Err(OrganelleError::new("rejected", "data exceeds 100000 nodes"));
        }
        if depth > 128 {
            return Err(OrganelleError::new("rejected", "data exceeds depth 128"));
        }
        match cur {
            Value::Array(a) => {
                bytes = bytes.saturating_add(2 + a.len().saturating_sub(1));
                // Cap before extending: a flat mega-array must not
                // allocate a stack proportional to its length first.
                if nodes + stack.len() + a.len() > 100_000 {
                    return Err(OrganelleError::new("rejected", "data exceeds 100000 nodes"));
                }
                stack.extend(a.iter().map(|e| (e, depth + 1)));
            }
            Value::Object(o) => {
                bytes = bytes.saturating_add(2 + o.len().saturating_sub(1));
                if nodes + stack.len() + o.len() > 100_000 {
                    return Err(OrganelleError::new("rejected", "data exceeds 100000 nodes"));
                }
                for (k, val) in o {
                    bytes = bytes.saturating_add(escaped_len(k) + 3); // quotes + colon (wave125)
                    stack.push((val, depth + 1));
                }
            }
            Value::String(s) => bytes = bytes.saturating_add(escaped_len(s) + 2), // quotes
            Value::Number(n) => bytes = bytes.saturating_add(n.to_string().len()),
            Value::Bool(b) => bytes = bytes.saturating_add(if *b { 4 } else { 5 }),
            Value::Null => bytes = bytes.saturating_add(4),
        }
        // +2 allowance preserves the pinned boundary (a root string of
        // exactly MAX_DATA_BYTES chars seals; its quotes are the allowance).
        if bytes > MAX_DATA_BYTES + 2 {
            return Err(OrganelleError::new(
                "rejected",
                format!("data exceeds {MAX_DATA_BYTES} canonical bytes"),
            ));
        }
    }
    Ok(())
}

/// Wave58: unknown/typo'd fields (e.g. algorithm:"md5") were silently
/// ignored on direct handle; per-op allowlists now reject them.
fn check_fields(input: &Value, allowed: &[&str]) -> Result<(), OrganelleError> {
    let obj = input.as_object().ok_or_else(|| {
        OrganelleError::new(
            "rejected",
            format!("input must be an object, got {}", shape(input)),
        )
    })?;
    for (k, v) in obj {
        if !allowed.contains(&k.as_str()) {
            return Err(OrganelleError::new(
                "rejected",
                format!("unknown field \"{}\" (value: {})", bounded(k), shape(v)),
            ));
        }
    }
    Ok(())
}

fn data_in(input: &Value) -> Result<&Value, OrganelleError> {
    let d = input
        .get("data")
        .ok_or_else(|| OrganelleError::new("rejected", "missing field \"data\""))?;
    check_data(d)?;
    Ok(d)
}

pub fn organelle() -> Arc<dyn Organelle> {
    Arc::new(HashSeal {
        manifest: manifest(),
    })
}

impl Organelle for HashSeal {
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
        match op {
            "seal" => {
                check_fields(&input, &["data"])?;
                let digest = organelle_manifest::hash_value_checked(data_in(&input)?)
                    .map_err(|e| OrganelleError::new("rejected", format!("seal refused: {e}")))?;
                Ok(serde_json::json!({
                    "sha256": digest,
                    "sealed_at": organelle_manifest::utc_now_iso(),
                }))
            }
            "verify" => {
                check_fields(&input, &["data", "sha256"])?;
                // Wave91: validate the claimed digest before hashing
                // data — a mistyped digest was masked by data errors.
                let claimed = match input.get("sha256") {
                    None => {
                        return Err(OrganelleError::new("rejected", "missing field \"sha256\""))
                    }
                    // Wave161: null/mistyped digest names its JSON shape;
                    // a malformed string is its own class.
                    Some(v) => match v.as_str() {
                        None => {
                            return Err(OrganelleError::new(
                                "rejected",
                                format!("sha256 must be a string, got {}", shape(v)),
                            ))
                        }
                        Some(s)
                            if s.len() == 64
                                && s.bytes()
                                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) =>
                        {
                            s
                        }
                        Some(_) => {
                            return Err(OrganelleError::new(
                                "rejected",
                                "sha256 must be 64 lowercase hex chars",
                            ))
                        }
                    },
                };
                let digest = organelle_manifest::hash_value_checked(data_in(&input)?)
                    .map_err(|e| OrganelleError::new("rejected", format!("verify refused: {e}")))?;
                Ok(serde_json::json!({
                    "match": digest == claimed,
                    "computed": digest,
                }))
            }
            _ => Err(OrganelleError::not_found(format!(
                "unknown op {}",
                bounded(op)
            ))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use organelle_host::Host;

    fn h() -> (Arc<Host>, CallContext) {
        let h = Host::new();
        h.register(organelle()).unwrap();
        (h, CallContext::new("test", vec![]))
    }

    #[test]
    fn seal_then_verify() {
        let (h, ctx) = h();
        let data = serde_json::json!({"b": 2, "a": 1});
        let sealed = h
            .call(&ctx, "hs", "seal", serde_json::json!({"data": data}))
            .unwrap()
            .output;
        let digest = sealed["sha256"].as_str().unwrap().to_string();
        assert_eq!(digest.len(), 64);
        // Canonical: key order must not matter.
        let reordered = serde_json::json!({"a": 1, "b": 2});
        let v = h
            .call(
                &ctx,
                "hs",
                "verify",
                serde_json::json!({"data": reordered, "sha256": digest}),
            )
            .unwrap()
            .output;
        assert_eq!(v["match"], serde_json::json!(true));
        let tampered = h
            .call(
                &ctx,
                "hs",
                "verify",
                serde_json::json!({"data": {"a": 1, "b": 3}, "sha256": digest}),
            )
            .unwrap()
            .output;
        assert_eq!(tampered["match"], serde_json::json!(false));
    }

    #[test]
    fn known_digest() {
        let (h, ctx) = h();
        let sealed = h
            .call(&ctx, "hs", "seal", serde_json::json!({"data": "abc"}))
            .unwrap()
            .output;
        // sha256 of canonical JSON `"abc"` (with quotes).
        assert_eq!(
            sealed["sha256"],
            serde_json::json!(organelle_manifest::sha256_hex(b"\"abc\""))
        );
    }

    #[test]
    fn float_data_refused_not_hashed() {
        // Wave6 negative control: legacy path hashed floats.
        let (h, ctx) = h();
        let e = h
            .call(&ctx, "hs", "seal", serde_json::json!({"data": {"x": 1.5}}))
            .unwrap_err();
        assert!(e.reason.contains("floats"), "{}", e.reason);
        assert!(!e.receipt_id.is_empty());
    }

    #[test]
    fn manifest_validates() {
        let m = serde_json::to_value(manifest()).unwrap();
        assert!(organelle_manifest::validate_manifest_json(&m).is_ok());
    }
}
