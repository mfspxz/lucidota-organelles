//! ref-capability-gap (codon `ga`) — capability-gap detection:
//! normalized missing-set calculation + frequency counting.
//!
//! Acquired 2026-12-27 (all-night lane W, capability 297 demo) from the
//! unmapped algo row `algo:open-sable-capability-gap-detection`
//! ("missing-set calculation / normalized hashing, frequency counting").
//! This is the metabolism's own OBSERVE organ: given what is required and
//! what is available, it names the exact gap — deterministically, with
//! content hashes so two runs over the same sets are provably identical.
//!
//! Normalization (the "normalized hashing" half): trim, lowercase, and
//! collapse every run of `[-_ \t]` to a single `-`; empty ids are rejected
//! (fail-closed, never silently dropped). Sets are deduplicated after
//! normalization; the number of duplicates dropped is reported, not hidden.
use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
use organelle_manifest::{
    Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
    MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

pub const MAX_IDS: usize = 10_000;
pub const MAX_ID_CHARS: usize = 256;
fn err(msg: impl Into<String>) -> OrganelleError {
    OrganelleError::new("rejected", msg)
}

/// Wave130: extended invisible set (variation selectors incl.
/// supplement, tag chars, Hangul fillers, grapheme joiner, braille
/// blank, ...) — the wave94/95 set let these mint lookalike
/// identities and leak through error echoes.
fn is_invisible(c: char) -> bool {
    matches!(c,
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
        .map(|c| {
            if c.is_control() || is_invisible(c) {
                '?'
            } else {
                c
            }
        })
        .collect();
    if s.chars().count() > 64 {
        out.push('\u{2026}');
    }
    out
}
fn type_name(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}
/// Wave130: missing vs null vs mistyped were conflated into one
/// message; distinguish them (schema `required` is not `null`).
fn field<'a>(input: &'a Value, key: &str, path: &str) -> Result<&'a Value, OrganelleError> {
    match input.get(key) {
        None => Err(err(format!("{path}: missing (required)"))),
        Some(Value::Null) => Err(err(format!("{path}: null not allowed"))),
        Some(v) => Ok(v),
    }
}

fn check_fields(input: &Value, allowed: &[&str], what: &str) -> Result<(), OrganelleError> {
    let obj = input
        .as_object()
        .ok_or_else(|| err(format!("{what}: object required")))?;
    if let Some(k) = obj.keys().find(|k| !allowed.contains(&k.as_str())) {
        return Err(err(format!("unknown field {}", echo(k))));
    }
    Ok(())
}

