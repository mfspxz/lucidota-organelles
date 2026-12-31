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

/// Wave104: bounded/masked error echo.
fn echo(s: &str) -> String {
    s.chars().take(64).map(|c| {
        if c.is_control() || matches!(c, '\u{00ad}' | '\u{061c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2064}' | '\u{feff}') { '?' } else { c }
    }).collect()
}
/// Wave104: canonical identity (<=4096 chars, no control/invisible/bidi).
fn canonical(s: &str) -> bool {
    !s.trim().is_empty() && s.trim() == s && s.chars().count() <= 4096
        && !s.chars().any(|c| c.is_control() || matches!(c, '\u{00ad}' | '\u{061c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2064}' | '\u{feff}'))
}

fn check_fields(input: &Value, allowed: &[&str]) -> Result<(), OrganelleError> {
    let obj = input
        .as_object()
        .ok_or_else(|| err("object input required"))?;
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
    input[key]
        .as_str()
        .map(String::from)
        .ok_or_else(|| err(format!("{key} required (string)")))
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
            let pair_list = input["pairs"]
                .as_array()
                .ok_or_else(|| err("pairs array"))?;
            if pair_list.len() > 100_000 {
                return Err(err("pairs exceeds 100000"));
            }
            for p in pair_list {
                let a = p.as_array().ok_or_else(|| err("pair [k,v]"))?;
                if a.len() != 2 {
                    return Err(err("pair [k,v]"));
                }
                let k = a[0].as_str().ok_or_else(|| err("pair [k,v] strings"))?;
                if !ident(k) {
                    return Err(err("canonical key must be non-blank unpadded"));
                }
                let v = a[1].as_str().ok_or_else(|| err("pair [k,v] strings"))?;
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
            let nodes = input["nodes"]
                .as_array()
                .ok_or_else(|| err("nodes array"))?;
            let edges = input["edges"]
                .as_array()
                .ok_or_else(|| err("edges array"))?;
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
            for n in nodes {
                if !n.is_object() {
                    return Err(err("node object required"));
                }
                let id = n["id"]
                    .as_str()
                    .filter(|s| ident(s))
                    .ok_or_else(|| err("node id required (string)"))?;
                spend(id.len())?;
                if !ids.insert(id.to_string()) {
                    return Err(err("duplicate node id"));
                }
                match n.get("type") {
                    None | Some(Value::Null) => {}
                    Some(Value::String(t)) => {
                        if !ident(t) {
                            return Err(err("node type must be non-blank unpadded"));
                        }
                        if t == "document" || t == "message" {
                            entity += 1;
                        }
                    }
                    Some(_) => return Err(err("node type must be a string")),
                }
            }
            let mut ts = 0usize;
            let mut dang_s = 0usize;
            let mut dang_o = 0usize;
            let mut preds = std::collections::BTreeMap::new();
            for e in edges {
                if !e.is_object() {
                    return Err(err("edge object required"));
                }
                let subject = e["subject"]
                    .as_str()
                    .filter(|s| ident(s))
                    .ok_or_else(|| err("edge subject required (string)"))?;
                let object = e["object"]
                    .as_str()
                    .filter(|s| ident(s))
                    .ok_or_else(|| err("edge object required (string)"))?;
                let predicate = e["predicate"]
                    .as_str()
                    .filter(|s| ident(s))
                    .ok_or_else(|| err("edge predicate required (string)"))?;
                spend(subject.len() + object.len() + predicate.len())?;
                match e.get("timestamp") {
                    None | Some(Value::Null) => {}
                    Some(Value::String(t)) if ident(t) => ts += 1,
                    Some(_) => {
                        return Err(err("edge timestamp must be a non-blank unpadded string"))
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
                input_schema: serde_json::json!({"type":"object","required":["pairs"],"additionalProperties":false,"properties":{"pairs":{"type":"array","maxItems":100000,"items":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"string","maxLength":4096}}}}}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "month_to_quarter".to_string(),
                description: "YYYY-MM to YYYY-Qn".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["month"],"additionalProperties":false,"properties":{"month":{"type":"string","minLength":7,"maxLength":7}}}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "month_range".to_string(),
                description: "Inclusive month range".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["min","max"],"additionalProperties":false,"properties":{"min":{"type":"string","minLength":7,"maxLength":7},"max":{"type":"string","minLength":7,"maxLength":7}}}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "derive_stats".to_string(),
                description: "Layer view counts from caller-supplied nodes/edges".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["nodes","edges"],"additionalProperties":false,"properties":{"nodes":{"type":"array","maxItems":100000,"items":{"type":"object","properties":{"id":{"type":"string","minLength":1,"maxLength":4096},"type":{"type":"string","minLength":1,"maxLength":4096}},"required":["id"]}},"edges":{"type":"array","maxItems":100000,"items":{"type":"object","properties":{"subject":{"type":"string","minLength":1,"maxLength":4096},"object":{"type":"string","minLength":1,"maxLength":4096},"predicate":{"type":"string","minLength":1,"maxLength":4096},"timestamp":{"type":"string","minLength":1,"maxLength":4096}},"required":["subject","object","predicate"]}}}}),
                mutation_class: None,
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
