//! ref-workshare (codon `wa`) — exact port of
//! remote-migrations/diogenes/ALGOS/workshare_allocator.py
//! (batch6 lane S). ReadOnly, Proven.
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

/// Wave137: extended invisible set (variation selectors incl.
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
/// Wave137: name the actual JSON shape; non-object inputs and
/// mistyped fields were masked behind a generic "required".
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
/// Wave137: missing vs null vs mistyped are distinct error classes.
#[allow(dead_code)]
fn field<'a>(input: &'a Value, key: &str) -> Result<&'a Value, OrganelleError> {
    input
        .get(key)
        .ok_or_else(|| err(format!("{key}: missing required field")))
}
#[allow(dead_code)]
/// Wave102: canonical identity (<=4096 chars, no control/invisible/bidi).
fn canonical(s: &str) -> bool {
    !s.trim().is_empty()
        && s.trim() == s
        && s.chars().count() <= 4096
        && !s.chars().any(|c| c.is_control() || is_invisible(c))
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
    // Wave137: missing vs null vs mistyped distinct; integers beyond
    // 2^53 in magnitude would round silently through as_f64.
    let v = field(input, key)?;
    if v.as_u64().is_some_and(|u| u > (1u64 << 53))
        || v.as_i64().is_some_and(|i| i.unsigned_abs() > (1u64 << 53))
    {
        return Err(err(format!("{key}: integer beyond exact f64 range (2^53)")));
    }
    v.as_f64()
        .filter(|f| f.is_finite())
        .ok_or_else(|| err(format!("{key}: expected finite number, got {}", shape(v))))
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
fn matrix(v: &Value) -> Result<Vec<Vec<f64>>, OrganelleError> {
    v.as_array()
        .ok_or_else(|| err("matrix (array of number arrays) required"))?
        .iter()
        .map(f64_list)
        .collect()
}
#[allow(dead_code)]
fn str_list(v: &Value, name: &str) -> Result<Vec<String>, OrganelleError> {
    // Wave137: element index+type; "string array" wording preserved.
    v.as_array()
        .ok_or_else(|| err(format!("{name}: string array required, got {}", shape(v))))?
        .iter()
        .enumerate()
        .map(|(i, x)| {
            x.as_str().map(String::from).ok_or_else(|| {
                err(format!(
                    "{name}[{i}]: string array element must be string, got {}",
                    shape(x)
                ))
            })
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

fn py_round(x: f64, ndigits: i32) -> f64 {
    // CPython round(): round-half-even on the exact binary value.
    // x * 10^ndigits overflows to inf for huge x (JSON null downstream);
    // at that magnitude 6-decimal rounding is the identity.
    if !x.is_finite() || x.abs() > 1e290 {
        return x;
    }
    let p = 10f64.powi(ndigits);
    (x * p).round_ties_even() / p
}

fn pct(v: f64) -> f64 {
    py_round(v, 6)
}

fn check_fields(input: &Value, allowed: &[&str]) -> Result<(), OrganelleError> {
    let obj = input
        .as_object()
        .ok_or_else(|| err(format!("object input required, got {}", shape(input))))?;
    for k in obj.keys() {
        if !allowed.contains(&k.as_str()) {
            return Err(err(format!("unknown field {}", echo(k))));
        }
    }
    Ok(())
}
fn cap_len(len: usize, what: &str) -> Result<(), OrganelleError> {
    if len > 100_000 {
        return Err(err(format!("{what} exceeds 100000 cap")));
    }
    Ok(())
}
fn allocate(input: &Value) -> Result<Value, OrganelleError> {
    // Optionals first: mistyped target/groups (and the groups cap) must
    // not be masked by a missing total_units; cap before cloning groups.
    let target = num_or(input, "deterministic_target_pct", 90.0)?;
    if let Some(g) = input.get("groups") {
        cap_len(g.as_array().map(|a| a.len()).unwrap_or(0), "groups")?;
    }
    // Wave102: total group-text budget on borrowed names before
    // cloning into lanes/jzloads/output.
    if let Some(g) = input.get("groups").and_then(|g| g.as_array()) {
        let total: usize = g
            .iter()
            .map(|x| x.as_str().map(|s| s.len()).unwrap_or(0))
            .sum();
        if total > 10_000_000 {
            return Err(err("groups total text exceeds 10000000 budget"));
        }
    }
    let groups: Vec<String> = if input.get("groups").is_some() {
        str_list(&input["groups"], "groups")?
    } else {
        ["codex", "groq", "cohere", "local_models"]
            .iter()
            .map(|s| s.to_string())
            .collect()
    };
    let total = num(input, "total_units")?;
    if total <= 0.0 {
        return Err(err("total_units must be positive"));
    }
    if !(0.0..=100.0).contains(&target) {
        return Err(err("deterministic_target_pct must be between 0 and 100"));
    }
    if groups.is_empty() {
        return Err(err("groups required"));
    }
    cap_len(groups.len(), "groups")?;
    if groups.iter().any(|g| g.trim().is_empty()) {
        return Err(err("group names must be non-empty"));
    }
    // Padded names are distinct identities beside the trimmed name;
    // colon names make model_group:<name> edges ambiguous.
    // Wave102: invisible/bidi lookalikes were distinct lanes too.
    if groups.iter().any(|g| !canonical(g) || g.contains(':')) {
        return Err(err(
            "group names must be unpadded, colon-free and within 4096 cap",
        ));
    }
    {
        let mut sorted = groups.clone();
        sorted.sort();
        // Duplicates collapsed in savings' per-group map (silent loss).
        if sorted.windows(2).any(|w| w[0] == w[1]) {
            return Err(err("group names must be unique"));
        }
    }
    // total * target overflows for huge total at target=100.
    let det = total * (target / 100.0);
    let llm = total - det;
    let per_group = llm / groups.len() as f64;
    let lanes: Vec<Value> = groups
        .iter()
        .map(|g| {
            serde_json::json!({
        "group": g, "llm_units": pct(per_group),
        "llm_share_pct": pct(100.0 / groups.len() as f64),
        "proof_required": true })
        })
        .collect();
    let mut jz = vec![
        serde_json::json!({"kind": "OBJECT",
            "id": "project2501_workshare_policy", "type": "workshare_policy",
            "deterministic_target_pct": pct(target),
            "llm_residual_pct": pct(100.0 - target)}),
        serde_json::json!({"kind": "EVENT",
            "id": "project2501_workshare_allocation",
            "type": "allocation_computed", "total_units": pct(total),
            "deterministic_units": pct(det), "llm_units": pct(llm)}),
    ];
    for lane in &lanes {
        jz.push(serde_json::json!({"kind": "EDGE",
            "from": "project2501_workshare_policy",
            "to": format!("model_group:{}", lane["group"].as_str().unwrap()),
            "type": "ASSIGNS_LLM_RESIDUAL_QUARTER",
            "llm_units": lane["llm_units"],
            "llm_share_pct": lane["llm_share_pct"]}));
    }
    Ok(serde_json::json!({
        "schema": "lucidota.project2501.workshare_allocation.v1",
        "total_units": pct(total), "deterministic_target_pct": pct(target),
        "deterministic_units": pct(det), "llm_units": pct(llm),
        "lanes": lanes, "jzloads": jz }))
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "allocate" => {
            check_fields(
                input,
                &["total_units", "deterministic_target_pct", "groups"],
            )?;
            allocate(input)
        }
        "savings" => {
            check_fields(
                input,
                &["total_units", "deterministic_target_pct", "groups"],
            )?;
            // allocate() validates optionals before total_units and
            // honours custom groups (previously silently ignored here).
            let plan = allocate(input)?;
            let total = num(input, "total_units")?;
            let planned = plan["llm_units"].as_f64().unwrap();
            let mut per = serde_json::Map::new();
            for lane in plan["lanes"].as_array().unwrap() {
                per.insert(
                    lane["group"].as_str().unwrap().into(),
                    lane["llm_units"].clone(),
                );
            }
            Ok(serde_json::json!({
                "schema": "lucidota.project2501.token_savings.v1",
                "baseline_llm_units": pct(total),
                "planned_llm_units": planned,
                "deterministic_units": plan["deterministic_units"],
                "token_savings_pct": pct((total - planned) / total * 100.0),
                "per_group_llm_units": Value::Object(per) }))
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
        name: "workshare".to_string(),
        codon: "wa".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference workshare allocator organelle (ALGOS workshare_allocator.py port)"
            .to_string(),
        contracts: vec![
            Contract {
                op: "allocate".to_string(),
                description: "Deterministic/LLM workshare allocation".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"total_units":{"type":"number","minimum":0,"description":"positive, exclusive of 0; integers beyond 2^53 rejected (handler-enforced)"},"deterministic_target_pct":{"type":"number","minimum":0,"maximum":100,"default":90.0},"groups":{"type":"array","maxItems":100000,"description":"canonical colon-free unique group names, total text at most 10000000 bytes; absent defaults to codex/groq/cohere/local_models (handler-enforced)","items":{"type":"string","minLength":1,"maxLength":4096}}},"required":["total_units"]}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "savings".to_string(),
                description: "Token savings summary".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"total_units":{"type":"number","minimum":0,"description":"positive, exclusive of 0; integers beyond 2^53 rejected (handler-enforced)"},"deterministic_target_pct":{"type":"number","minimum":0,"maximum":100,"default":90.0},"groups":{"type":"array","maxItems":100000,"description":"canonical colon-free unique group names, total text at most 10000000 bytes; absent defaults to codex/groq/cohere/local_models (handler-enforced)","items":{"type":"string","minLength":1,"maxLength":4096}}},"required":["total_units"]}),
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
