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

/// Wave91: error echoes of caller-controlled op/field names are
/// bounded and masked (control/format/bidi chars become '?').
fn bounded(s: &str) -> String {
    s.chars()
        .take(64)
        .map(|c| {
            if c.is_control()
                || matches!(c, '\u{ad}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
                    | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2064}'
                    | '\u{2066}'..='\u{2069}' | '\u{feff}')
            {
                '?'
            } else {
                c
            }
        })
        .collect()
}

fn is_format_char(c: char) -> bool {
    matches!(c, '\u{ad}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
        | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2064}'
        | '\u{2066}'..='\u{2069}' | '\u{feff}')
}

pub struct KvStore {
    manifest: OrganelleManifest,
    // Wave91: entries carry their accounted byte size and the store
    // tracks a total, so entry/value caps compose into a real budget.
    data: Mutex<KvState>,
}

#[derive(Default)]
struct KvState {
    entries: HashMap<String, (Value, usize)>,
    total_bytes: usize,
}

/// Fresh kv-store instance.
pub fn organelle() -> Arc<dyn Organelle> {
    Arc::new(KvStore {
        manifest: manifest(),
        data: Mutex::new(KvState::default()),
    })
}

// Wave91: schema maxLength counts characters, so the key cap is in
// chars (a 600-char multibyte key is schema-valid).
const MAX_KEY_CHARS: usize = 1024;
// Wave91: total accounted bytes (escaped key + serialized value)
// across all entries; per-entry caps alone allowed ~1GB.
const MAX_TOTAL_BYTES: usize = 16 * 1024 * 1024;
const MAX_VALUE_BYTES: usize = 100_000;
const MAX_ENTRIES: usize = 10_000;
const MAX_VALUE_DEPTH: usize = 64;
const MAX_VALUE_NODES: usize = 100_000;

fn checked_key(input: &Value) -> Result<String, OrganelleError> {
    let key = input
        .get("key")
        .and_then(Value::as_str)
        .ok_or_else(|| OrganelleError::new("rejected", "key required string"))?;
    if key.is_empty() || key.chars().count() > MAX_KEY_CHARS {
        return Err(OrganelleError::new(
            "rejected",
            format!("key length must be 1..={MAX_KEY_CHARS} chars"),
        ));
    }
    // Wave91: padded/invisible/control keys minted lookalike
    // identities distinct from the plain key.
    if key.trim() != key || key.chars().any(|c| c.is_control() || is_format_char(c)) {
        return Err(OrganelleError::new(
            "rejected",
            "key must not be padded or contain control/format chars",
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
fn checked_value(v: &Value) -> Result<usize, OrganelleError> {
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
                // Wave91: cap before extending the walk stack.
                if nodes + stack.len() + a.len() > MAX_VALUE_NODES {
                    return Err(OrganelleError::new(
                        "rejected",
                        "value too deep or too large",
                    ));
                }
                stack.extend(a.iter().map(|x| (x, depth + 1)));
            }
            Value::Object(o) => {
                bytes += 2 + o.len().saturating_sub(1);
                if nodes + stack.len() + o.len() > MAX_VALUE_NODES {
                    return Err(OrganelleError::new(
                        "rejected",
                        "value too deep or too large",
                    ));
                }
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
    Ok(bytes)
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
            _ => {
                return Err(OrganelleError::not_found(format!(
                    "unknown op {}",
                    bounded(op)
                )))
            }
        };
        // Wave91: non-object input was accepted by list (no fields to
        // check) and fell through to field errors elsewhere.
        let Some(obj) = input.as_object() else {
            return Err(OrganelleError::new("rejected", "input must be an object"));
        };
        for k in obj.keys() {
            if !allowed.contains(&k.as_str()) {
                return Err(OrganelleError::new(
                    "rejected",
                    format!("unknown field \"{}\"", bounded(k)),
                ));
            }
        }
        // Wave91: recover a poisoned lock instead of failing forever.
        let mut data = self
            .data
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        match op {
            "put" => {
                let key = checked_key(&input)?;
                let value = input
                    .get("value")
                    .ok_or_else(|| OrganelleError::new("rejected", "value required"))?;
                let entry_bytes = escaped_len(&key) + checked_value(value)?;
                if !data.entries.contains_key(&key) && data.entries.len() >= MAX_ENTRIES {
                    return Err(OrganelleError::new(
                        "rejected",
                        format!("kv store full ({MAX_ENTRIES} entries)"),
                    ));
                }
                let old_bytes = data.entries.get(&key).map_or(0, |(_, n)| *n);
                let new_total = data.total_bytes - old_bytes + entry_bytes;
                if new_total > MAX_TOTAL_BYTES {
                    return Err(OrganelleError::new(
                        "rejected",
                        format!("kv store byte budget exceeded ({MAX_TOTAL_BYTES} bytes)"),
                    ));
                }
                data.total_bytes = new_total;
                data.entries
                    .insert(key.clone(), (value.clone(), entry_bytes));
                Ok(serde_json::json!({"ok": true, "key": key}))
            }
            "get" => {
                let key = checked_key(&input)?;
                match data.entries.get(&key) {
                    Some((v, _)) => Ok(serde_json::json!({"found": true, "key": key, "value": v})),
                    None => Ok(serde_json::json!({"found": false, "key": key})),
                }
            }
            "delete" => {
                let key = checked_key(&input)?;
                let existed = match data.entries.remove(&key) {
                    Some((_, n)) => {
                        data.total_bytes -= n;
                        true
                    }
                    None => false,
                };
                Ok(serde_json::json!({"ok": true, "key": key, "existed": existed}))
            }
            "list" => {
                let mut keys: Vec<String> = data.entries.keys().cloned().collect();
                keys.sort();
                Ok(serde_json::json!({"keys": keys, "count": keys.len()}))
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
