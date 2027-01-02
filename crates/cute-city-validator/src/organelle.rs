//! Membrane adapter (codon `uv`) over the real validator library in
//! this crate: ops call `validate` / `canonical_json` / `receipt_digest`
//! directly. No reimplementation. Registry row 205.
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

/// Wave29: bound organelle inputs (iterative; canonical_json/validate
/// recurse and clone per record).
fn check_input_bounds(v: &Value) -> Result<(), OrganelleError> {
    let mut stack: Vec<(&Value, usize)> = vec![(v, 0)];
    let (mut nodes, mut bytes) = (0usize, 0usize);
    while let Some((cur, depth)) = stack.pop() {
        nodes += 1;
        if depth > 64 || nodes > 100_000 || bytes > 1_000_000 {
            return Err(err("input exceeds depth/node/byte bounds"));
        }
        // Wave59: count canonical escaped bytes, not raw length:
        // quotes/backslashes/short escapes serialize to 2 bytes and
        // other control chars to 6, which bypassed the byte bound.
        fn escaped_len(s: &str) -> usize {
            s.chars()
                .map(|c| match c {
                    '"' | '\\' | '\n' | '\r' | '\t' => 2,
                    c if (c as u32) < 0x20 => 6,
                    c => c.len_utf8(),
                })
                .sum::<usize>()
                + 2
        }
        match cur {
            Value::String(s) => bytes += escaped_len(s),
            Value::Array(a) => stack.extend(a.iter().map(|x| (x, depth + 1))),
            Value::Object(o) => {
                for (k, x) in o {
                    bytes += escaped_len(k) + 1;
                    stack.push((x, depth + 1));
                }
            }
            _ => bytes += 8,
        }
    }
    if bytes > 1_000_000 {
        return Err(err("input exceeds depth/node/byte bounds"));
    }
    Ok(())
}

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

fn check_fields(input: &Value, allowed: &[&str]) -> Result<(), OrganelleError> {
    // Wave59: unknown/typo'd fields were silently ignored.
    // Wave163: missing/null/mistyped distinct, naming actual shape.
    let obj = input
        .as_object()
        .ok_or_else(|| err(format!("input must be object, got {}", shape(input))))?;
    for (k, v) in obj {
        if !allowed.contains(&k.as_str()) {
            return Err(err(format!(
                "unknown field {:?} ({})",
                crate::bounded(k),
                shape(v)
            )));
        }
    }
    Ok(())
}

/// Required field with distinct missing/null/mistyped errors.
/// `want` is a shape name, or "any" (null still distinct unless
/// `allow_null`).
fn req<'a>(
    input: &'a Value,
    field: &str,
    want: &str,
    allow_null: bool,
) -> Result<&'a Value, OrganelleError> {
    match input.get(field) {
        None => Err(err(format!("missing field {field:?}"))),
        Some(v) if v.is_null() && !allow_null => Err(err(format!("null field {field:?}"))),
        Some(v) if want != "any" && shape(v) != want => Err(err(format!(
            "mistyped field {field:?}: must be {} {want}, got {}",
            if want == "object" || want == "array" {
                "an"
            } else {
                "a"
            },
            shape(v)
        ))),
        Some(v) => Ok(v),
    }
}

pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "validate" => {
            check_fields(input, &["dataset"])?;
            // Pinned (wave29): a present non-object dataset is a
            // validation verdict (valid:false), not an organelle
            // error; only missing is distinct here.
            let ds = req(input, "dataset", "any", true)?;
            check_input_bounds(ds)?;
            let errors = crate::validate(ds);
            Ok(
                serde_json::json!({"valid": errors.is_empty(), "error_count": errors.len(), "errors": errors}),
            )
        }
        "canonical_json" => {
            check_fields(input, &["value"])?;
            let v = req(input, "value", "any", true)?;
            check_input_bounds(v)?;
            Ok(serde_json::json!({"canonical": crate::canonical_json(v)}))
        }
        "receipt_digest" => {
            check_fields(input, &["receipt"])?;
            let r = req(input, "receipt", "object", false)?;
            // Wave59: typo'd receipt fields silently digested as null.
            // Signing fields plus signature are the receipt shape.
            let mut allowed: Vec<&str> = crate::RECEIPT_SIGNING_FIELDS.to_vec();
            allowed.push("signature");
            check_fields(r, &allowed)?;
            check_input_bounds(r)?;
            Ok(serde_json::json!({"digest": crate::receipt_digest(r)}))
        }
        _ => Err(OrganelleError::not_found(format!(
            "unknown op {}",
            crate::bounded(op)
        ))),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "cute-city-validator".to_string(), codon: "uv".to_string(),
        version: "0.1.0".to_string(),
        description: "Canonical primitives validator: 10 executable-contract invariants over a dataset value (registry row 205); strict invisible/missing-null-mistyped handling".to_string(),
        contracts: vec![
            Contract { op: "validate".to_string(), description: "run all invariant checks over dataset, return errors".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["dataset"],"properties":{"dataset":{"type":"object"}}}), mutation_class: Some(MutationClass::ReadOnly), required_capability: None },
            Contract { op: "canonical_json".to_string(), description: "canonical JSON encoding of value".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["value"],"properties":{"value":{}}}), mutation_class: Some(MutationClass::ReadOnly), required_capability: None },
            Contract { op: "receipt_digest".to_string(), description: "sha256 digest of receipt signing input".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["receipt"],"properties":{"receipt":{"type":"object","additionalProperties":false,"properties":{"id":{},"kind":{},"subject_work_order":{},"subject_project":{},"subject_artifact":{},"issued_by":{},"issued_at":{},"detail":{},"prev_receipt":{},"signature":{"type":"string","pattern":"^[0-9a-f]{128}$"}}}}}), mutation_class: Some(MutationClass::ReadOnly), required_capability: None },
        ],
        authority: Authority { mutation_class: MutationClass::ReadOnly, declared_valence: Valence::Proven, required_capability: None, granted_capabilities: vec![] },
        transports: Transport::all().to_vec(),
        receipt_policy: ReceiptPolicy { content_addressed: true, algorithm: RECEIPT_ALGORITHM.to_string(), chain: true },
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
    fn validate_empty_dataset_reports() {
        let o = handle_op("validate", &serde_json::json!({"dataset": {}})).unwrap();
        assert!(o["error_count"].is_number());
    }
    #[test]
    fn canonical_and_digest_deterministic() {
        let a = handle_op(
            "canonical_json",
            &serde_json::json!({"value": {"b": 1, "a": 2}}),
        )
        .unwrap();
        let b = handle_op(
            "canonical_json",
            &serde_json::json!({"value": {"a": 2, "b": 1}}),
        )
        .unwrap();
        assert_eq!(a, b);
        let d = handle_op(
            "receipt_digest",
            &serde_json::json!({"receipt": {"id": "r1"}}),
        )
        .unwrap();
        assert_eq!(d["digest"].as_str().unwrap().len(), 64);
    }
    #[test]
    fn fail_closed() {
        assert!(handle_op("validate", &serde_json::json!({})).is_err());
        assert!(handle_op("nope", &serde_json::json!({})).is_err());
    }
}
