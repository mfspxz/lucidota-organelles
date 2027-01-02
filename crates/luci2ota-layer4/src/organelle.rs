//! Membrane adapter (codon `l4`) over the vendored luci2ota-layer4
//! DocForge (registry row 194): compile numbered markdown into a
//! dual-recall manual, lookup/search sections, render llms.txt /
//! machine graph / human HTML, deterministic set diff. Ops call the
//! real library directly; stateless per call.
use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
use organelle_manifest::{
    Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
    MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
};
use serde_json::{json, Value};
use std::sync::Arc;

use crate::docforge::{compile_manual, CompiledManual};

/// Wave162: JSON shape name for missing/null/mistyped distinction.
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
fn err(m: impl Into<String>) -> OrganelleError {
    OrganelleError::new("rejected", m)
}
/// Wave92: op/field/format/id echoes were unbounded with control/bidi.
fn bounded(s: &str) -> String {
    let mut out: String = s
        .chars()
        .take(64)
        .map(|c| {
            if c.is_control() || crate::docforge::is_identity_format_char(c) {
                '?'
            } else {
                c
            }
        })
        .collect();
    if s.chars().count() > 64 {
        out.push('…');
    }
    out
}
fn req_str<'a>(input: &'a Value, k: &str) -> Result<&'a str, OrganelleError> {
    // Wave126: missing vs mistyped kept distinct.
    match input.get(k) {
        None => Err(err(format!("{k} missing"))),
        Some(v) => v
            .as_str()
            .ok_or_else(|| err(format!("{k} must be a string, got {}", shape(v)))),
    }
}
fn compile(input: &Value) -> Result<CompiledManual, OrganelleError> {
    let markdown = req_str(input, "markdown")?;
    if markdown.len() > 1_048_576 {
        return Err(err("markdown capped at 1MiB"));
    }
    // Absent title/version keep defaults; present-but-mistyped rejects
    // instead of silently defaulting (wave28).
    let opt_str = |k: &str, default: &'static str| -> Result<&str, OrganelleError> {
        match input.get(k) {
            None => Ok(default),
            Some(v) => v
                .as_str()
                .ok_or_else(|| err(format!("{k} must be a string, got {}", shape(v)))),
        }
    };
    compile_manual(
        opt_str("title", "manual")?,
        opt_str("version", "0.1.0")?,
        markdown,
    )
    .map_err(|e| err(e.to_string()))
}

pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    // Wave58: unknown/typo'd fields (titel, limit, theme) were silently
    // ignored, falling back to defaults; per-op allowlists reject them.
    let allowed: &[&str] = match op {
        "compile_manual" => &["markdown", "title", "version"],
        "lookup" => &["markdown", "title", "version", "id"],
        "search" => &["markdown", "title", "version", "query"],
        "render" => &["markdown", "title", "version", "format"],
        "set_diff" => &["before", "after"],
        _ => {
            return Err(OrganelleError::not_found(format!(
                "unknown op {}",
                bounded(op)
            )))
        }
    };
    // Wave92: non-object input was masked as a missing-field error.
    let obj = input
        .as_object()
        .ok_or_else(|| err(format!("input must be object, got {}", shape(input))))?;
    for (k, v) in obj {
        if !allowed.contains(&k.as_str()) {
            return Err(err(format!(
                "unknown field \"{}\" (value: {})",
                bounded(k),
                shape(v)
            )));
        }
    }
    match op {
        "compile_manual" => {
            let m = compile(input)?;
            Ok(json!({
                "title": m.title, "version": m.version,
                "manual_digest_hex": m.manual_digest.to_hex(),
                "sections": m.sections.iter().map(|s| json!({
                    "id": s.id, "title": s.title, "level": s.level,
                    "parent": s.parent, "children": s.children, "xrefs": s.xrefs,
                    "body_digest_hex": s.body_digest.to_hex(),
                })).collect::<Vec<_>>(),
            }))
        }
        "lookup" => {
            let m = compile(input)?;
            let id = req_str(input, "id")?;
            // Wave126: malformed id is a rejection, not not_found.
            if id.is_empty()
                || id.split('.').count() > 6
                || id.len() > 64
                || id.trim() != id
                || !id.split('.').all(|c| {
                    !c.is_empty() && c.bytes().all(|b| b.is_ascii_digit()) && !c.starts_with('0')
                })
            {
                return Err(err("id must be a canonical numbered section id"));
            }
            match m.lookup(id) {
                Some(s) => Ok(serde_json::to_value(s).map_err(|e| err(e.to_string()))?),
                None => Err(OrganelleError::not_found(format!(
                    "no section {}",
                    bounded(id)
                ))),
            }
        }
        "search" => {
            let m = compile(input)?;
            let query = req_str(input, "query")?;
            // Wave126: empty/padded/invisible queries were silently
            // trimmed into a different search.
            if query.trim().is_empty()
                || query.trim() != query
                || query
                    .chars()
                    .any(|c| c.is_control() || crate::docforge::is_format_char(c))
            {
                return Err(err("query must be canonical, non-blank, unpadded"));
            }
            if query.chars().count() > 4096 {
                return Err(err("query capped at 4096 chars"));
            }
            let all = m.search(query);
            let total = all.len();
            let hits: Vec<Value> = all
                .into_iter()
                .take(64)
                .map(|s| json!({"id": s.id, "title": s.title}))
                .collect();
            // Wave58: truncation at 64 was silent; report total/truncated.
            Ok(json!({"hits": hits, "total": total, "truncated": total > 64}))
        }
        "render" => {
            let m = compile(input)?;
            let format = match input.get("format") {
                None => "llms_txt",
                Some(v) => v
                    .as_str()
                    .ok_or_else(|| err(format!("format must be a string, got {}", shape(v))))?,
            };
            let body = match format {
                "llms_txt" => m.render_llms_txt(),
                "machine_graph_json" => m.render_machine_graph_json(),
                "human_html" => m.render_human_html(),
                other => return Err(err(format!("unknown format {}", bounded(other)))),
            };
            Ok(json!({"format": format, "body": body}))
        }
        "set_diff" => {
            let strs = |k: &str| -> Result<Vec<String>, OrganelleError> {
                let a = match input.get(k) {
                    None => return Err(err(format!("{k} missing"))),
                    Some(v) => v
                        .as_array()
                        .ok_or_else(|| err(format!("{k} must be an array, got {}", shape(v))))?,
                };
                if a.len() > 4096 {
                    return Err(err(format!("{k} capped at 4096")));
                }
                // Non-string elements were silently dropped, corrupting
                // the diff; reject them (wave28).
                // Wave92: padded/invisible/control elements minted
                // lookalike identities; no total budget (4096 x 4096).
                let mut total = 0usize;
                a.iter()
                    .map(|v| {
                        let s = v.as_str().filter(|s| {
                            !s.is_empty()
                                && s.len() <= 4096
                                && s.trim() == *s
                                && !s.chars().any(|c| {
                                    c.is_control() || crate::docforge::is_identity_format_char(c)
                                })
                        });
                        match s {
                            Some(s) => {
                                total += s.len();
                                if total > 1_048_576 {
                                    return Err(err(format!("{k} total capped at 1MiB")));
                                }
                                Ok(s.to_string())
                            }
                            None => Err(err(format!(
                                "{k} elements must be canonical strings <=4096 bytes, got {}",
                                shape(v)
                            ))),
                        }
                    })
                    .collect()
            };
            let (added, removed) = crate::deterministic_set_diff(&strs("before")?, &strs("after")?);
            Ok(json!({"added": added, "removed": removed}))
        }
        _ => Err(OrganelleError::not_found(format!(
            "unknown op {}",
            bounded(op)
        ))),
    }
}

