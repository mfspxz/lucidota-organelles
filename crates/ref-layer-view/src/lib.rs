//! ref-layer-view (codon `lv`) — port of pattern-analysis-10x/waves/w5/crate/src/derive.rs (A41) (batch10 lane AB). ReadOnly, Proven.
use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
use organelle_manifest::{
    Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
    MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
};
use serde_json::Value;
use std::sync::Arc;

#[allow(dead_code)]
fn err(msg: impl Into<String>) -> OrganelleError {
    OrganelleError::new("rejected", msg)
}

/// Wave141: extended invisible set (variation selectors incl.
/// supplement, tag chars, Hangul fillers, grapheme joiner, braille
/// blank, ...) — the earlier set leaked these through error echoes
/// and identity checks; truncation is now marked with U+2026.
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
/// Wave141: name the actual JSON shape; missing vs null vs mistyped
/// were masked behind a generic "required".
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
fn field<'a>(input: &'a Value, key: &str) -> Result<&'a Value, OrganelleError> {
    input
        .get(key)
        .ok_or_else(|| err(format!("{key}: missing required field")))
}
/// Wave104: canonical identity (<=4096 chars, no control/invisible/bidi).
fn canonical(s: &str) -> bool {
    !s.trim().is_empty()
        && s.trim() == s
        && s.chars().count() <= 4096
        && !s.chars().any(|c| c.is_control() || is_invisible(c))
}

fn check_fields(input: &Value, allowed: &[&str]) -> Result<(), OrganelleError> {
    let obj = input
        .as_object()
        .ok_or_else(|| err(format!("object input required, got {}", shape(input))))?;
    for k in obj.keys() {
        if !allowed.contains(&k.as_str()) {
            // Bounded message: never echo an unbounded field name.
            return Err(err(format!("unknown field {}", echo(k))));
        }
    }
    Ok(())
}
fn ident(s: &str) -> bool {
    // Wave104: canonical identity; invisible/bidi lookalikes
    // were distinct keys/ids/predicates beside the plain form.
    canonical(s)
}
#[allow(dead_code)]
fn f64_list(v: &Value) -> Result<Vec<f64>, OrganelleError> {
    v.as_array()
        .ok_or_else(|| err("number array required"))?
        .iter()
        .map(|x| {
            x.as_f64()
                .filter(|f| f.is_finite())
                .ok_or_else(|| err("finite numbers required"))
        })
        .collect()
}
#[allow(dead_code)]
fn num(input: &Value, key: &str) -> Result<f64, OrganelleError> {
    input[key]
        .as_f64()
        .filter(|f| f.is_finite())
        .ok_or_else(|| err(format!("{key} required (finite number)")))
}
#[allow(dead_code)]
fn num_or(input: &Value, key: &str, default: f64) -> Result<f64, OrganelleError> {
    if input.get(key).is_none() {
        Ok(default)
    } else {
        num(input, key)
    }
}
#[allow(dead_code)]
fn point(v: &Value) -> Result<(f64, f64), OrganelleError> {
    let a = f64_list(v)?;
    if a.len() != 2 {
        return Err(err("point must be [x, y]"));
    }
    Ok((a[0], a[1]))
}

#[allow(dead_code)]
fn str_list(v: &Value) -> Result<Vec<String>, OrganelleError> {
    v.as_array()
        .ok_or_else(|| err("string array required"))?
        .iter()
        .map(|x| {
            x.as_str()
                .map(String::from)
                .ok_or_else(|| err("string array required"))
        })
        .collect()
}
#[allow(dead_code)]
fn text_of(input: &Value, key: &str) -> Result<String, OrganelleError> {
    let v = field(input, key)?;
    v.as_str()
        .map(String::from)
        .ok_or_else(|| err(format!("{key}: expected string, got {}", shape(v))))
}
#[allow(dead_code)]
fn sha256_hex(b: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(b)
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect()
}

