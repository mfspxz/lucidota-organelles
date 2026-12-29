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
        match cur {
            Value::String(s) => bytes += s.len() + 2,
            Value::Array(a) => stack.extend(a.iter().map(|x| (x, depth + 1))),
            Value::Object(o) => {
                for (k, x) in o {
                    bytes += k.len() + 3;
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

pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "validate" => {
            let ds = input
                .get("dataset")
                .ok_or_else(|| err("dataset required"))?;
            check_input_bounds(ds)?;
            let errors = crate::validate(ds);
            Ok(
                serde_json::json!({"valid": errors.is_empty(), "error_count": errors.len(), "errors": errors}),
            )
        }
        "canonical_json" => {
            let v = input.get("value").ok_or_else(|| err("value required"))?;
            check_input_bounds(v)?;
            Ok(serde_json::json!({"canonical": crate::canonical_json(v)}))
        }
        "receipt_digest" => {
            let r = input
                .get("receipt")
                .ok_or_else(|| err("receipt required"))?;
            if !r.is_object() {
                return Err(err("receipt must be object"));
            }
            check_input_bounds(r)?;
            Ok(serde_json::json!({"digest": crate::receipt_digest(r)}))
        }
        _ => Err(OrganelleError::not_found(format!("unknown op {op}"))),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "cute-city-validator".to_string(), codon: "uv".to_string(),
        version: "0.1.0".to_string(),
        description: "Canonical primitives validator: 10 executable-contract invariants over a dataset value (registry row 205)".to_string(),
        contracts: vec![
            Contract { op: "validate".to_string(), description: "run all invariant checks over dataset, return errors".to_string(), input_schema: serde_json::json!({"type":"object","required":["dataset"]}), mutation_class: None, required_capability: None },
            Contract { op: "canonical_json".to_string(), description: "canonical JSON encoding of value".to_string(), input_schema: serde_json::json!({"type":"object","required":["value"]}), mutation_class: None, required_capability: None },
            Contract { op: "receipt_digest".to_string(), description: "sha256 digest of receipt signing input".to_string(), input_schema: serde_json::json!({"type":"object","required":["receipt"]}), mutation_class: None, required_capability: None },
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
