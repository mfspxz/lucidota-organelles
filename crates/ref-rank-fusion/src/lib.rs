//! ref-rank-fusion (codon `rf`) — inventory A16 RRF (k=60) + A17 dedup-aware
//! ranking. Ported verbatim-logic from pattern-analysis-10x/waves/w2/rust/src/
//! rank.rs:16-58 (`rrf_fuse`, `dedup_ranking`). ReadOnly, Proven.
use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
use organelle_manifest::{
    Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
    MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
};
use serde_json::Value;
use std::sync::Arc;

fn err(msg: impl Into<String>) -> OrganelleError {
    OrganelleError::new("rejected", msg)
}

/// Wave155: extended invisible set (variation selectors incl.
/// supplement, tag chars, Hangul fillers, grapheme joiner, braille
/// blank, ...) leaked through error echoes / identity checks;
/// truncation is marked with U+2026.
fn invisible(c: char) -> bool {
    c.is_control()
        || matches!(c,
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
        .map(|c| if invisible(c) { '?' } else { c })
        .collect();
    if s.chars().count() > 64 {
        out.push('\u{2026}');
    }
    out
}
/// Wave155: name the actual JSON shape; missing vs null vs mistyped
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
fn check_fields(input: &Value, allowed: &[&str]) -> Result<(), OrganelleError> {
    let obj = input
        .as_object()
        .ok_or_else(|| err(format!("input must be an object, got {}", shape(input))))?;
    for k in obj.keys() {
        if !allowed.contains(&k.as_str()) {
            return Err(err(format!("unknown field {}", echo(k))));
        }
    }
    Ok(())
}

fn valid_id(s: &str) -> bool {
    // wave86: internal control characters were accepted in identities.
    !s.is_empty() && s.trim() == s && s.chars().count() <= 4096 && !s.chars().any(invisible)
}

/// Total identity-char budget per list/groups (wave86: per-id cap alone
/// allowed 1M entries x 4096 chars).
const TOTAL_ID_CHARS: usize = 1_000_000;

use std::collections::{HashMap, HashSet};
pub fn rrf_fuse(lists: &[Vec<String>], k: f64) -> Vec<(String, f64)> {
    // direct-API guard: non-finite/negative k would yield inf/NaN scores;
    // fall back to the documented default k=60 (handle_op rejects instead)
    let k = if k.is_finite() && k >= 0.0 { k } else { 60.0 };
    let mut scores: HashMap<String, f64> = HashMap::new();
    let mut order: Vec<String> = Vec::new();
    for list in lists {
        // Wave120: a duplicate id within one list keeps only its first
        // rank (handle_op rejects duplicates; the direct API double-counted).
        let mut seen_in_list: HashSet<&str> = HashSet::new();
        for (i, id) in list.iter().enumerate() {
            if !seen_in_list.insert(id.as_str()) {
                continue;
            }
            let e = scores.entry(id.clone()).or_insert_with(|| {
                order.push(id.clone());
                0.0
            });
            *e += 1.0 / (k + (i + 1) as f64);
        }
    }
    let mut fused: Vec<(String, f64)> = order
        .into_iter()
        .map(|id| {
            let s = scores[&id];
            (id, s)
        })
        .collect();
    fused.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    fused
}
pub fn dedup_ranking<F>(ranking: &[String], group_of: F) -> Vec<String>
where
    F: Fn(&str) -> String,
{
    let mut seen: HashSet<String> = HashSet::new();
    let mut out = Vec::new();
    for id in ranking {
        if seen.insert(group_of(id)) {
            out.push(id.clone());
        }
    }
    out
}
fn str_list(v: &Value, label: &str) -> Result<Vec<String>, OrganelleError> {
    let arr = v
        .as_array()
        .ok_or_else(|| err(format!("{label} must be an array, got {}", shape(v))))?;
    if arr.len() > 100_000 {
        return Err(err("list too long (max 100000)"));
    }
    // Borrowed total-char scan before cloning any string.
    let mut total = 0usize;
    for (i, x) in arr.iter().enumerate() {
        let s = x.as_str().filter(|s| valid_id(s)).ok_or_else(|| {
            err(format!(
                "{label}[{i}] must be a non-empty unpadded string, no invisible/control (max 4096 chars), got {}",
                shape(x)
            ))
        })?;
        total += s.chars().count();
        if total > TOTAL_ID_CHARS {
            return Err(err("identity chars over total budget (max 1000000)"));
        }
    }
    Ok(arr
        .iter()
        .map(|x| x.as_str().unwrap_or_default().to_string())
        .collect())
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "rrf" => {
            check_fields(input, &["lists", "k"])?;
            // k validated first (wave86: mistyped k was masked by bad lists
            // and only checked after cloning them; integer k beyond 2^53
            // was silently rounded through as_f64).
            let k = match input.get("k") {
                None => 60.0,
                Some(v) => {
                    if let Some(i) = v.as_i64() {
                        if i.unsigned_abs() > (1u64 << 53) {
                            return Err(err("k integer magnitude beyond 2^53"));
                        }
                    } else if let Some(u) = v.as_u64() {
                        if u > (1u64 << 53) {
                            return Err(err("k integer magnitude beyond 2^53"));
                        }
                    }
                    v.as_f64()
                        .ok_or_else(|| err(format!("k must be a number, got {}", shape(v))))?
                }
            };
            if !k.is_finite() || k < 0.0 || (k == 0.0 && k.is_sign_negative()) {
                return Err(err("k must be finite >= 0"));
            }
            // Wave155: float k beyond the schema maximum 2^53 was
            // accepted (only integer k was magnitude-checked).
            if k > 9007199254740992.0 {
                return Err(err("k must be <= 9007199254740992 (2^53)"));
            }
            let lists_v = field(input, "lists")?;
            let raw_lists = lists_v
                .as_array()
                .ok_or_else(|| err(format!("lists must be an array, got {}", shape(lists_v))))?;
            if raw_lists.len() > 10_000 {
                return Err(err("too many lists (max 10000)"));
            }
            // cumulative cap checked on raw lengths before allocating strings
            if raw_lists
                .iter()
                .map(|l| l.as_array().map_or(0, |a| a.len()))
                .sum::<usize>()
                > 1_000_000
            {
                return Err(err("too many entries (max 1000000)"));
            }
            let lists: Vec<Vec<String>> = raw_lists
                .iter()
                .enumerate()
                .map(|(i, l)| str_list(l, &format!("lists[{i}]")))
                .collect::<Result<_, _>>()?;
            if lists
                .iter()
                .flat_map(|l| l.iter())
                .map(|s| s.chars().count())
                .sum::<usize>()
                > TOTAL_ID_CHARS
            {
                return Err(err("identity chars over total budget (max 1000000)"));
            }
            for list in &lists {
                let mut seen: HashSet<&str> = HashSet::new();
                if list.iter().any(|id| !seen.insert(id.as_str())) {
                    return Err(err("duplicate id within one list"));
                }
            }
            Ok(serde_json::json!({"fused": rrf_fuse(&lists, k).iter()
                .map(|(id, s)| serde_json::json!({"id": id, "score": s})).collect::<Vec<_>>()}))
        }
        "dedup" => {
            check_fields(input, &["ranking", "groups"])?;
            let ranking = str_list(field(input, "ranking")?, "ranking")?;
            let groups_v = field(input, "groups")?;
            let groups = groups_v
                .as_object()
                .ok_or_else(|| err(format!("groups must be an object, got {}", shape(groups_v))))?;
            if groups.len() > 100_000
                || groups
                    .iter()
                    .map(|(id, g)| id.chars().count() + g.as_str().map_or(0, |s| s.chars().count()))
                    .sum::<usize>()
                    > TOTAL_ID_CHARS
            {
                return Err(err(
                    "groups must map unpadded id->unpadded group string, no invisible/control (max 100000, total chars max 1000000)",
                ));
            }
            for (id, g) in groups {
                if !valid_id(id) {
                    return Err(err(
                        "groups keys must be non-empty unpadded strings, no invisible/control",
                    ));
                }
                match g.as_str() {
                    Some(s) if valid_id(s) => {}
                    Some(_) => return Err(err(
                        "groups values must be non-empty unpadded strings, no invisible/control",
                    )),
                    None => {
                        return Err(err(format!(
                            "groups value must be a string, got {}",
                            shape(g)
                        )))
                    }
                }
            }
            // Wave155: a group label collided with an ungrouped id of
            // the same name (a->group "b" evicted ungrouped b); group
            // labels and ungrouped ids are distinct namespaces.
            let mut seen: HashSet<(bool, &str)> = HashSet::new();
            let mut out: Vec<String> = Vec::new();
            for id in &ranking {
                let key = match groups.get(id).and_then(|g| g.as_str()) {
                    Some(g) => (true, g),
                    None => (false, id.as_str()),
                };
                if seen.insert(key) {
                    out.push(id.clone());
                }
            }
            Ok(serde_json::json!({"ranking": out}))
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
        name: "rank-fusion".to_string(),
        codon: "rf".to_string(),
        version: "1.0.0".to_string(),
        description:
            "Reference rank fusion organelle: RRF + dedup-aware ranking (inventory A16/A17); group labels are a distinct namespace from ungrouped ids; k <= 2^53; identities no invisible/control; missing/null/mistyped fields distinct"
                .to_string(),
        contracts: vec![
            Contract {
                op: "rrf".to_string(),
                description: "reciprocal rank fusion k=60 default".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["lists"],"properties":{"lists":{"type":"array","maxItems":10000,"items":{"type":"array","maxItems":100000,"items":{"type":"string","minLength":1,"maxLength":4096}}},"k":{"type":"number","minimum":0,"maximum":9007199254740992u64}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "dedup".to_string(),
                description: "collapse ranking to one per group, best rank kept".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["ranking","groups"],"properties":{"ranking":{"type":"array","maxItems":100000,"items":{"type":"string","minLength":1,"maxLength":4096}},"groups":{"type":"object","additionalProperties":{"type":"string","minLength":1,"maxLength":4096}}}}),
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
    use super::*;
    #[test]
    fn known() {
        let f = rrf_fuse(
            &[vec!["x".into(), "y".into()], vec!["y".into(), "z".into()]],
            60.0,
        );
        assert_eq!(f[0].0, "y");
        assert_eq!(f[1].0, "x");
        assert_eq!(f[2].0, "z");
        let d = dedup_ranking(
            &["a1".into(), "b1".into(), "a2".into(), "c1".into()],
            |id| id[..1].to_string(),
        );
        assert_eq!(d, vec!["a1", "b1", "c1"]);
    }

    #[test]
    fn manifest_validates() {
        let m = serde_json::to_value(manifest()).unwrap();
        assert!(organelle_manifest::validate_manifest_json(&m).is_ok());
    }
}
