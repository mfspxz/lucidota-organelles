//! ref-regret (codon `rg`) — exact port of
//! remote-migrations/diogenes/ALGOS/regret_engine.py
//! (batch4 lane Q). ReadOnly, Proven.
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

/// Wave101: bounded/masked error echo.
fn echo(s: &str) -> String {
    s.chars().take(64).map(|c| {
        if c.is_control() || matches!(c, '\u{00ad}' | '\u{061c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2064}' | '\u{feff}') { '?' } else { c }
    }).collect()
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
    if input[key].as_u64().is_some_and(|u| u > (1u64 << 53))
        || input[key]
            .as_i64()
            .is_some_and(|i| i.unsigned_abs() > (1u64 << 53))
    {
        return Err(err("integer beyond exact f64 range"));
    }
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

fn check_fields(v: &Value, allowed: &[&str], what: &str) -> Result<(), OrganelleError> {
    let obj = v
        .as_object()
        .ok_or_else(|| err(format!("{what} object required")))?;
    if let Some(k) = obj.keys().find(|k| !allowed.contains(&k.as_str())) {
        return Err(err(format!("unknown field {} in {what}", echo(k))));
    }
    Ok(())
}

/// Wave101: canonical identity (non-blank, unpadded, <=4096 chars, no
/// control/invisible/bidi characters minting lookalikes).
fn canonical_id(s: &str) -> bool {
    !s.is_empty() && s.trim() == s && s.chars().count() <= 4096
        && !s.chars().any(|c| c.is_control() || matches!(c, '\u{00ad}' | '\u{061c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2064}' | '\u{feff}'))
}
pub struct Action {
    pub id: String,
    pub value: f64,
}
fn actions(input: &Value) -> Result<Vec<Action>, OrganelleError> {
    let raw = input["actions"]
        .as_array()
        .ok_or_else(|| err("actions array required"))?;
    if raw.len() > 100_000 {
        return Err(err("actions exceeds 100000"));
    }
    // Wave101: ids are cloned into actions/seen-set/output; total
    // id text was unbounded. Budget before cloning.
    let id_bytes: usize = raw
        .iter()
        .filter_map(|a| a["id"].as_str())
        .map(|s| s.len())
        .sum();
    if id_bytes > 10_000_000 {
        return Err(err("action id text budget exceeded (10000000 bytes)"));
    }
    let mut seen = std::collections::HashSet::new();
    raw.iter()
        .map(|a| {
            check_fields(a, &["id", "expected_value", "cost", "risk"], "action")?;
            // Wave101: invisible/bidi/unbounded ids evaded duplicate
            // detection beside the plain id.
            let id = a["id"]
                .as_str()
                .filter(|s| canonical_id(s))
                .ok_or_else(|| err("action id required (canonical identity string)"))?
                .to_string();
            if !seen.insert(id.clone()) {
                return Err(err(format!("duplicate action id {}", echo(&id))));
            }
            let value =
                num(a, "expected_value")? - num_or(a, "cost", 0.0)? - num_or(a, "risk", 0.0)?;
            if !value.is_finite() {
                return Err(err("action value is not finite"));
            }
            let value = if value == 0.0 { 0.0 } else { value };
            Ok(Action { id, value })
        })
        .collect()
}
fn counterfactuals(
    input: &Value,
    acts: &[Action],
) -> Result<std::collections::HashMap<String, f64>, OrganelleError> {
    // Counterfactuals are validated even with no actions: a
    // malformed field must not be skipped by the empty path.
    let mut cf: std::collections::HashMap<String, f64> = std::collections::HashMap::new();
    if let Some(raw_cf) = input.get("counterfactuals") {
        let list = raw_cf
            .as_array()
            .ok_or_else(|| err("counterfactuals array required"))?;
        if list.len() > 100_000 {
            return Err(err("counterfactuals exceeds 100000"));
        }
        let act_ids: std::collections::HashSet<&str> = acts.iter().map(|a| a.id.as_str()).collect();
        for c in list {
            check_fields(
                c,
                &["action_id", "outcome_value", "probability"],
                "counterfactual",
            )?;
            let id = c["action_id"]
                .as_str()
                .filter(|s| canonical_id(s))
                .ok_or_else(|| err("counterfactual action_id required"))?;
            if !act_ids.contains(id) {
                return Err(err(format!(
                    "counterfactual for unknown action {}",
                    echo(id)
                )));
            }
            let probability = num_or(c, "probability", 1.0)?;
            if !(0.0..=1.0).contains(&probability) {
                return Err(err("counterfactual probability must be in [0, 1]"));
            }
            let contribution = num(c, "outcome_value")? * probability;
            if !contribution.is_finite() {
                return Err(err("counterfactual contribution is not finite"));
            }
            if cf.insert(id.to_string(), contribution).is_some() {
                return Err(err(format!(
                    "duplicate counterfactual for action {}",
                    echo(id)
                )));
            }
        }
    }
    Ok(cf)
}
fn check_counterfactuals_shape(input: &Value) -> Result<(), OrganelleError> {
    // Shape/cap before actions: a mistyped counterfactuals field
    // must not be masked by action errors (wave67). Full validation
    // still happens in counterfactuals() once action ids are known.
    if let Some(raw_cf) = input.get("counterfactuals") {
        let list = raw_cf
            .as_array()
            .ok_or_else(|| err("counterfactuals array required"))?;
        if list.len() > 100_000 {
            return Err(err("counterfactuals exceeds 100000"));
        }
    }
    Ok(())
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "strategy" => {
            check_fields(input, &["actions", "counterfactuals"], "input")?;
            check_counterfactuals_shape(input)?;
            let acts = actions(input)?;
            let cf = counterfactuals(input, &acts)?;
            if acts.is_empty() {
                return Ok(serde_json::json!({"weights": {}, "n_actions": 0}));
            }
            let vals: Vec<(String, f64)> = acts
                .iter()
                .map(|a| {
                    (
                        a.id.clone(),
                        a.value + cf.get(&a.id).copied().unwrap_or(0.0),
                    )
                })
                .collect();
            if vals.iter().any(|(_, v)| !v.is_finite()) {
                return Err(err("strategy value is not finite"));
            }
            let best = vals
                .iter()
                .map(|(_, v)| *v)
                .fold(f64::NEG_INFINITY, f64::max);
            let w: Vec<(String, f64)> = vals
                .iter()
                .map(|(k, v)| (k.clone(), (v - best).exp()))
                .collect();
            let total: f64 = w.iter().map(|(_, v)| v).sum();
            let total = if total == 0.0 { 1.0 } else { total };
            let weights: serde_json::Map<String, Value> = w
                .iter()
                .map(|(k, v)| (k.clone(), serde_json::json!(v / total)))
                .collect();
            Ok(serde_json::json!({"weights": weights, "n_actions": acts.len()}))
        }
        "rank" => {
            check_fields(input, &["actions", "counterfactuals"], "input")?;
            check_counterfactuals_shape(input)?;
            let acts = actions(input)?;
            // Accepted for parity with strategy inputs; validated, unused.
            let _ = counterfactuals(input, &acts)?;
            let mut ranked: Vec<&Action> = acts.iter().collect();
            ranked.sort_by(|a, b| b.value.partial_cmp(&a.value).unwrap().then(a.id.cmp(&b.id)));
            Ok(serde_json::json!({"ranking": ranked.iter()
                .map(|a| serde_json::json!({"id": a.id, "score": a.value}))
                .collect::<Vec<_>>()}))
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
        name: "regret".to_string(),
        codon: "rg".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference regret-weighted strategy organelle (ALGOS regret_engine.py port)"
            .to_string(),
        contracts: vec![
            Contract {
                op: "strategy".to_string(),
                description: "Softmax weights over EV-cost-risk+counterfactual".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["actions"],"properties":{"actions":{"type":"array","maxItems":100000,"items":{"type":"object","additionalProperties":false,"required":["id","expected_value"],"properties":{"id":{"type":"string","minLength":1,"maxLength":4096},"expected_value":{"type":"number"},"cost":{"type":"number"},"risk":{"type":"number"}}}},"counterfactuals":{"type":"array","maxItems":100000,"items":{"type":"object","additionalProperties":false,"required":["action_id","outcome_value"],"properties":{"action_id":{"type":"string","minLength":1,"maxLength":4096},"outcome_value":{"type":"number"},"probability":{"type":"number","minimum":0,"maximum":1}}}}}}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "rank".to_string(),
                description: "Actions ranked by EV-cost-risk desc, id asc on ties".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["actions"],"properties":{"actions":{"type":"array","maxItems":100000,"items":{"type":"object","additionalProperties":false,"required":["id","expected_value"],"properties":{"id":{"type":"string","minLength":1,"maxLength":4096},"expected_value":{"type":"number"},"cost":{"type":"number"},"risk":{"type":"number"}}}},"counterfactuals":{"type":"array","maxItems":100000,"items":{"type":"object","additionalProperties":false,"required":["action_id","outcome_value"],"properties":{"action_id":{"type":"string","minLength":1,"maxLength":4096},"outcome_value":{"type":"number"},"probability":{"type":"number","minimum":0,"maximum":1}}}}}}),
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
