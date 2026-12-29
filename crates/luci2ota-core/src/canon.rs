//! Deterministic canonical JSON serialization.
//!
//! Explicitly sorts all JSON object keys recursively into a `BTreeMap` before
//! writing bytes. This guarantees byte-identical hashing and signing even if a
//! downstream crate enables `serde_json`'s `preserve_order` Cargo feature.

use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;
use thiserror::Error;

/// Errors returned during canonical serialization.
#[derive(Debug, Error)]
pub enum CanonError {
    #[error("failed to convert value into JSON AST: {0}")]
    ToValue(#[from] serde_json::Error),
}

/// Serialize any `Serialize` value into deterministic canonical JSON bytes
/// with lexicographically sorted object keys at every nesting depth.
pub fn to_canonical_bytes<T: Serialize>(value: &T) -> Result<Vec<u8>, CanonError> {
    let val = serde_json::to_value(value)?;
    let mut out = Vec::with_capacity(256);
    write_canonical_value(&val, &mut out)?;
    Ok(out)
}

fn write_canonical_value(val: &Value, out: &mut Vec<u8>) -> Result<(), CanonError> {
    match val {
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {
            serde_json::to_writer(&mut *out, val)?;
        }
        Value::Array(items) => {
            out.push(b'[');
            for (idx, item) in items.iter().enumerate() {
                if idx > 0 {
                    out.push(b',');
                }
                write_canonical_value(item, out)?;
            }
            out.push(b']');
        }
        Value::Object(map) => {
            let sorted: BTreeMap<&String, &Value> = map.iter().collect();
            out.push(b'{');
            for (idx, (k, v)) in sorted.iter().enumerate() {
                if idx > 0 {
                    out.push(b',');
                }
                serde_json::to_writer(&mut *out, k)?;
                out.push(b':');
                write_canonical_value(v, out)?;
            }
            out.push(b'}');
        }
    }
    Ok(())
}