fn parse_month(s: &str) -> Result<(i32, u32), OrganelleError> {
    let b = s.as_bytes();
    if b.len() != 7
        || b[4] != b'-'
        || !b[0..4].iter().all(|c| c.is_ascii_digit())
        || !b[5..7].iter().all(|c| c.is_ascii_digit())
    {
        return Err(err("month YYYY-MM"));
    }
    let year: i32 = s[0..4].parse().map_err(|_| err("month YYYY-MM"))?;
    let month: u32 = s[5..7].parse().map_err(|_| err("month YYYY-MM"))?;
    if !(1..=12).contains(&month) {
        return Err(err("month YYYY-MM"));
    }
    Ok((year, month))
}

pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "canonical_id" => {
            check_fields(input, &["pairs"])?;
            let mut pairs: Vec<(String, String)> = Vec::new();
            let mut payload_chars = 0usize;
            let mut seen = std::collections::HashSet::new();
            let pairs_v = field(input, "pairs")?;
            let pair_list = pairs_v
                .as_array()
                .ok_or_else(|| err(format!("pairs: expected array, got {}", shape(pairs_v))))?;
            if pair_list.len() > 100_000 {
                return Err(err("pairs exceeds 100000"));
            }
            for (pi, p) in pair_list.iter().enumerate() {
                let a = p.as_array().ok_or_else(|| {
                    err(format!(
                        "pairs[{pi}]: expected [k,v] array, got {}",
                        shape(p)
                    ))
                })?;
                if a.len() != 2 {
                    return Err(err(format!("pairs[{pi}]: [k,v] pair required")));
                }
                let k = a[0].as_str().ok_or_else(|| {
                    err(format!(
                        "pairs[{pi}][0]: expected string, got {}",
                        shape(&a[0])
                    ))
                })?;
                if !ident(k) {
                    return Err(err(format!(
                        "pairs[{pi}][0] must be canonical pair keys identity"
                    )));
                }
                let v = a[1].as_str().ok_or_else(|| {
                    err(format!(
                        "pairs[{pi}][1]: expected string, got {}",
                        shape(&a[1])
                    ))
                })?;
                if v.chars().count() > 4096 {
                    return Err(err("canonical value exceeds 4096 chars"));
                }
                payload_chars += k.chars().count() + v.chars().count();
                if payload_chars > 1_000_000 {
                    return Err(err("canonical payload exceeds 1000000 char cap"));
                }
                if !seen.insert(k.to_string()) {
                    return Err(err("duplicate canonical key"));
                }
                pairs.push((k.into(), v.into()));
            }
            // Wave104: canonical JSON key order is UTF-16
            // code-unit order (RFC 8785), not byte order.
            pairs.sort_by(|a, b| {
                a.0.encode_utf16()
                    .cmp(b.0.encode_utf16())
                    .then_with(|| a.1.cmp(&b.1))
            });
            let mut s = String::from("{");
            for (i, (k, v)) in pairs.iter().enumerate() {
                if i > 0 {
                    s.push(',');
                }
                s.push_str(&serde_json::to_string(k).unwrap());
                s.push(':');
                s.push_str(&serde_json::to_string(v).unwrap());
            }
            s.push('}');
            Ok(serde_json::json!({"id":sha256_hex(s.as_bytes()),"canonical":s}))
        }
        "month_to_quarter" => {
            check_fields(input, &["month"])?;
            let (year, month) = parse_month(&text_of(input, "month")?)?;
            let q = (month - 1) / 3 + 1;
            Ok(serde_json::json!({"quarter":format!("{year:04}-Q{q}")}))
        }
        "month_range" => {
            check_fields(input, &["min", "max"])?;
            let (mut y, mut m) = parse_month(&text_of(input, "min")?)?;
            let (ey, em) = parse_month(&text_of(input, "max")?)?;
            if (y, m) > (ey, em) {
                return Err(err("month_range min after max"));
            }
            let span = (ey - y) * 12 + em as i32 - m as i32 + 1;
            if span > 12000 {
                return Err(err("month_range exceeds 12000 months"));
            }
            let mut out = Vec::new();
            while (y, m) <= (ey, em) {
                out.push(format!("{y:04}-{m:02}"));
                m += 1;
                if m > 12 {
                    m = 1;
                    y += 1;
                }
            }
            Ok(serde_json::json!({"months":out}))
        }
        "derive_stats" => {
            check_fields(input, &["nodes", "edges"])?;
            let nodes_v = field(input, "nodes")?;
            let nodes = nodes_v
                .as_array()
                .ok_or_else(|| err(format!("nodes: expected array, got {}", shape(nodes_v))))?;
            let edges_v = field(input, "edges")?;
            let edges = edges_v
                .as_array()
                .ok_or_else(|| err(format!("edges: expected array, got {}", shape(edges_v))))?;
            if nodes.len() > 100_000 || edges.len() > 100_000 {
                return Err(err("nodes/edges exceeds 100000"));
            }
            let mut ids = std::collections::HashSet::new();
            let mut entity = 0usize;
            // Wave104: total identity-text budget on borrowed strings.
            let mut budget = 10_000_000usize;
            let mut spend = |n: usize| -> Result<(), OrganelleError> {
                budget = budget
                    .checked_sub(n)
                    .ok_or_else(|| err("total identity text exceeds 10000000 budget"))?;
                Ok(())
            };
            for (ni, n) in nodes.iter().enumerate() {
                if !n.is_object() {
                    return Err(err(format!(
                        "nodes[{ni}]: expected object, got {}",
                        shape(n)
                    )));
                }
                // Extra node fields pass through (caller graph data,
                // pinned wave42); only id/type are interpreted.
                let id_v = n
                    .get("id")
                    .ok_or_else(|| err(format!("nodes[{ni}].id: missing required field")))?;
                let id = id_v.as_str().ok_or_else(|| {
                    err(format!(
                        "nodes[{ni}].id: expected string, got {}",
                        shape(id_v)
                    ))
                })?;
                if !ident(id) {
                    return Err(err(format!(
                        "nodes[{ni}].id must be canonical node ids identity"
                    )));
                }
                spend(id.len())?;
                if !ids.insert(id.to_string()) {
                    return Err(err("duplicate node id"));
                }
                match n.get("type") {
                    None | Some(Value::Null) => {}
                    Some(Value::String(t)) => {
                        if !ident(t) {
                            return Err(err(format!(
                                "nodes[{ni}].type must be canonical identity"
                            )));
                        }
                        if t == "document" || t == "message" {
                            entity += 1;
                        }
                    }
                    Some(v) => {
                        return Err(err(format!(
                            "nodes[{ni}].type: expected string or null, got {}",
                            shape(v)
                        )))
                    }
                }
            }
            let mut ts = 0usize;
            let mut dang_s = 0usize;
            let mut dang_o = 0usize;
            let mut preds = std::collections::BTreeMap::new();
            for (ei, e) in edges.iter().enumerate() {
                if !e.is_object() {
                    return Err(err(format!(
                        "edges[{ei}]: expected object, got {}",
                        shape(e)
                    )));
                }
                // Extra edge fields pass through (pinned wave42).
                let subj_v = e
                    .get("subject")
                    .ok_or_else(|| err(format!("edges[{ei}].subject: missing required field")))?;
                let subject = subj_v.as_str().ok_or_else(|| {
                    err(format!(
                        "edges[{ei}].subject: expected string, got {}",
                        shape(subj_v)
                    ))
                })?;
                if !ident(subject) {
                    return Err(err(format!(
                        "edges[{ei}].subject must be canonical identity"
                    )));
                }
                let obj_v = e
                    .get("object")
                    .ok_or_else(|| err(format!("edges[{ei}].object: missing required field")))?;
                let object = obj_v.as_str().ok_or_else(|| {
                    err(format!(
                        "edges[{ei}].object: expected string, got {}",
                        shape(obj_v)
                    ))
                })?;
                if !ident(object) {
                    return Err(err(format!(
                        "edges[{ei}].object must be canonical identity"
                    )));
                }
                let pred_v = e
                    .get("predicate")
                    .ok_or_else(|| err(format!("edges[{ei}].predicate: missing required field")))?;
                let predicate = pred_v.as_str().ok_or_else(|| {
                    err(format!(
                        "edges[{ei}].predicate: expected string, got {}",
                        shape(pred_v)
                    ))
                })?;
                if !ident(predicate) {
                    return Err(err(format!(
                        "edges[{ei}].predicate must be canonical identity"
                    )));
                }
                spend(subject.len() + object.len() + predicate.len())?;
                match e.get("timestamp") {
                    None | Some(Value::Null) => {}
                    Some(Value::String(t)) if ident(t) => ts += 1,
                    Some(v) => {
                        return Err(err(format!(
                            "edges[{ei}].timestamp: expected canonical string or null, got {}",
                            shape(v)
                        )))
                    }
                }
                if !ids.contains(subject) {
                    dang_s += 1;
                }
                if !ids.contains(object) {
                    dang_o += 1;
                }
                *preds.entry(predicate.to_string()).or_insert(0usize) += 1;
            }
            Ok(
                serde_json::json!({"edges_total":edges.len(),"edges_with_timestamps":ts,
   "edges_uncovered":edges.len()-ts,"entity_nodes":entity,
   "dangling_subjects":dang_s,"dangling_objects":dang_o,"predicates":preds,
   "label":"views-not-layers; callgraph-implied only"}),
            )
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
        name: "layer-view".to_string(),
        codon: "lv".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference layer view derivation kernels (derive.rs A41 port)".to_string(),
        contracts: vec![
            Contract {
                op: "canonical_id".to_string(),
                description: "Canonical sorted-key JSON sha256 id".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["pairs"],"additionalProperties":false,"properties":{"pairs":{"description":"canonical pair keys; unique pair keys; 1000000 total pair text","type":"array","maxItems":100000,"items":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"string","maxLength":4096}}}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "month_to_quarter".to_string(),
                description: "YYYY-MM to YYYY-Qn".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["month"],"additionalProperties":false,"properties":{"month":{"description":"YYYY-MM with month 01-12","type":"string","minLength":7,"maxLength":7}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "month_range".to_string(),
                description: "Inclusive month range".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["min","max"],"additionalProperties":false,"properties":{"min":{"description":"YYYY-MM with month 01-12; month_range span at most 12000","type":"string","minLength":7,"maxLength":7},"max":{"description":"YYYY-MM with month 01-12; month_range span at most 12000","type":"string","minLength":7,"maxLength":7}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "derive_stats".to_string(),
                description: "Layer view counts from caller-supplied nodes/edges".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["nodes","edges"],"additionalProperties":false,"properties":{"nodes":{"description":"canonical node ids, unique; 10000000 total identity text","type":"array","maxItems":100000,"items":{"description":"extra node fields pass through","type":"object","properties":{"id":{"type":"string","minLength":1,"maxLength":4096},"type":{"description":"canonical identity; string or null","type":"string","minLength":1,"maxLength":4096}},"required":["id"]}},"edges":{"description":"canonical subject/object/predicate; 10000000 total identity text","type":"array","maxItems":100000,"items":{"description":"extra edge fields pass through","type":"object","properties":{"subject":{"type":"string","minLength":1,"maxLength":4096},"object":{"type":"string","minLength":1,"maxLength":4096},"predicate":{"type":"string","minLength":1,"maxLength":4096},"timestamp":{"description":"canonical identity; string or null","type":"string","minLength":1,"maxLength":4096}},"required":["subject","object","predicate"]}}}}),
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
    #[test]
    fn manifest_validates() {
        let m = serde_json::to_value(super::manifest()).unwrap();
        assert!(organelle_manifest::validate_manifest_json(&m).is_ok());
    }
}
