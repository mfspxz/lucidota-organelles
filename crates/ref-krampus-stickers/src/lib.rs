//! ref-krampus-stickers (codon `st`) — port of remote-migrations/diogenes/ALGOS/krampus_stickers.py (batch10 lane AB). ReadOnly, Proven.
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
fn sha256_hex(b: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(b)
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect()
}

pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "normalize" => {
            let text = text_of(input, "text")?;
            Ok(
                serde_json::json!({"normalized":text.split_whitespace().collect::<Vec<_>>().join(" "),
   "token_count":text.split_whitespace().count()}),
            )
        }
        "entropy" => {
            let text = text_of(input, "text")?;
            let chars: Vec<char> = text.chars().take(10000).collect();
            let mut counts = std::collections::HashMap::new();
            for c in &chars {
                *counts.entry(*c).or_insert(0usize) += 1;
            }
            let n = chars.len() as f64;
            let h = if n == 0.0 {
                0.0
            } else {
                counts
                    .values()
                    .map(|&c| {
                        let p = c as f64 / n;
                        -p * p.log2()
                    })
                    .sum::<f64>()
            };
            Ok(serde_json::json!({"entropy":h}))
        }
        "links" => {
            let text = text_of(input, "text")?;
            let mut links = Vec::new();
            let mut seen = std::collections::HashSet::new();
            // markdown [anchor](target)
            let bytes: Vec<char> = text.chars().collect();
            let mut i = 0;
            while i < bytes.len() {
                if bytes[i] == '[' {
                    if let Some(close) = (i + 1..bytes.len()).find(|&j| bytes[j] == ']') {
                        if close + 1 < bytes.len() && bytes[close + 1] == '(' {
                            if let Some(end) = (close + 2..bytes.len()).find(|&j| bytes[j] == ')') {
                                let anchor: String = bytes[i + 1..close].iter().collect();
                                let target: String = bytes[close + 2..end]
                                    .iter()
                                    .collect::<String>()
                                    .trim()
                                    .to_string();
                                if !target.is_empty() && !target.contains(char::is_whitespace) {
                                    let kind = if target.to_lowercase().starts_with("http://")
                                        || target.to_lowercase().starts_with("https://")
                                    {
                                        "url"
                                    } else {
                                        "markdown"
                                    };
                                    if seen.insert((
                                        kind.to_string(),
                                        target.clone(),
                                        anchor.clone(),
                                    )) {
                                        links.push(serde_json::json!({"link_kind":kind,"raw_target":target,"anchor_text":anchor,"source":"markdown_link"}));
                                    }
                                }
                                i = end;
                            }
                        }
                    }
                }
                i += 1;
            }
            // wikilinks [[target|anchor]]
            let mut rest = text.as_str();
            while let Some(s) = rest.find("[[") {
                let after = &rest[s + 2..];
                if let Some(e) = after.find("]]") {
                    let inner = &after[..e];
                    let (target, anchor) = match inner.split_once('|') {
                        Some((t, a)) => (
                            t.split('#').next().unwrap_or(t).trim().to_string(),
                            a.trim().to_string(),
                        ),
                        None => {
                            let t = inner.split('#').next().unwrap_or(inner).trim().to_string();
                            (t.clone(), t)
                        }
                    };
                    if !target.is_empty()
                        && seen.insert(("wikilink".into(), target.clone(), anchor.clone()))
                    {
                        links.push(serde_json::json!({"link_kind":"wikilink","raw_target":target,"anchor_text":anchor,"source":"wikilink"}));
                    }
                    rest = &after[e + 2..];
                } else {
                    break;
                }
            }
            for tok in
                text.split(|c: char| c.is_whitespace() || matches!(c, '(' | '<' | '"' | '\''))
            {
                if tok.to_lowercase().starts_with("http://")
                    || tok.to_lowercase().starts_with("https://")
                {
                    let target = tok
                        .trim_end_matches(['.', ',', ';', ')', '"', '\'', '>'])
                        .to_string();
                    let host = target.split("://").nth(1).unwrap_or("");
                    let already = links.iter().any(|l| l["raw_target"] == target.as_str());
                    if !host.is_empty()
                        && !host.starts_with(['/', '.', '?', '#'])
                        && !already
                        && seen.insert(("url".into(), target.clone(), target.clone()))
                    {
                        links.push(serde_json::json!({"link_kind":"url","raw_target":target,
      "anchor_text":target.chars().take(240).collect::<String>(),"source":"bare_url"}));
                    }
                }
            }
            Ok(serde_json::json!({"links":links}))
        }
        "sticker_score" => {
            let v = num(input, "value")?;
            let fs = num(input, "full_scale")?;
            if fs <= 0.0 {
                return Err(err("full_scale must be > 0"));
            }
            Ok(serde_json::json!({"score":((v/fs)*10000.0).round().clamp(0.0,10000.0)as i64}))
        }
        "river_label" => {
            let f = input["features"]
                .as_object()
                .ok_or_else(|| err("features object required"))?;
            for k in [
                "telemetry_manic_velocity",
                "telemetry_protocol_discipline",
                "telemetry_agent_symmetry_ratio",
                "telemetry_collaborative_terms",
                "telemetry_command_terms",
                "rainmaker_corporate_grit_tension",
                "rainmaker_countdown_density",
                "rainmaker_asset_structuring_weight",
                "resilience_resource_exhaustion_metric",
                "resilience_bureaucratic_weaponization_index",
                "resilience_swarm_orchestration_density",
                "goal_signal",
                "friction_signal",
                "identity_signal",
            ] {
                if let Some(v) = f.get(k) {
                    if v.as_f64().filter(|x| x.is_finite()).is_none() {
                        return Err(err(format!("feature {k} must be a finite number")));
                    }
                }
            }
            let g = |k: &str| f.get(k).and_then(|v| v.as_f64()).unwrap_or(0.0);
            let kind = match input.get("component_kind") {
                None => "".to_string(),
                Some(v) => v
                    .as_str()
                    .map(String::from)
                    .ok_or_else(|| err("component_kind must be a string"))?,
            };
            let kind = kind.as_str();
            let label = if g("telemetry_manic_velocity") > 2.0 {
                "rapidthink_velocity"
            } else if g("telemetry_protocol_discipline") > 4.0 {
                "subtle_knife_discipline"
            } else if (0.65..=1.6).contains(&g("telemetry_agent_symmetry_ratio"))
                && g("telemetry_collaborative_terms") + g("telemetry_command_terms") >= 6.0
            {
                "cybernetic_merge"
            } else if g("rainmaker_corporate_grit_tension") > 0.02 {
                "rainmaker_corporate_grit"
            } else if g("rainmaker_countdown_density") > 0.02
                || g("rainmaker_asset_structuring_weight") > 0.04
            {
                "rainmaker_package_mode"
            } else if g("resilience_resource_exhaustion_metric") > 0.02 {
                "resource_exhaustion_signal"
            } else if g("resilience_bureaucratic_weaponization_index") > 0.02 {
                "paladin_protocol"
            } else if g("resilience_swarm_orchestration_density") > 0.04 {
                "god_mode_sprint"
            } else if g("goal_signal") > 0.0 {
                "goal_or_todo"
            } else if matches!(
                kind,
                "python_function"
                    | "python_method"
                    | "python_class"
                    | "code_symbol"
                    | "markdown_code_block"
                    | "code_chunk"
            ) {
                "algorithm_or_tool"
            } else if g("friction_signal") > 0.0 {
                "friction_or_bug"
            } else if g("identity_signal") >= 2.0 {
                "identity_rich"
            } else if kind.starts_with("markdown")
                || matches!(kind, "text_chunk" | "document_chunk")
            {
                "institutional_memory"
            } else {
                "archive_component"
            };
            Ok(serde_json::json!({"label":label}))
        }
        _ => Err(err(format!("unknown op {op}"))),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        index: 0,
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "krampus-stickers".to_string(),
        codon: "st".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference krampus stickers text feature kernels (krampus_stickers.py port)"
            .to_string(),
        contracts: vec![
            Contract {
                op: "normalize".to_string(),
                description: "Whitespace normalize + token count".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["text"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "entropy".to_string(),
                description: "Shannon entropy over chars (first 10000)".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["text"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "links".to_string(),
                description: "Markdown/wikilink/bare-url extraction".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["text"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "sticker_score".to_string(),
                description: "Score value/full_scale to 0..10000".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["value", "full_scale"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "river_label".to_string(),
                description: "Heuristic river label from features".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["features"]}),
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
