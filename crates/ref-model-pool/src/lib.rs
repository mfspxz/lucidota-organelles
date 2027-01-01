//! ref-model-pool (codon `mp`) — exact port of
//! remote-migrations/diogenes/ALGOS/model_pool.py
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

/// Wave138: extended invisible set (variation selectors incl.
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
/// Wave138: name the actual JSON shape; non-object inputs and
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
/// Wave138: missing vs null vs mistyped are distinct error classes.
#[allow(dead_code)]
fn field<'a>(input: &'a Value, key: &str) -> Result<&'a Value, OrganelleError> {
    input
        .get(key)
        .ok_or_else(|| err(format!("{key}: missing required field")))
}
#[allow(dead_code)]
/// Wave103: canonical identity (<=4096 chars, no control/invisible/bidi).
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
    // Wave138: missing vs null vs mistyped distinct; integers beyond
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

#[derive(Clone)]
struct Tier {
    name: String,
    ram_mb: i64,
    tier: String,
}
fn builtin(name: &str) -> Option<Tier> {
    let t = |n: &str, r: i64, t: &str| Tier {
        name: n.into(),
        ram_mb: r,
        tier: t.into(),
    };
    match name {
        "qwen-0.5b" => Some(t("qwen-0.5b", 512, "T1")),
        "reasoning-t2" => Some(t("reasoning-t2", 3000, "T2")),
        "tool-t2" => Some(t("tool-t2", 2600, "T2")),
        "qwen-7b" => Some(t("qwen-7b", 7000, "T3")),
        _ => None,
    }
}
fn tier_json(t: &Tier) -> Value {
    serde_json::json!({"name": t.name, "ram_mb": t.ram_mb, "tier": t.tier})
}
/// Wave138: element context + missing/null/mistyped distinct.
fn parse_tier_ctx(v: &Value, ctx: &str) -> Result<Tier, OrganelleError> {
    if let Some(n) = v.as_str() {
        if n.chars().count() > 4096 {
            return Err(err(format!("{ctx}: model name exceeds 4096 char cap")));
        }
        return builtin(n).ok_or_else(|| err(format!("{ctx}: unknown tier {}", echo(n))));
    }
    if !v.is_object() {
        return Err(err(format!(
            "{ctx}: expected builtin name string or tier object, got {}",
            shape(v)
        )));
    }
    check_fields(v, &["name", "ram_mb", "tier"])?;
    let name_v = v
        .get("name")
        .ok_or_else(|| err(format!("{ctx}.name: missing required field")))?;
    let name = name_v.as_str().map(String::from).ok_or_else(|| {
        err(format!(
            "{ctx}.name: expected string, got {}",
            shape(name_v)
        ))
    })?;
    let ram_v = v
        .get("ram_mb")
        .ok_or_else(|| err(format!("{ctx}.ram_mb: missing required field")))?;
    let ram_mb = ram_v.as_i64().ok_or_else(|| {
        err(format!(
            "{ctx}.ram_mb: expected integer, got {}",
            shape(ram_v)
        ))
    })?;
    let tier_v = v
        .get("tier")
        .ok_or_else(|| err(format!("{ctx}.tier: missing required field")))?;
    let tier = tier_v.as_str().map(String::from).ok_or_else(|| {
        err(format!(
            "{ctx}.tier: expected string, got {}",
            shape(tier_v)
        ))
    })?;
    // Wave103: canonical identity; bidi/invisible lookalike
    // names were distinct residents beside the plain name.
    if !canonical(&name)
        || !(1..=1_000_000_000).contains(&ram_mb)
        || !matches!(tier.as_str(), "T1" | "T2" | "T3")
    {
        return Err(err(format!(
            "{ctx}: tier requires canonical name (no invisible/bidi), ram_mb in 1..=1000000000, tier T1/T2/T3"
        )));
    }
    Ok(Tier { name, ram_mb, tier })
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
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "tiers" => {
            check_fields(input, &[])?;
            Ok(serde_json::json!({"tiers":
            (["qwen-0.5b", "reasoning-t2", "tool-t2", "qwen-7b"]
            .iter().map(|n| tier_json(&builtin(n).unwrap()))
            .collect::<Vec<_>>())}))
        }
        "simulate" => {
            check_fields(input, &["ram_ceiling_mb", "actions"])?;
            let ceiling = match input.get("ram_ceiling_mb") {
                None => 6000,
                Some(v) => {
                    let c = v.as_i64().ok_or_else(|| {
                        err(format!(
                            "ram_ceiling_mb: expected integer, got {}",
                            shape(v)
                        ))
                    })?;
                    if !(0..=1_000_000_000).contains(&c) {
                        return Err(err("ram_ceiling_mb outside 0..=1000000000"));
                    }
                    c
                }
            };
            let mut loaded: Vec<Tier> = Vec::new(); // dict insertion order
            let used = |l: &[Tier]| l.iter().map(|m| m.ram_mb).sum::<i64>();
            let mut results = Vec::new();
            let actions_v = field(input, "actions")?;
            let actions = actions_v
                .as_array()
                .ok_or_else(|| err(format!("actions: expected array, got {}", shape(actions_v))))?;
            cap_len(actions.len(), "actions")?;
            // Wave103: total action-text budget on borrowed names
            // before cloning into results/loaded.
            let total_text: usize = actions
                .iter()
                .map(|a| {
                    let model = &a["model"];
                    model
                        .as_str()
                        .map(|s| s.len())
                        .unwrap_or_else(|| model["name"].as_str().map(|s| s.len()).unwrap_or(0))
                        + a["action"].as_str().map(|s| s.len()).unwrap_or(0)
                })
                .sum();
            if total_text > 10_000_000 {
                return Err(err("actions total text exceeds 10000000 budget"));
            }
            for (ai, a) in actions.iter().enumerate() {
                if !a.is_object() {
                    return Err(err(format!(
                        "actions[{ai}]: expected object, got {}",
                        shape(a)
                    )));
                }
                check_fields(a, &["action", "model"])?;
                let act_v = a
                    .get("action")
                    .ok_or_else(|| err(format!("actions[{ai}].action: missing required field")))?;
                let act = act_v.as_str().ok_or_else(|| {
                    err(format!(
                        "actions[{ai}].action: expected string, got {}",
                        shape(act_v)
                    ))
                })?;
                if !matches!(act, "is_loaded" | "load" | "load_with_eviction") {
                    return Err(err(format!(
                        "actions[{ai}].action: unknown action {}",
                        echo(act)
                    )));
                }
                let model_v = a
                    .get("model")
                    .ok_or_else(|| err(format!("actions[{ai}].model: missing required field")))?;
                let model = parse_tier_ctx(model_v, &format!("actions[{ai}].model"))?;
                let mut res = serde_json::json!({"action": act, "model": model.name});
                match act {
                    "is_loaded" => {
                        res["is_loaded"] = Value::Bool(loaded.iter().any(|m| m.name == model.name))
                    }
                    "load" | "load_with_eviction" => {
                        // Atomic: plan FIFO evictions (excluding a same-name
                        // slot being replaced) and commit only on success;
                        // a failed load evicts nothing.
                        let existing = loaded.iter().position(|m| m.name == model.name);
                        let base_used = used(&loaded) - existing.map_or(0, |i| loaded[i].ram_mb);
                        let mut evict_idx: Vec<usize> = Vec::new();
                        if act == "load_with_eviction" {
                            let mut remaining = base_used;
                            for (i, m) in loaded.iter().enumerate() {
                                if Some(i) == existing || model.ram_mb + remaining <= ceiling {
                                    continue;
                                }
                                evict_idx.push(i);
                                remaining -= m.ram_mb;
                            }
                        }
                        let evicted_ram: i64 = evict_idx.iter().map(|&i| loaded[i].ram_mb).sum();
                        let resident = |tier: &str| {
                            loaded.iter().enumerate().any(|(i, m)| {
                                Some(i) != existing && !evict_idx.contains(&i) && m.tier == tier
                            })
                        };
                        let failure = if (model.tier == "T3" && resident("T2"))
                            || (model.tier == "T2" && resident("T3"))
                        {
                            Some("T3 mutually exclusive with T2 resident")
                        } else if model.ram_mb + base_used - evicted_ram > ceiling {
                            Some("RAM ceiling exceeded")
                        } else {
                            None
                        };
                        match failure {
                            Some(e) => {
                                res["evicted"] = serde_json::json!([]);
                                res["error"] = Value::String(e.into());
                            }
                            None => {
                                let evicted: Vec<String> =
                                    evict_idx.iter().map(|&i| loaded[i].name.clone()).collect();
                                let mut idx = 0usize;
                                loaded.retain(|_| {
                                    let keep = !evict_idx.contains(&idx);
                                    idx += 1;
                                    keep
                                });
                                res["evicted"] = serde_json::json!(evicted);
                                if let Some(slot) = loaded.iter_mut().find(|m| m.name == model.name)
                                {
                                    *slot = model; // dict reassign keeps order
                                } else {
                                    loaded.push(model);
                                }
                                res["loaded"] = Value::Bool(true);
                            }
                        }
                    }
                    _ => return Err(err(format!("unknown action {act}"))),
                }
                results.push(res);
            }
            Ok(serde_json::json!({"ram_ceiling_mb": ceiling,
                "used_mb": used(&loaded),
                "loaded": loaded.iter().map(tier_json).collect::<Vec<_>>(),
                "results": results}))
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
        name: "model-pool".to_string(),
        codon: "mp".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference model pool organelle (ALGOS model_pool.py port)".to_string(),
        contracts: vec![
            Contract {
                op: "tiers".to_string(),
                description: "Built-in ModelTier constants".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{},"required":[]}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "simulate".to_string(),
                description: "Load/evict/is_loaded sequence, state in/out".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"ram_ceiling_mb":{"type":"integer","minimum":0,"maximum":1000000000,"default":6000},"actions":{"type":"array","maxItems":100000,"items":{"type":"object","additionalProperties":false,"properties":{"action":{"type":"string","enum":["is_loaded","load","load_with_eviction"]},"model":{"description":"builtin tier name string (qwen-0.5b/reasoning-t2/tool-t2/qwen-7b) or object {name canonical identity, ram_mb integer 1..=1000000000, tier T1/T2/T3} (handler-enforced)"}},"required":["action","model"]}}},"required":["actions"]}),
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
