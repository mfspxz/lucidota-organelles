//! org-013 — Reference organelle: kv-store (codon `kv`).
//!
//! In-memory key-value store. `get`/`list` are ReadOnly; `put`/`delete`
//! are Write and require the `kv.write` capability (per-contract authority
//! override — the organelle-level default stays ReadOnly).

use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
use organelle_manifest::{
    Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
    MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "kv-store".to_string(),
        codon: "kv".to_string(),
        version: "1.0.0".to_string(),
        description: "reference in-memory key-value organelle".to_string(),
        contracts: vec![
            Contract {
                op: "put".to_string(),
                description: "store value under key".to_string(),
                input_schema: serde_json::json!({
                    "type": "object", "required": ["key", "value"],
                    "additionalProperties": false,
                    "properties": {"key": {"type": "string", "minLength": 1, "maxLength": 1024}, "value": {}}
                }),
                mutation_class: Some(MutationClass::Write),
                required_capability: Some("kv.write".to_string()),
            },
            Contract {
                op: "get".to_string(),
                description: "read value by key".to_string(),
                input_schema: serde_json::json!({
                    "type": "object", "required": ["key"],
                    "additionalProperties": false,
                    "properties": {"key": {"type": "string", "minLength": 1, "maxLength": 1024}}
                }),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "delete".to_string(),
                description: "delete key".to_string(),
                input_schema: serde_json::json!({
                    "type": "object", "required": ["key"],
                    "additionalProperties": false,
                    "properties": {"key": {"type": "string", "minLength": 1, "maxLength": 1024}}
                }),
                mutation_class: Some(MutationClass::Write),
                required_capability: Some("kv.write".to_string()),
            },
            Contract {
                op: "list".to_string(),
                description: "list all keys".to_string(),
                input_schema: serde_json::json!({
                    "type": "object", "additionalProperties": false, "properties": {}
                }),
                mutation_class: None,
                required_capability: None,
            },
        ],
        authority: Authority {
            mutation_class: MutationClass::ReadOnly,
            declared_valence: Valence::Candidate,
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

pub struct KvStore {
    manifest: OrganelleManifest,
    data: Mutex<HashMap<String, Value>>,
}

/// Fresh kv-store instance.
pub fn organelle() -> Arc<dyn Organelle> {
    Arc::new(KvStore {
        manifest: manifest(),
        data: Mutex::new(HashMap::new()),
    })
}

const MAX_KEY_BYTES: usize = 1024;
const MAX_VALUE_BYTES: usize = 100_000;
const MAX_ENTRIES: usize = 10_000;
const MAX_VALUE_DEPTH: usize = 64;
const MAX_VALUE_NODES: usize = 100_000;

fn checked_key(input: &Value) -> Result<String, OrganelleError> {
    let key = input
        .get("key")
        .and_then(Value::as_str)
        .ok_or_else(|| OrganelleError::new("rejected", "key required string"))?;
    if key.is_empty() || key.len() > MAX_KEY_BYTES {
        return Err(OrganelleError::new(
            "rejected",
            format!("key length must be 1..={MAX_KEY_BYTES} bytes"),
        ));
    }
    Ok(key.to_string())
}

/// Exact serialized length of a JSON string (quotes + escapes).
fn escaped_len(s: &str) -> usize {
    let mut n = 2usize;
    for c in s.chars() {
        n += match c {
            '"' | '\\' | '\n' | '\r' | '\t' | '\u{8}' | '\u{c}' => 2,
            c if (c as u32) < 0x20 => 6,
            c => c.len_utf8(),
        };
    }
    n
}

/// Iterative bound on a stored value: serialized size, depth, node count.
/// Wave58: accounting is exact serialized bytes — escape expansion and
/// wide numbers previously bypassed MAX_VALUE_BYTES.
fn checked_value(v: &Value) -> Result<(), OrganelleError> {
    let mut stack: Vec<(&Value, usize)> = vec![(v, 0)];
    let mut nodes = 0usize;
    let mut bytes = 0usize;
    while let Some((cur, depth)) = stack.pop() {
        nodes += 1;
        if nodes > MAX_VALUE_NODES || depth > MAX_VALUE_DEPTH {
            return Err(OrganelleError::new(
                "rejected",
                "value too deep or too large",
            ));
        }
        match cur {
            Value::String(s) => bytes += escaped_len(s),
            Value::Array(a) => {
                bytes += 2 + a.len().saturating_sub(1);
                stack.extend(a.iter().map(|x| (x, depth + 1)));
            }
            Value::Object(o) => {
                bytes += 2 + o.len().saturating_sub(1);
                for (k, x) in o {
                    bytes += escaped_len(k) + 1;
                    stack.push((x, depth + 1));
                }
            }
            Value::Number(n) => bytes += n.to_string().len(),
            Value::Bool(b) => bytes += if *b { 4 } else { 5 },
            Value::Null => bytes += 4,
        }
        if bytes > MAX_VALUE_BYTES {
            return Err(OrganelleError::new(
                "rejected",
                format!("value exceeds {MAX_VALUE_BYTES} bytes"),
            ));
        }
    }
    Ok(())
}

impl Organelle for KvStore {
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
        // Wave28: missing/mistyped key previously defaulted to "" and a
        // missing value stored as null; store was unbounded. Explicit
        // null value remains valid; absent value is rejected.
        // Wave58: unknown fields (ttl/default/prefix) were silently ignored.
        let allowed: &[&str] = match op {
            "put" => &["key", "value"],
            "get" | "delete" => &["key"],
            "list" => &[],
            _ => return Err(OrganelleError::not_found(format!("unknown op {op}"))),
        };
        if let Some(obj) = input.as_object() {
            for k in obj.keys() {
                if !allowed.contains(&k.as_str()) {
                    return Err(OrganelleError::new(
                        "rejected",
                        format!("unknown field \"{k}\""),
                    ));
                }
            }
        }
        let mut data = self
            .data
            .lock()
            .map_err(|_| OrganelleError::failed("kv lock poisoned"))?;
        match op {
            "put" => {
                let key = checked_key(&input)?;
                let value = input
                    .get("value")
                    .ok_or_else(|| OrganelleError::new("rejected", "value required"))?;
                checked_value(value)?;
                if !data.contains_key(&key) && data.len() >= MAX_ENTRIES {
                    return Err(OrganelleError::new(
                        "rejected",
                        format!("kv store full ({MAX_ENTRIES} entries)"),
                    ));
                }
                data.insert(key.clone(), value.clone());
                Ok(serde_json::json!({"ok": true, "key": key}))
            }
            "get" => {
                let key = checked_key(&input)?;
                match data.get(&key) {
                    Some(v) => Ok(serde_json::json!({"found": true, "key": key, "value": v})),
                    None => Ok(serde_json::json!({"found": false, "key": key})),
                }
            }
            "delete" => {
                let key = checked_key(&input)?;
                let existed = data.remove(&key).is_some();
                Ok(serde_json::json!({"ok": true, "key": key, "existed": existed}))
            }
            "list" => {
                let mut keys: Vec<String> = data.keys().cloned().collect();
                keys.sort();
                Ok(serde_json::json!({"keys": keys, "count": keys.len()}))
            }
            _ => Err(OrganelleError::not_found(format!("unknown op {op}"))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use organelle_host::Host;

    fn host_with(caps_holder: bool) -> (Arc<Host>, CallContext) {
        let h = Host::new();
        h.register(organelle()).unwrap();
        let caps = if caps_holder {
            vec!["kv.write".to_string()]
        } else {
            vec![]
        };
        (h, CallContext::new("test", caps))
    }

    #[test]
    fn put_get_delete_roundtrip() {
        let (h, ctx) = host_with(true);
        h.call(
            &ctx,
            "kv",
            "put",
            serde_json::json!({"key": "a", "value": 1}),
        )
        .unwrap();
        let got = h
            .call(&ctx, "kv", "get", serde_json::json!({"key": "a"}))
            .unwrap()
            .output;
        assert_eq!(got["value"], serde_json::json!(1));
        let del = h
            .call(&ctx, "kv", "delete", serde_json::json!({"key": "a"}))
            .unwrap()
            .output;
        assert_eq!(del["existed"], serde_json::json!(true));
        let gone = h
            .call(&ctx, "kv", "get", serde_json::json!({"key": "a"}))
            .unwrap()
            .output;
        assert_eq!(gone["found"], serde_json::json!(false));
    }

    #[test]
    fn put_without_capability_denied() {
        let (h, ctx) = host_with(false);
        let e = h
            .call(
                &ctx,
                "kv",
                "put",
                serde_json::json!({"key": "a", "value": 1}),
            )
            .unwrap_err();
        assert_eq!(e.verdict, organelle_host::CallVerdict::Denied);
        let list = h
            .call(&ctx, "kv", "list", serde_json::json!({}))
            .unwrap()
            .output;
        assert_eq!(list["count"], serde_json::json!(0));
    }

    #[test]
    fn list_sorted() {
        let (h, ctx) = host_with(true);
        for k in ["c", "a", "b"] {
            h.call(
                &ctx,
                "kv",
                "put",
                serde_json::json!({"key": k, "value": true}),
            )
            .unwrap();
        }
        let list = h
            .call(&ctx, "kv", "list", serde_json::json!({}))
            .unwrap()
            .output;
        assert_eq!(list["keys"], serde_json::json!(["a", "b", "c"]));
    }

    #[test]
    fn manifest_validates() {
        let m = serde_json::to_value(manifest()).unwrap();
        assert!(organelle_manifest::validate_manifest_json(&m).is_ok());
    }
}
