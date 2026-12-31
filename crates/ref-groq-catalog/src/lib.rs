//! ref-groq-catalog (codon `gc`) — port of remote-migrations/diogenes/scripts/groq_model_catalog.py (A76)
//! (batch9 lane AA). ReadOnly, Proven.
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

/// Wave103: bounded/masked error echo.
fn echo(s: &str) -> String {
    s.chars().take(64).map(|c| {
        if c.is_control() || matches!(c, '\u{00ad}' | '\u{061c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2064}' | '\u{feff}') { '?' } else { c }
    }).collect()
}
#[allow(dead_code)]
/// Wave103: canonical identity (<=4096 chars, no control/invisible/bidi).
fn canonical(s: &str) -> bool {
    !s.trim().is_empty() && s.trim() == s && s.chars().count() <= 4096
        && !s.chars().any(|c| c.is_control() || matches!(c, '\u{00ad}' | '\u{061c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2064}' | '\u{feff}'))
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
fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

// PRICE table extracted by AST from groq_model_catalog.py at generation.
const PRICE: [(&str, f64, f64, f64, &str); 9] = [
    ("llama-3.1-8b-instant", 0.05, 0.08, 560.0, "cheap_default"),
    ("openai/gpt-oss-20b", 0.075, 0.3, 1000.0, "cheap_reasoning"),
    (
        "meta-llama/llama-4-scout-17b-16e-instruct",
        0.11,
        0.34,
        750.0,
        "vision_or_larger_fast",
    ),
    ("openai/gpt-oss-120b", 0.15, 0.6, 500.0, "strong_reasoning"),
    ("qwen/qwen3-32b", 0.29, 0.59, 400.0, "code_math_preview"),
    (
        "llama-3.3-70b-versatile",
        0.59,
        0.79,
        280.0,
        "large_quality",
    ),
    (
        "meta-llama/llama-prompt-guard-2-22m",
        0.03,
        0.03,
        0.0,
        "guard_only",
    ),
    (
        "meta-llama/llama-prompt-guard-2-86m",
        0.04,
        0.04,
        0.0,
        "guard_only",
    ),
    (
        "openai/gpt-oss-safeguard-20b",
        0.075,
        0.3,
        1000.0,
        "safety_only",
    ),
];
fn py_round2(x: f64) -> f64 {
    // CPython round(x, 2): round-half-even on the decimal repr scale.
    let s = x * 100.0;
    let f = s.floor();
    let d = s - f;
    let r = if d < 0.5 {
        f
    } else if d > 0.5 {
        f + 1.0
    } else if (f as i64) % 2 == 0 {
        f
    } else {
        f + 1.0
    };
    r / 100.0
}

fn check_fields(input: &Value, allowed: &[&str]) -> Result<(), OrganelleError> {
    let obj = input
        .as_object()
        .ok_or_else(|| err("object input required"))?;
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
        "rank" => {
            check_fields(input, &["models"])?;
            let models = input["models"]
                .as_array()
                .ok_or_else(|| err("models array required"))?;
            cap_len(models.len(), "models")?;
            // Wave103: total entry-size budget (borrowed estimate,
            // early-exit); id text alone was budgeted, whole
            // entries with huge extra fields were not.
            fn value_bytes(v: &Value, budget: &mut usize) -> bool {
                let add = match v {
                    Value::String(s) => s.len() + 2,
                    Value::Array(a) => {
                        return a.iter().all(|x| value_bytes(x, budget));
                    }
                    Value::Object(o) => {
                        return o.iter().all(|(k, x)| {
                            *budget = budget.saturating_sub(k.len() + 3);
                            value_bytes(x, budget)
                        });
                    }
                    _ => 24,
                };
                *budget = budget.saturating_sub(add);
                *budget > 0
            }
            let mut budget = 10_000_000usize;
            if !models.iter().all(|m| value_bytes(m, &mut budget)) {
                return Err(err("models total size exceeds 10000000 budget"));
            }
            // Wave14: entries without a non-empty string id used to be
            // silently dropped; duplicate ids silently collapsed.
            let mut ids: Vec<String> = Vec::new();
            let mut seen: std::collections::HashSet<String> = Default::default();
            let mut total_id_bytes = 0usize;
            for m in models {
                let obj = m.as_object();
                let id = obj
                    .and_then(|o| o.get("id"))
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| err("each model requires a non-blank string id"))?;
                // Padded ids normalize by trimming (pinned); internal
                // whitespace/control and unbounded length do not.
                // Wave103: canonical identity; invisible/bidi
                // lookalike ids were distinct beside the plain id,
                // and the echo was unbounded/unmasked.
                if id.len() > 4096
                    || id.chars().any(|c| c.is_whitespace() || c.is_control())
                    || !canonical(id)
                {
                    return Err(err(format!("invalid model id {}", echo(id))));
                }
                // Known catalog fields, when present, must be well-typed
                // instead of silently ignored beside a valid id.
                if let Some(o) = obj {
                    if let Some(v) = o.get("object") {
                        if v.as_str() != Some("model") {
                            return Err(err("model object must be \"model\""));
                        }
                    }
                    if let Some(v) = o.get("created") {
                        if v.as_u64().is_none() {
                            return Err(err("model created must be a non-negative integer"));
                        }
                    }
                    if let Some(v) = o.get("owned_by") {
                        let ok = v.as_str().is_some_and(|s| s.len() <= 4096 && canonical(s));
                        if !ok {
                            return Err(err("model owned_by must be a non-blank unpadded string"));
                        }
                    }
                }
                total_id_bytes += id.len();
                if total_id_bytes > 1_000_000 {
                    return Err(err("model ids exceed 1000000 total budget"));
                }
                if !seen.insert(id.to_string()) {
                    return Err(err(format!("duplicate model id {}", echo(id))));
                }
                ids.push(id.to_string());
            }
            let mut ranked: Vec<Value> = Vec::new();
            for (mid, i, o, s, role) in PRICE {
                if ids.iter().any(|x| x == mid) {
                    let eff =
                        py_round2((if s == 0.0 { 1.0 } else { s }) / ((i + o) / 2.0).max(0.001));
                    ranked.push(serde_json::json!({"id": mid, "role": role,
                        "input_per_1m_usd": i, "output_per_1m_usd": o,
                        "speed_tps": s, "efficiency_score": eff}));
                }
            }
            // Python sorted(key=(role=='guard_only', -efficiency)): stable.
            ranked.sort_by(|a, b| {
                let ga = a["role"] == "guard_only";
                let gb = b["role"] == "guard_only";
                ga.cmp(&gb).then_with(|| {
                    b["efficiency_score"]
                        .as_f64()
                        .unwrap()
                        .partial_cmp(&a["efficiency_score"].as_f64().unwrap())
                        .unwrap()
                })
            });
            let default_model = if seen.contains("llama-3.1-8b-instant") {
                Value::String("llama-3.1-8b-instant".into())
            } else if let Some(first) = ranked.first() {
                first["id"].clone()
            } else {
                Value::Null
            };
            let mut unknown: Vec<String> = ids
                .iter()
                .filter(|id| !PRICE.iter().any(|p| p.0 == id.as_str()))
                .cloned()
                .collect();
            unknown.sort();
            unknown.dedup();
            Ok(serde_json::json!({"default_model": default_model,
                "ranked_known": ranked, "unknown_pricing_models": unknown}))
        }
        "price_table" => {
            check_fields(input, &[])?;
            Ok(serde_json::json!({"price": PRICE.iter().map(|p|
            serde_json::json!({"id": p.0, "input_per_1m_usd": p.1,
                "output_per_1m_usd": p.2, "speed_tps": p.3, "role": p.4}))
                .collect::<Vec<_>>() }))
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
        name: "groq-catalog".to_string(),
        codon: "gc".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference Groq model catalog ranking (scripts/groq_model_catalog.py port)"
            .to_string(),
        contracts: vec![
            Contract {
                op: "rank".to_string(),
                description: "Rank known models by efficiency, guard-only last".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"models":{"type":"array","maxItems":100000,"items":{"type":"object","properties":{"id":{"type":"string","minLength":1,"maxLength":4096},"object":{"type":"string","enum":["model"]},"created":{"type":"integer","minimum":0},"owned_by":{"type":"string","minLength":1,"maxLength":4096}}}}},"required":["models"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "price_table".to_string(),
                description: "Embedded price/speed/role table".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{},"required":[]}),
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
