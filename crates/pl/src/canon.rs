//! PL Canonical JSON v1.
//! - UTF-8
//! - object keys sorted — EXPLICITLY, by the code below. serde_json::Map
//!   is BTreeMap-backed (sorted iteration) only while the `preserve_order`
//!   feature is OFF in the consumer's build graph; with it on, Map is
//!   IndexMap-backed and iterates in insertion order. Canonicalization
//!   must not depend on which features a consumer enables: the Exchange
//!   worker build enables preserve_order (via exchange-core), and the
//!   previous iteration-order rebuild made every externally minted
//!   envelope fail sig verification there (2026-11-22 wasm defect).
//! - no insignificant whitespace (compact separators)
//! - integers only for numbers in our schema (no float formatting ambiguity)
//! - no duplicate keys (parser rejects)
//! - schema version always present
//!
//! canonical(v) := serde_json::to_string over explicitly key-sorted values.
//! Any record hashed by PL is hashed over this exact byte string.
//! Key order is Rust `str` order = UTF-8 byte order, matching the Python
//! (sort_keys) and JS (UTF-8 comparator) reference canonicalizers.
use serde_json::{Map, Value};

/// Object entries in canonical (sorted-key) order, independent of the
/// backing store of `m`.
fn sorted_entries(m: &Map<String, Value>) -> Vec<(&String, &Value)> {
    let mut entries: Vec<(&String, &Value)> = m.iter().collect();
    entries.sort_by(|a, b| a.0.cmp(b.0));
    entries
}

pub fn canonical(v: &Value) -> Result<String, String> {
    // Rebuild the top-level object inserting keys in sorted order, so the
    // serialized bytes are sorted regardless of Map's backing store.
    match v {
        Value::Object(m) => {
            let mut sorted: Map<String, Value> = Map::new();
            for (k, val) in sorted_entries(m) {
                sorted.insert(k.clone(), canonical_value(val)?);
            }
            serde_json::to_string(&Value::Object(sorted)).map_err(|e| e.to_string())
        }
        _ => Err("canonical: top-level must be an object".into()),
    }
}

/// Canonical bytes for ANY JSON value (objects key-sorted, compact).
/// Used for hashing arrays (proof bundles). Same byte construction as
/// `canonical` for objects.
pub fn canonical_any(v: &Value) -> Result<String, String> {
    serde_json::to_string(&canonical_value(v)?).map_err(|e| e.to_string())
}

fn canonical_value(v: &Value) -> Result<Value, String> {
    match v {
        Value::Object(m) => {
            let mut sorted = Map::new();
            for (k, val) in sorted_entries(m) {
                sorted.insert(k.clone(), canonical_value(val)?);
            }
            Ok(Value::Object(sorted))
        }
        Value::Array(a) => {
            let mut out = Vec::with_capacity(a.len());
            for x in a {
                out.push(canonical_value(x)?);
            }
            Ok(Value::Array(out))
        }
        Value::Number(n) => {
            if n.is_f64() {
                Err("canonical: floats are not permitted in PL records".into())
            } else if n.as_i64().is_none() {
                // u64 beyond i64::MAX: outside the i64 interop contract
                // (PL-REQ-019, XIMPL-2). The Python port rejects these at
                // canonicalization time; the reference must agree.
                Err("canonical: integer outside i64 interop range".into())
            } else {
                Ok(v.clone())
            }
        }
        _ => Ok(v.clone()),
    }
}

/// sha256 hex of the canonical bytes.
pub fn hash_record(v: &Value) -> Result<String, String> {
    use sha2::{Digest, Sha256};
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let c = canonical(v)?;
    let digest = Sha256::digest(c.as_bytes());
    let mut out = String::with_capacity(digest.len() * 2);
    for &byte in digest.iter() {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0F) as usize] as char);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn keys_sorted_no_whitespace() {
        let v = json!({"z":1,"a":{"y":2,"b":3}});
        assert_eq!(canonical(&v).unwrap(), r#"{"a":{"b":3,"y":2},"z":1}"#);
    }
    #[test]
    fn floats_rejected() {
        assert!(canonical(&json!({"x":1.5})).is_err());
    }
    #[test]
    fn i64_boundaries_accepted() {
        assert!(canonical(&json!({"x":9223372036854775807i64})).is_ok());
        assert!(canonical(&json!({"x":-9223372036854775808i64})).is_ok());
    }
    #[test]
    fn u64_beyond_i64_rejected() {
        // 2^63: parses as u64, but outside the i64 interop contract (XIMPL-2).
        let v: Value = serde_json::from_str(r#"{"x":9223372036854775808}"#).unwrap();
        assert!(canonical(&v).is_err());
        let v: Value = serde_json::from_str(r#"{"x":18446744073709551615}"#).unwrap();
        assert!(canonical(&v).is_err());
    }
    /// Row 44 differential corpus: PL canon and manifest
    /// canonical_json_checked are two implementations of ONE rule —
    /// byte-identical on every accepted value, both refuse floats and
    /// u64>i64. If this fails, the estate has two canonicalizations
    /// again and digests diverge silently.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn differential_corpus_vs_manifest_canon() {
        use organelle_manifest::canonical_json_checked;
        let corpus: Vec<Value> = vec![
            json!({"z":1,"a":{"y":2,"b":3}}),
            json!({"s":"héllo\n\t\"\\","n":-42,"b":true,"x":null}),
            json!({"deep":{"a":[{"k":1},{"k":2}],"empty":{},"arr":[]}}),
            json!({"max":9223372036854775807i64,"min":-9223372036854775808i64,"zero":0}),
            json!({"unicode_key_é":1,"a":2,"Z":3}),
            serde_json::from_str(r#"{"dup":1,"dup":2}"#).unwrap(),
            json!([3,{"b":1,"a":2},"x"]),
            json!("plain"),
            json!(42),
        ];
        for v in &corpus {
            assert_eq!(
                canonical_any(v).unwrap(),
                canonical_json_checked(v).unwrap(),
                "canon divergence on {v}"
            );
        }
        for bad in [
            json!({"x":1.5}),
            json!({"x":[2.0]}),
            serde_json::from_str::<Value>(r#"{"x":9223372036854775808}"#).unwrap(),
        ] {
            assert!(canonical_any(&bad).is_err(), "pl accepted {bad}");
            assert!(
                canonical_json_checked(&bad).is_err(),
                "manifest accepted {bad}"
            );
        }
    }
    #[test]
    fn hash_stable() {
        let v = json!({"b":2,"a":1});
        assert_eq!(hash_record(&v).unwrap(), hash_record(&v).unwrap());
    }
    #[test]
    fn parse_reserialize_cycle_stable() {
        // MSX-094 regression: canonical bytes are a fixed point
        // across a parse + re-serialize cycle, and a raw-text input
        // with shuffled keys and insignificant whitespace lands on
        // the same bytes. (Floats never reach this path — they are
        // rejected by canonical_value; see floats_rejected.)
        let v = json!({"z":[1,{"b":true,"a":"x"}],"a":{"n":-42,"s":"héllo"},"m":9223372036854775807i64});
        let c1 = canonical(&v).unwrap();
        let reparsed: Value = serde_json::from_str(&c1).unwrap();
        let c2 = canonical(&reparsed).unwrap();
        assert_eq!(c1, c2);
        let raw: Value = serde_json::from_str(
            "{ \"m\": 9223372036854775807, \"a\": {\"s\":\"héllo\",\"n\":-42}, \"z\": [1, {\"a\":\"x\",\"b\":true}] }",
        )
        .unwrap();
        assert_eq!(canonical(&raw).unwrap(), c1);
    }
}