/// Normalize one capability id. Empty-after-normalization is an error.
pub fn normalize_id(raw: &str) -> Result<String, OrganelleError> {
    // Wave62: raw length was unbounded (megabytes of separators scanned
    // for a short id); 4096 chars is generous over the 256-char output cap.
    // Wave130: cap counted bytes while schema maxLength counts chars.
    if raw.chars().count() > 16_384 {
        return Err(err("capability id: raw length at most 16384 chars"));
    }
    let mut out = String::with_capacity(raw.len());
    let mut last_dash = true; // suppress leading separator run
    for c in raw.trim().chars() {
        if c.is_control() && c != '\t' {
            // Control chars (incl. newline) would make the one-per-line
            // set hash ambiguous: {"a\nb"} vs {"a", "b"}.
            return Err(err("capability id: control characters rejected"));
        }
        if is_invisible(c) {
            // Wave62: invisible format chars made ids invisibly distinct.
            return Err(err("capability id: invisible format characters rejected"));
        }
        // Wave62: unicode whitespace (NBSP, em-space) is a separator too;
        // trim() already treated it as whitespace at the edges.
        // Wave130: dash lookalikes (U+2010/U+2011/U+2212/U+FF0D) were
        // distinct id characters, not separators.
        if matches!(
            c,
            '-' | '_' | ' ' | '\t' | '\u{2010}' | '\u{2011}' | '\u{2212}' | '\u{ff0d}'
        ) || c.is_whitespace()
        {
            if !last_dash {
                out.push('-');
                last_dash = true;
            }
        } else {
            // Wave95: final sigma ς is the word-final lowercase of Σ;
            // fold it to σ so case variants of one word coincide.
            if c == '\u{03c2}' {
                out.push('\u{03c3}');
            } else {
                out.extend(c.to_lowercase());
            }
            last_dash = false;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    if out.is_empty() {
        return Err(err(format!(
            "capability id normalizes to empty: {}",
            echo(raw)
        )));
    }
    if out.chars().count() > MAX_ID_CHARS {
        return Err(err("capability id: at most 256 chars"));
    }
    Ok(out)
}

fn id_list(v: &Value, key: &str) -> Result<Vec<String>, OrganelleError> {
    let arr = v.as_array().ok_or_else(|| {
        err(format!(
            "{key}: array of id strings required, got {}",
            type_name(v)
        ))
    })?;
    if arr.len() > MAX_IDS {
        return Err(err(format!("{key}: at most {MAX_IDS} ids")));
    }
    // Wave95: per-id caps admitted ~160MB of raw text per list
    // (10000 x 16KB); bound the total before normalizing any of it.
    let total: usize = arr.iter().map(|x| x.as_str().map_or(0, |s| s.len())).sum();
    if total > 4 * 1024 * 1024 {
        return Err(err(format!("{key}: total id text at most 4MiB")));
    }
    arr.iter()
        .enumerate()
        .map(|(i, x)| {
            x.as_str()
                .ok_or_else(|| {
                    err(format!(
                        "{key}[{i}]: id string required, got {}",
                        type_name(x)
                    ))
                })
                .and_then(normalize_id)
        })
        .collect()
}

/// sha256 of the canonical form: sorted unique ids, one per line, trailing \n.
pub fn set_hash(set: &BTreeSet<String>) -> String {
    let mut h = Sha256::new();
    for id in set {
        h.update(id.as_bytes());
        h.update(b"\n");
    }
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

pub struct Gap {
    pub missing: BTreeSet<String>,
    pub present: BTreeSet<String>,
    pub surplus: BTreeSet<String>,
    pub required: BTreeSet<String>,
    pub available: BTreeSet<String>,
    pub duplicates_dropped: usize,
}

/// The missing-set calculation: missing = required − available.
pub fn gap(required_raw: &[String], available_raw: &[String]) -> Gap {
    let required: BTreeSet<String> = required_raw.iter().cloned().collect();
    let available: BTreeSet<String> = available_raw.iter().cloned().collect();
    let duplicates_dropped =
        (required_raw.len() - required.len()) + (available_raw.len() - available.len());
    Gap {
        missing: required.difference(&available).cloned().collect(),
        present: required.intersection(&available).cloned().collect(),
        surplus: available.difference(&required).cloned().collect(),
        required,
        available,
        duplicates_dropped,
    }
}

fn gap_json(g: &Gap) -> Value {
    let coverage = if g.required.is_empty() {
        1.0
    } else {
        g.present.len() as f64 / g.required.len() as f64
    };
    serde_json::json!({
        "missing": g.missing.iter().collect::<Vec<_>>(),
        "present": g.present.iter().collect::<Vec<_>>(),
        "surplus": g.surplus.iter().collect::<Vec<_>>(),
        "counts": {
            "required": g.required.len(),
            "available": g.available.len(),
            "present": g.present.len(),
            "missing": g.missing.len(),
            "surplus": g.surplus.len(),
            "duplicates_dropped": g.duplicates_dropped,
        },
        "coverage": coverage,
        "complete": g.missing.is_empty(),
        "hashes": {
            "required": set_hash(&g.required),
            "available": set_hash(&g.available),
            "missing": set_hash(&g.missing),
        },
    })
}

pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    // Wave62: unknown op was masked by the shape check; unknown fields
    // were silently ignored.
    match op {
        "gap" => {
            check_fields(input, &["required", "available"], "input")?;
            let required = id_list(field(input, "required", "required")?, "required")?;
            let available = id_list(field(input, "available", "available")?, "available")?;
            Ok(gap_json(&gap(&required, &available)))
        }
        "frequency" => {
            check_fields(input, &["items"], "input")?;
            let items = id_list(field(input, "items", "items")?, "items")?;
            let mut counts: BTreeMap<String, usize> = BTreeMap::new();
            for it in &items {
                *counts.entry(it.clone()).or_insert(0) += 1;
            }
            // Deterministic order: count desc, then id asc (stable tie-break).
            let mut ranked: Vec<(&String, &usize)> = counts.iter().collect();
            ranked.sort_by(|a, b| b.1.cmp(a.1).then_with(|| a.0.cmp(b.0)));
            Ok(serde_json::json!({
                "total": items.len(),
                "distinct": counts.len(),
                "counts": ranked.iter()
                    .map(|(id, n)| serde_json::json!({"id": id, "count": n}))
                    .collect::<Vec<_>>(),
            }))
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
        name: "capability-gap".to_string(),
        codon: "ga".to_string(),
        version: "1.0.0".to_string(),
        description: "Capability-gap detection: normalized missing-set calculation + frequency counting (open-sable.capability-gap-detection)".to_string(),
        contracts: vec![
            Contract { op: "gap".to_string(), description: "missing = required - available over normalized ids, with coverage and set hashes".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["required","available"],"properties":{"required":{"type":"array","maxItems":10000,"items":{"type":"string","maxLength":16384,"description":"raw id; normalized form at most 256 chars; total id text per list at most 4MiB (handler-enforced)"}},"available":{"type":"array","maxItems":10000,"items":{"type":"string","maxLength":16384,"description":"raw id; normalized form at most 256 chars; total id text per list at most 4MiB (handler-enforced)"}}}}), mutation_class: Some(MutationClass::ReadOnly), required_capability: None },
            Contract { op: "frequency".to_string(), description: "frequency counting over normalized ids, count-desc/id-asc deterministic ranking".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["items"],"properties":{"items":{"type":"array","maxItems":10000,"items":{"type":"string","maxLength":16384,"description":"raw id; normalized form at most 256 chars; total id text per list at most 4MiB (handler-enforced)"}}}}), mutation_class: Some(MutationClass::ReadOnly), required_capability: None },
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
    fn manifest_validates() {
        let m = serde_json::to_value(manifest()).unwrap();
        assert!(organelle_manifest::validate_manifest_json(&m).is_ok());
    }

    #[test]
    fn normalization_collapses_variants() {
        assert_eq!(
            normalize_id(" Capability_Gap  Detection ").unwrap(),
            "capability-gap-detection"
        );
        assert_eq!(
            normalize_id("capability-gap-detection").unwrap(),
            "capability-gap-detection"
        );
        assert!(normalize_id("  -- ").is_err());
        assert!(normalize_id("").is_err());
    }

    #[test]
    fn gap_is_exact_missing_set() {
        let req = vec!["a".into(), "b".into(), "c".into(), "b".into()];
        let av = vec!["b".into(), "d".into()];
        let g = gap(&req, &av);
        assert_eq!(g.missing.iter().collect::<Vec<_>>(), vec!["a", "c"]);
        assert_eq!(g.present.len(), 1);
        assert_eq!(g.surplus.iter().collect::<Vec<_>>(), vec!["d"]);
        assert_eq!(g.duplicates_dropped, 1);
    }

    #[test]
    fn set_hash_is_order_independent_and_content_sensitive() {
        let a: BTreeSet<String> = ["x".into(), "y".into()].into_iter().collect();
        let b: BTreeSet<String> = ["y".into(), "x".into()].into_iter().collect();
        let c: BTreeSet<String> = ["x".into()].into_iter().collect();
        assert_eq!(set_hash(&a), set_hash(&b));
        assert_ne!(set_hash(&a), set_hash(&c));
        // Empty set hashes the empty string.
        assert_eq!(
            set_hash(&BTreeSet::new()),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }

    #[test]
    fn frequency_tie_breaks_by_id() {
        let out = handle_op(
            "frequency",
            &serde_json::json!({"items": ["B", "a", "b", "A", "c"]}),
        )
        .unwrap();
        assert_eq!(out["total"], 5);
        assert_eq!(out["distinct"], 3);
        assert_eq!(out["counts"][0], serde_json::json!({"id": "a", "count": 2}));
        assert_eq!(out["counts"][1], serde_json::json!({"id": "b", "count": 2}));
    }

    #[test]
    fn unknown_op_and_bad_input_reject() {
        assert!(handle_op("nope", &serde_json::json!({})).is_err());
        assert!(handle_op(
            "gap",
            &serde_json::json!({"required": [1], "available": []})
        )
        .is_err());
        assert!(handle_op(
            "gap",
            &serde_json::json!({"required": [" "], "available": []})
        )
        .is_err());
    }
}