fn contract(op: &str, description: &str) -> Contract {
    // Wave58: schemas were bare {"type":"object"} — no required fields,
    // no properties, unknown fields accepted at the host gate.
    // Wave126: schema bounds match handler caps (host gate admitted
    // what the handler then rejected).
    let md = json!({"type": "string", "maxLength": 1048576});
    let title = json!({"type": "string", "minLength": 1, "maxLength": 4096});
    let (required, properties): (Vec<&str>, Value) = match op {
        "compile_manual" => (
            vec!["markdown"],
            json!({"markdown": md, "title": title, "version": title}),
        ),
        "lookup" => (
            vec!["markdown", "id"],
            json!({"markdown": md, "title": title, "version": title, "id": {"type": "string", "minLength": 1, "maxLength": 64, "pattern": "^[1-9][0-9]*(\\.[1-9][0-9]*)*$"}}),
        ),
        "search" => (
            vec!["markdown", "query"],
            json!({"markdown": md, "title": title, "version": title, "query": {"type": "string", "minLength": 1, "maxLength": 4096}}),
        ),
        "render" => (
            vec!["markdown"],
            json!({"markdown": md, "title": title, "version": title, "format": {"type": "string", "enum": ["llms_txt", "machine_graph_json", "human_html"]}}),
        ),
        _ => (
            vec!["before", "after"],
            json!({"before": {"type": "array", "maxItems": 4096, "items": {"type": "string", "minLength": 1, "maxLength": 4096}}, "after": {"type": "array", "maxItems": 4096, "items": {"type": "string", "minLength": 1, "maxLength": 4096}}}),
        ),
    };
    Contract {
        op: op.to_string(),
        description: description.to_string(),
        input_schema: json!({
            "type": "object",
            "required": required,
            "additionalProperties": false,
            "properties": properties,
        }),
        mutation_class: Some(MutationClass::ReadOnly),
        required_capability: None,
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "luci2ota-layer4".to_string(),
        codon: "l4".to_string(),
        version: "0.1.0".to_string(),
        description: "luci2ota layer4 DocForge dual-recall manual compilation/lookup/search/render + set diff (registry row 194); strict invisible/missing-null-mistyped handling".to_string(),
        contracts: vec![
            contract("compile_manual", "compile numbered markdown to dual-recall manual summary; strict invisible/missing-null-mistyped handling"),
            contract("lookup", "lookup one section by numbered id; strict invisible/missing-null-mistyped handling"),
            contract("search", "search sections by query; strict invisible/missing-null-mistyped handling"),
            contract("render", "render llms_txt / machine_graph_json / human_html; strict invisible/missing-null-mistyped handling"),
            contract("set_diff", "deterministic added/removed set diff; strict invisible/missing-null-mistyped handling"),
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
    const MD: &str =
        "# 1 Overview\nSystem captures evidence. See → 1.1.\n\n## 1.1 Quickstart\nRun init.\n";
    #[test]
    fn manifest_validates() {
        assert!(organelle_manifest::validate_manifest_json(
            &serde_json::to_value(manifest()).unwrap()
        )
        .is_ok());
    }
    #[test]
    fn compile_search_render_and_fail_closed() {
        let m = handle_op("compile_manual", &json!({"title": "T", "markdown": MD})).unwrap();
        assert_eq!(m["sections"].as_array().unwrap().len(), 2);
        let s = handle_op("search", &json!({"markdown": MD, "query": "quickstart"})).unwrap();
        assert_eq!(s["hits"][0]["id"], "1.1");
        let r = handle_op("render", &json!({"markdown": MD, "format": "llms_txt"})).unwrap();
        assert!(r["body"].as_str().unwrap().contains("machine-recall"));
        assert!(handle_op("compile_manual", &json!({"markdown": "no sections"})).is_err());
        assert!(handle_op("nope", &json!({})).is_err());
    }
}
