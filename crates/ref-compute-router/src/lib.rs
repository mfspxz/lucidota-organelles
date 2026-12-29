//! ref-compute-router (codon `cx`) — port of compute/router.py (A54)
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

fn task_value(extra: &Value) -> f64 {
    match extra["value"].as_f64() {
        Some(v) if !v.is_nan() => v.clamp(0.0, 1.0),
        _ => match extra["value"].as_str().and_then(|s| s.parse::<f64>().ok()) {
            Some(v) if !v.is_nan() => v.clamp(0.0, 1.0),
            _ => 0.0,
        },
    }
}
fn production_priority(extra: &Value) -> String {
    if let Some(explicit) = extra["priority"].as_str() {
        if ["P0", "P1", "P2", "P3", "P4", "P5"].contains(&explicit) {
            if (explicit == "P0" || explicit == "P1")
                && extra["priority_minted_by"].as_str() != Some("governor")
            {
                return "P2".into();
            }
            return explicit.into();
        }
    }
    let value = task_value(extra);
    for (bar, pri) in [(0.8, "P1"), (0.5, "P2"), (0.3, "P3"), (0.0, "P4")] {
        if value >= bar {
            return pri.into();
        }
    }
    "P4".into()
}
fn priority_order(p: &str) -> i64 {
    match p {
        "P0" => 0,
        "P1" => 1,
        "P2" => 2,
        "P3" => 3,
        "P4" => 4,
        _ => 5,
    }
}
fn choose_strategy(task: &Value, nvidia: bool, cheap: bool) -> String {
    let high = ["high", "critical"].contains(&task["security_class"].as_str().unwrap_or(""))
        || ["high", "extreme"].contains(&task["failure_cost"].as_str().unwrap_or(""));
    if task["extra"]["second_opinion"].as_bool().unwrap_or(false) && nvidia {
        return "cross_check".into();
    }
    if high && task["input_size"].as_i64().unwrap_or(0) > 50000 {
        return "war_room".into();
    }
    if nvidia && cheap && task_value(&task["extra"]) >= 0.3 {
        return "cascade".into();
    }
    "single".into()
}
fn compat_prefixes(task_class: &str) -> Option<&'static [&'static str]> {
    match task_class {
        "inference" | "reasoning" | "retrieval" | "debugging" | "instruction" => {
            Some(&["nvidia/", "ai-router/", "local/lucidota-agent", "gemini/"])
        }
        "code_execution" => Some(&["local/"]),
        _ => None,
    }
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "task_value" => Ok(serde_json::json!({"value": task_value(&input["extra"])})),
        "priority" => Ok(serde_json::json!({
            "priority": production_priority(&input["extra"])})),
        "strategy" => Ok(serde_json::json!({"strategy": choose_strategy(
            &input["task"],
            input["nvidia_feasible"].as_bool().unwrap_or(false),
            input["cheap_feasible"].as_bool().unwrap_or(false))})),
        "compat" => {
            let feasible = str_list(&input["feasible"])?;
            let mut infeasible = serde_json::Map::new();
            let kept: Vec<String> =
                match compat_prefixes(input["task_class"].as_str().unwrap_or("")) {
                    None => feasible.clone(),
                    Some(allowed) => feasible
                        .iter()
                        .filter(|k| {
                            let ok = allowed.iter().any(|p| k.starts_with(p));
                            if !ok {
                                infeasible.insert(
                                    (*k).clone(),
                                    Value::String(format!(
                                        "task-class incompatible: {}",
                                        input["task_class"].as_str().unwrap_or("")
                                    )),
                                );
                            }
                            ok
                        })
                        .cloned()
                        .collect(),
                };
            Ok(serde_json::json!({"feasible": kept, "infeasible": infeasible}))
        }
        "rank" => {
            // _route_impl with registry/budget/quality caller-supplied:
            // feasible entries {key, has_evidence, quality, quality_note};
            // budget_infeasible {key: reason} pre-applied by caller.
            let task = &input["task"];
            let extra = &task["extra"];
            let mut infeasible: serde_json::Map<String, Value> =
                input["infeasible"].as_object().cloned().unwrap_or_default();
            let mut feasible: Vec<Value> = input["feasible"]
                .as_array()
                .ok_or_else(|| err("feasible array required"))?
                .clone();
            // compat
            if let Some(allowed) = compat_prefixes(task["task_class"].as_str().unwrap_or("")) {
                feasible.retain(|f| {
                    let k = f["key"].as_str().unwrap_or("");
                    let ok = allowed.iter().any(|p| k.starts_with(p));
                    if !ok {
                        infeasible.insert(
                            k.into(),
                            Value::String(format!(
                                "task-class incompatible: {}",
                                task["task_class"].as_str().unwrap_or("")
                            )),
                        );
                    }
                    ok
                });
            }
            for k in str_list(&input["exclude"]).unwrap_or_default() {
                feasible.retain(|f| f["key"].as_str() != Some(k.as_str()));
                infeasible.insert(
                    k,
                    Value::String("FALLBACK_EXCLUDED: failed on an earlier attempt".into()),
                );
            }
            // characterizes_source (RT-B3)
            let cells: Vec<String> = extra["characterizes"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|c| c.as_str().filter(|s| !s.is_empty()).map(String::from))
                        .collect()
                })
                .unwrap_or_default();
            let mut csrc = extra["characterizes_source"].as_str().map(String::from);
            let mut csrc_note = String::new();
            if csrc.is_some() && cells.is_empty() {
                csrc_note = format!(
                    "characterizes_source={} IGNORED: no characterizes cell list (RT-B3)",
                    csrc.as_deref().unwrap()
                );
                csrc = None;
            }
            if let Some(c) = &csrc {
                feasible.retain(|f| {
                    let k = f["key"].as_str().unwrap_or("");
                    let ok = k.starts_with(c.as_str());
                    if !ok {
                        infeasible
                            .insert(k.into(), Value::String(format!("cannot characterize {c}")));
                    }
                    ok
                });
            }
            if let Some(budget) = input["budget_infeasible"].as_object() {
                feasible.retain(|f| {
                    let k = f["key"].as_str().unwrap_or("");
                    match budget.get(k) {
                        Some(reason) => {
                            infeasible.insert(
                                k.into(),
                                Value::String(format!("budget: {}", reason.as_str().unwrap_or(""))),
                            );
                            false
                        }
                        None => true,
                    }
                });
            }
            let no_feasible = |infeasible: &serde_json::Map<String, Value>| {
                let mut items: Vec<(&String, &Value)> = infeasible.iter().collect();
                items.sort_by(|a, b| a.0.cmp(b.0));
                serde_json::json!({"chosen_source": Value::Null,
                    "feasible_sources": [], "infeasible": infeasible,
                    "strategy": "single",
                    "reason": format!("NO_FEASIBLE_SOURCE: {}", items.iter()
                        .map(|(k, v)| format!("{k} ({})", v.as_str().unwrap_or("")))
                        .collect::<Vec<_>>().join("; "))})
            };
            if feasible.is_empty() {
                return Ok(no_feasible(&infeasible));
            }
            // scarce trivia gate
            let value = task_value(extra);
            let campaign = extra["campaign"].as_str();
            let campaign_ok = input["campaign_valid"].as_bool().unwrap_or(false);
            let mut campaign_note = String::new();
            if campaign.is_some() && !campaign_ok {
                campaign_note = format!(
                    "campaign={} IGNORED: unrecognized (RT-B4)",
                    campaign.unwrap()
                );
            }
            if value < 0.3 && csrc.is_none() && !campaign_ok {
                feasible.retain(|f| {
                    let k = f["key"].as_str().unwrap_or("");
                    if k.starts_with("nvidia/") {
                        infeasible.insert(
                            k.into(),
                            Value::String(format!(
                                "STRATEGIC_RESOURCE_RESERVED: task value {value} below bar 0.3"
                            )),
                        );
                        false
                    } else {
                        true
                    }
                });
            }
            if feasible.is_empty() {
                return Ok(no_feasible(&infeasible));
            }
            let nvidia_ok = feasible
                .iter()
                .any(|f| f["key"].as_str().unwrap_or("").starts_with("nvidia/"));
            let cheap_ok = feasible
                .iter()
                .any(|f| !f["key"].as_str().unwrap_or("").starts_with("nvidia/"));
            let mut strategy = choose_strategy(task, nvidia_ok, cheap_ok);
            if (strategy == "war_room" || strategy == "cross_check")
                && !feasible.iter().any(|f| {
                    let k = f["key"].as_str().unwrap_or("");
                    k.starts_with("nvidia/") || k.starts_with("ai-router/")
                })
            {
                strategy = "single".into();
            }
            let pri = priority_order(&production_priority(extra));
            let utilization = input["quota"]["utilization"].as_f64().unwrap_or(1.0);
            let latency_class: [(&str, i64); 5] = [
                ("local/local-subprocess", 0),
                ("local/litebox-linux-userland", 1),
                ("ai-router/ai-router-free", 1),
                ("nvidia/nvidia-nim-hosted", 2),
                ("local/lucidota-agent", 3),
            ];
            let rank_key = |f: &Value| {
                let k = f["key"].as_str().unwrap_or("");
                let has_ev = f["has_evidence"].as_bool().unwrap_or(false);
                let qual = f["quality"].as_f64().unwrap_or(0.0);
                let scarce = k.starts_with("nvidia/");
                let waste = if scarce && value >= 0.3 && utilization < 0.5 {
                    0
                } else {
                    1
                };
                let strat_ok = if (strategy == "war_room" || strategy == "cross_check")
                    && !(k.starts_with("nvidia/") || k.starts_with("ai-router/"))
                {
                    1
                } else {
                    0
                };
                let latency = latency_class
                    .iter()
                    .find(|(p, _)| k.starts_with(p))
                    .map(|(_, c)| *c)
                    .unwrap_or(9);
                (
                    pri,
                    if has_ev { 0 } else { 1 },
                    -qual,
                    waste,
                    strat_ok,
                    latency,
                    if scarce { 1 } else { 0 },
                    k.to_string(),
                )
            };
            let mut ranked: Vec<(i64, i64, f64, i64, i64, i64, i64, String)> =
                feasible.iter().map(rank_key).collect();
            ranked.sort_by(|a, b| a.partial_cmp(b).unwrap());
            let best = &ranked[0];
            let best_key = best.7.clone();
            let best_entry = feasible
                .iter()
                .find(|f| f["key"].as_str() == Some(best_key.as_str()))
                .unwrap();
            let has_ev = best.1 == 0;
            let qnote = best_entry["quality_note"]
                .as_str()
                .unwrap_or("no quality data");
            let notes = [csrc_note, campaign_note]
                .into_iter()
                .filter(|n| !n.is_empty())
                .collect::<Vec<_>>()
                .join(" ");
            let reason = format!(
                "chose {best_key}: priority={}, effective_quality={} ({qnote}), waste_avoidance={}, strategy={strategy}, policy=gov-1.1{}",
                production_priority(extra),
                if has_ev { format!("{:.3}", -best.2) } else { "UNKNOWN".into() },
                if best.3 == 0 { "yes" } else { "no" },
                if notes.is_empty() { String::new() } else { format!(" [{notes}]") });
            let mut feasible_sources: Vec<String> = feasible
                .iter()
                .map(|f| f["key"].as_str().unwrap_or("").into())
                .collect();
            feasible_sources.sort();
            let mut infeasible_sorted = serde_json::Map::new();
            let mut ikeys: Vec<&String> = infeasible.keys().collect();
            ikeys.sort();
            for k in ikeys {
                infeasible_sorted.insert(k.clone(), infeasible[k].clone());
            }
            Ok(serde_json::json!({"chosen_source": best_key,
                "feasible_sources": feasible_sources,
                "infeasible": infeasible_sorted, "strategy": strategy,
                "predicted_success": if has_ev { serde_json::json!(-best.2) }
                    else { Value::Null },
                "reason": reason,
                "ranked": ranked.iter().map(|r| r.7.clone()).collect::<Vec<_>>()}))
        }
        _ => Err(err(format!("unknown op {op}"))),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "compute-router".to_string(),
        codon: "cx".to_string(),
        version: "1.0.0".to_string(),
        description:
            "Reference deterministic lexicographic compute router (compute/router.py port)"
                .to_string(),
        contracts: vec![
            Contract {
                op: "task_value".to_string(),
                description: "Sanitized proposer value".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["extra"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "priority".to_string(),
                description: "Production priority with minting guard".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["extra"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "strategy".to_string(),
                description: "choose_strategy cascade/war_room/cross_check/single".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["task"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "compat".to_string(),
                description: "Task-class compatibility filter".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["task_class", "feasible"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "rank".to_string(),
                description: "Lexicographic ranking over supplied feasible sources".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["task", "feasible"]}),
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
