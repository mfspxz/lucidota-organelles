//! org-016 — Reference organelle: json-validate (codon `jv`).
//!
//! Validates an arbitrary JSON value against a caller-supplied schema using
//! the manifest crate's subset validator. ReadOnly, Proven (deterministic).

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
        name: "json-validate".to_string(),
        codon: "jv".to_string(),
        version: "1.0.0".to_string(),
        description: "reference JSON-schema validation organelle".to_string(),
        contracts: vec![Contract {
            op: "validate".to_string(),
            description: "validate value against schema".to_string(),
            input_schema: serde_json::json!({
                "type": "object", "required": ["value", "schema"],
                "properties": {"schema": {"type": "object"}}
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

pub struct JsonValidate {
    manifest: OrganelleManifest,
}

pub fn organelle() -> Arc<dyn Organelle> {
    Arc::new(JsonValidate {
        manifest: manifest(),
    })
}

impl Organelle for JsonValidate {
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
        if op != "validate" {
            return Err(OrganelleError::not_found(format!("unknown op {op}")));
        }
        // required fields must be present (explicit null value is present);
        // the host gate enforces this too, but direct handle must not
        // report valid:true for a missing value/schema
        let Some(obj) = input.as_object() else {
            return Ok(
                serde_json::json!({"valid": false, "errors": ["input must be an object with value and schema"]}),
            );
        };
        // Wave56: unknown top-level fields were silently ignored.
        if let Some(k) = obj.keys().find(|k| *k != "value" && *k != "schema") {
            return Ok(
                serde_json::json!({"valid": false, "errors": [format!("unknown field \"{k}\"")]}),
            );
        }
        if !obj.contains_key("value") || !obj.contains_key("schema") {
            return Ok(
                serde_json::json!({"valid": false, "errors": ["value and schema are required"]}),
            );
        }
        let schema = &input["schema"];
        if !schema.is_object() {
            return Ok(serde_json::json!({"valid": false, "errors": ["schema must be an object"]}));
        }
        // bound recursion/work: depth and node caps on value+schema,
        // counted iteratively so the check itself cannot stack-overflow
        fn within_caps(v: &Value) -> bool {
            let mut nodes = 0usize;
            // Wave56: node caps counted nodes, not bytes — a multi-MB
            // string (or key) sailed through. Budget string bytes too.
            let mut string_bytes = 0usize;
            let mut stack: Vec<(&Value, usize)> = vec![(v, 0)];
            while let Some((cur, depth)) = stack.pop() {
                nodes += 1;
                if nodes > 100_000 || depth > 128 {
                    return false;
                }
                match cur {
                    Value::Array(a) => stack.extend(a.iter().map(|x| (x, depth + 1))),
                    Value::Object(m) => {
                        for (k, x) in m {
                            string_bytes += k.len();
                            stack.push((x, depth + 1));
                        }
                    }
                    Value::String(t) => string_bytes += t.len(),
                    _ => {}
                }
                if string_bytes > 1_000_000 {
                    return false;
                }
            }
            true
        }
        if !within_caps(&input["value"]) || !within_caps(schema) {
            return Ok(
                serde_json::json!({"valid": false, "errors": ["value/schema exceeds depth 128 or 100000 nodes"]}),
            );
        }
        // The caller-supplied schema must itself be structurally sound.
        let mut schema_errs = Vec::new();
        let schema_probe = organelle_manifest::validate_manifest_json(&serde_json::json!({
            "schema_version": "1", "name": "probe", "codon": "pb", "version": "1.0.0",
            "description": "probe",
            "contracts": [{"op": "x", "description": "x", "input_schema": schema}],
            "authority": {"mutation_class": "read_only", "declared_valence": "candidate"},
            "transports": ["native"],
            "receipt_policy": {"content_addressed": true, "algorithm": "sha256", "chain": true}
        }))
        .err();
        if let Some(errs) = schema_probe {
            schema_errs = errs
                .into_iter()
                .filter(|e| e.field.contains("input_schema"))
                .map(|e| e.to_string())
                .collect::<Vec<_>>();
        }
        // Wave56: schema sanity the manifest probe does not cover —
        // mistyped length/item keywords were silently unenforced,
        // duplicate required/enum entries and contradictory item
        // bounds passed, and an unbounded pattern is recompiled per
        // checked string.
        fn schema_sanity(schema: &Value, errs: &mut Vec<String>) {
            let Some(obj) = schema.as_object() else {
                return;
            };
            for key in ["minLength", "maxLength", "minItems", "maxItems"] {
                if let Some(v) = obj.get(key) {
                    if v.as_u64().is_none() {
                        errs.push(format!("{key} must be a non-negative integer"));
                    }
                }
            }
            if let (Some(lo), Some(hi)) = (
                obj.get("minItems").and_then(|v| v.as_u64()),
                obj.get("maxItems").and_then(|v| v.as_u64()),
            ) {
                if lo > hi {
                    errs.push(format!("minItems {lo} exceeds maxItems {hi}"));
                }
            }
            if let Some(req) = obj.get("required").and_then(|v| v.as_array()) {
                let mut seen = std::collections::HashSet::new();
                for r in req {
                    if !seen.insert(r.to_string()) {
                        errs.push(format!("duplicate required entry {r}"));
                    }
                }
            }
            if let Some(enm) = obj.get("enum").and_then(|v| v.as_array()) {
                let norm: Vec<Value> = enm.iter().map(normalize_numbers).collect();
                for i in 0..norm.len() {
                    if norm[i + 1..].contains(&norm[i]) {
                        errs.push("duplicate enum entry".to_string());
                        break;
                    }
                }
            }
            if let Some(pat) = obj.get("pattern").and_then(|v| v.as_str()) {
                if pat.len() > 4096 {
                    errs.push("pattern exceeds 4096 bytes".to_string());
                }
            }
            if let Some(props) = obj.get("properties").and_then(|v| v.as_object()) {
                for sub in props.values() {
                    schema_sanity(sub, errs);
                }
            }
            if let Some(items) = obj.get("items") {
                schema_sanity(items, errs);
            }
            if let Some(ap) = obj.get("additionalProperties") {
                if ap.is_object() {
                    schema_sanity(ap, errs);
                }
            }
        }
        // Wave56: JSON numbers compare by value (1 == 1.0, -0.0 == 0);
        // serde Number equality is representation-sensitive, so
        // integral floats are normalized to integers on both sides
        // before validation (enum/const/integer-type semantics).
        fn normalize_numbers(v: &Value) -> Value {
            match v {
                Value::Number(n) => match n.as_f64() {
                    Some(f)
                        if n.is_f64()
                            && f.is_finite()
                            && f.fract() == 0.0
                            && f >= i64::MIN as f64
                            && f < 9_223_372_036_854_775_808.0 =>
                    {
                        Value::from(f as i64)
                    }
                    _ => v.clone(),
                },
                Value::Array(a) => Value::Array(a.iter().map(normalize_numbers).collect()),
                Value::Object(m) => Value::Object(
                    m.iter()
                        .map(|(k, x)| (k.clone(), normalize_numbers(x)))
                        .collect(),
                ),
                _ => v.clone(),
            }
        }
        schema_sanity(schema, &mut schema_errs);
        if !schema_errs.is_empty() {
            return Ok(serde_json::json!({"valid": false, "errors": schema_errs}));
        }
        let norm_schema = normalize_numbers(schema);
        let norm_value = normalize_numbers(&input["value"]);
        match organelle_manifest::validate_input_against_schema(&norm_schema, &norm_value) {
            Ok(()) => Ok(serde_json::json!({"valid": true, "errors": []})),
            Err(errs) => Ok(serde_json::json!({"valid": false, "errors": errs})),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use organelle_host::Host;

    fn validate(value: Value, schema: Value) -> Value {
        let h = Host::new();
        h.register(organelle()).unwrap();
        let ctx = CallContext::new("test", vec![]);
        h.call(
            &ctx,
            "jv",
            "validate",
            serde_json::json!({"value": value, "schema": schema}),
        )
        .unwrap()
        .output
    }

    #[test]
    fn valid_and_invalid() {
        let schema = serde_json::json!({"type": "object", "required": ["a"]});
        let ok = validate(serde_json::json!({"a": 1}), schema.clone());
        assert_eq!(ok["valid"], serde_json::json!(true));
        let bad = validate(serde_json::json!({"b": 1}), schema);
        assert_eq!(bad["valid"], serde_json::json!(false));
        assert!(!bad["errors"].as_array().unwrap().is_empty());
    }

    #[test]
    fn malformed_schema_reported_not_panicking() {
        let out = validate(
            serde_json::json!({}),
            serde_json::json!({"type": "nonsense"}),
        );
        assert_eq!(out["valid"], serde_json::json!(false));
    }

    #[test]
    fn manifest_validates() {
        let m = serde_json::to_value(manifest()).unwrap();
        assert!(organelle_manifest::validate_manifest_json(&m).is_ok());
    }
}
