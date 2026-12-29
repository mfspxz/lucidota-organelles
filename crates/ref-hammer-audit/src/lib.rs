//! ref-hammer-audit (codon `ha`) — port of remote-migrations/diogenes/scripts/groq_hammer_audit.py (A68)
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

const LAW_PROMPT: &str = "You are a LUCIDOTA law auditor. Review this Python script for violations.\nFlag ONLY real issues; do not flag style or minor nits.\n\nLaw checks:\n1. RAW_GRAPH_WRITE — direct INSERT/UPDATE to lucidota_go.graph_item or lucidota_go.graph_edge\n   without going through a command_envelope_uuid or graph_materialization_helper\n2. MISSING_WORKER_CONTRACT — ABSURD worker that lacks absurd_worker_contracts.py validation\n3. SLOP — any function >10× PocketFlow (~100 LOC), i.e. >1000 LOC\n4. MISSING_RECEIPT — script claims completion but writes no receipt to 05_OUTPUTS/\n5. AMBIENT_GRAPH_TRUTH — script constructs \"canonical\" graph facts in memory then persists\n   without the promotion gate\n\nReturn JSON only, no prose:\n{\n  \"violations\": [\n    {\"law\": \"RAW_GRAPH_WRITE|MISSING_WORKER_CONTRACT|SLOP|MISSING_RECEIPT|AMBIENT_GRAPH_TRUTH\",\n     \"line\": <int or null>, \"detail\": \"<one sentence>\"}\n  ],\n  \"verdict\": \"CLEAN\" | \"VIOLATIONS_FOUND\"\n}\n\nScript path: {path}\nScript content:\n---\n{content}\n---";
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "prompt" => {
            let max = input["max_chars"].as_u64().unwrap_or(6000) as usize;
            let content: String = text_of(input, "content")?.chars().take(max).collect();
            // Intended {path}/{content} substitution. Source
            // _LAW_PROMPT.format() crashes on its unescaped JSON braces
            // (KeyError) — port does the intended substitution, labelled.
            Ok(serde_json::json!({"prompt": LAW_PROMPT
                .replace("{path}", &text_of(input, "path")?)
                .replace("{content}", &content)}))
        }
        "parse_response" => {
            // _call_groq fence strip + json.loads; PARSE_ERROR on failure.
            let mut text = text_of(input, "text")?.trim().to_string();
            if text.starts_with("```") {
                text = text.split("```").nth(1).unwrap_or("").to_string();
                if text.starts_with("json") {
                    text = text[4..].to_string();
                }
            }
            match serde_json::from_str::<Value>(&text) {
                Ok(v) => Ok(v),
                Err(e) => Ok(serde_json::json!({"violations": [],
                    "verdict": "PARSE_ERROR", "error": e.to_string()})),
            }
        }
        "receipt" => {
            let findings = input["findings"]
                .as_array()
                .ok_or_else(|| err("findings array required"))?;
            let total: usize = findings
                .iter()
                .map(|f| f["violations"].as_array().map(|v| v.len()).unwrap_or(0))
                .sum();
            let clean = findings.iter().filter(|f| f["verdict"] == "CLEAN").count();
            Ok(serde_json::json!({
                "schema": "groq_hammer_audit_v1", "ts": input["ts"],
                "files_audited": findings.len(), "clean": clean,
                "violations_total": total,
                "model": input["model"].as_str().unwrap_or("llama-3.3-70b-versatile"),
                "findings": findings,
                "status": if total == 0 { "PASS" } else { "VIOLATIONS_FOUND" },
                "exit_code": if total == 0 { 0 } else { 4 }}))
        }
        "recent_filter" => {
            let existing = str_list(&input["existing"]).unwrap_or_default();
            let mut targets: Vec<String> = str_list(&input["changed"])?
                .into_iter()
                .filter(|p| p.starts_with("scripts/") && p.ends_with(".py"))
                .filter(|p| existing.contains(p))
                .collect();
            // Python set() then list: order unspecified; sorted here (labelled).
            targets.sort();
            targets.dedup();
            let max = input["max_files"].as_u64().unwrap_or(20) as usize;
            targets.truncate(max);
            Ok(serde_json::json!({"targets": targets}))
        }
        _ => Err(err(format!("unknown op {op}"))),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "hammer-audit".to_string(),
        codon: "ha".to_string(),
        version: "1.0.0".to_string(),
        description:
            "Reference Groq hammer audit law/receipt kernel (scripts/groq_hammer_audit.py port)"
                .to_string(),
        contracts: vec![
            Contract {
                op: "prompt".to_string(),
                description: "Law auditor prompt for one script".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["path", "content"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "parse_response".to_string(),
                description: "Parse auditor JSON response (fence strip)".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["text"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "receipt".to_string(),
                description: "Aggregate findings into audit receipt".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["findings", "ts"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "recent_filter".to_string(),
                description: "Filter changed paths to scripts/*.py existing".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["changed", "existing"]}),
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
