//! ref-lens-audit (codon `ta`) — exact port of
//! remote-migrations/diogenes/ALGOS/ternary_lens_audit.py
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

const CLASSIFICATIONS: [&str; 5] = [
    "usable_now",
    "research_only",
    "needs_conversion",
    "unsafe_for_fastpath",
    "unsupported",
];
fn contains_ci(hay: &str, needle: &str) -> bool {
    hay.to_lowercase().contains(&needle.to_lowercase())
}
fn enforce(candidate: &Value) -> Result<Vec<String>, OrganelleError> {
    if !candidate.is_object() {
        return Err(err("candidate must be an object"));
    }
    for key in [
        "candidate_key",
        "family",
        "notes",
        "classification",
        "display_name",
        "license_id",
        "source_uri",
    ] {
        if let Some(v) = candidate.get(key) {
            if !v.is_string() {
                return Err(err(format!("{key} must be a string")));
            }
        }
    }
    for key in ["fast_path_compatible", "benchmark_required"] {
        if let Some(v) = candidate.get(key) {
            if !v.is_boolean() {
                return Err(err(format!("{key} must be a boolean")));
            }
        }
    }
    let mut findings = Vec::new();
    let key = candidate["candidate_key"].as_str().unwrap_or("");
    let family = candidate["family"].as_str().unwrap_or("");
    let notes = candidate["notes"].as_str().unwrap_or("");
    let kf = format!("{key} {family}");
    // re standard.*lora|peft|qlora (case-insensitive, . excludes newline)
    let standard_lora = kf.to_lowercase().split('\n').any(|line| {
        line.find("standard")
            .map(|i| line[i..].contains("lora"))
            .unwrap_or(false)
    });
    if (standard_lora || contains_ci(&kf, "peft") || contains_ci(&kf, "qlora"))
        && (candidate["classification"].as_str() != Some("unsafe_for_fastpath")
            || candidate["fast_path_compatible"].as_bool().unwrap_or(false))
    {
        findings.push("STANDARD_LORA_RULE_VIOLATION: normal PEFT/QLoRA must be unsafe_for_fastpath unless benchmark proves hot-path safety".into());
    }
    if (contains_ci(notes, "fp16") || contains_ci(notes, "fp32"))
        && candidate["fast_path_compatible"].as_bool().unwrap_or(false)
    {
        findings.push("FP_HOTPATH_CONFLICT: FP16/FP32 adapter note cannot be fast_path_compatible without benchmark evidence".into());
    }
    let evidence_missing = matches!(
        &candidate["benchmark_evidence"],
        Value::Null | Value::Bool(false)
    ) || candidate["benchmark_evidence"].as_str() == Some("")
        || candidate["benchmark_evidence"]
            .as_array()
            .map(|a| a.is_empty())
            .unwrap_or(false)
        || candidate["benchmark_evidence"]
            .as_object()
            .map(|o| o.is_empty())
            .unwrap_or(false)
        || candidate["benchmark_evidence"].as_i64() == Some(0)
        || candidate["benchmark_evidence"].as_f64() == Some(0.0);
    if candidate["fast_path_compatible"].as_bool().unwrap_or(false)
        && candidate["benchmark_required"].as_bool().unwrap_or(false)
        && evidence_missing
    {
        findings.push("FAST_PATH_CLAIM_NEEDS_BENCHMARK_EVIDENCE".into());
    }
    Ok(findings)
}
fn vendors(input: &Value) -> Result<Vec<Value>, OrganelleError> {
    let manifest = input
        .get("manifest")
        .filter(|m| m.is_object())
        .ok_or_else(|| err("manifest object required"))?;
    let list = manifest["vendors"]
        .as_array()
        .cloned()
        .ok_or_else(|| err("manifest.vendors array required"))?;
    for c in &list {
        let class = c["classification"].as_str().unwrap_or("");
        if !CLASSIFICATIONS.contains(&class) {
            return Err(err(format!(
                "invalid classification {class:?} for {}",
                c["candidate_key"].as_str().unwrap_or("")
            )));
        }
    }
    Ok(list)
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "enforce" => Ok(serde_json::json!({"findings":
            enforce(input.get("candidate")
                .ok_or_else(|| err("candidate required"))?)?})),
        "validate_manifest" => {
            let list = vendors(input)?;
            Ok(serde_json::json!({"valid": true, "vendors": list.len()}))
        }
        "report" => {
            let list = vendors(input)?;
            let mut summary = serde_json::Map::new();
            let mut sorted = CLASSIFICATIONS;
            sorted.sort();
            for c in sorted {
                summary.insert(c.into(), serde_json::json!(0));
            }
            let mut candidates = Vec::new();
            let mut violations = Vec::new();
            for candidate in &list {
                let findings = enforce(candidate)?;
                let class = candidate["classification"].as_str().unwrap();
                summary[class] = serde_json::json!(summary[class].as_i64().unwrap() + 1);
                if !findings.is_empty() {
                    violations.push(serde_json::json!({
                        "candidate_key": candidate["candidate_key"],
                        "findings": findings }));
                }
                candidates.push(serde_json::json!({
                    "candidate_key": candidate["candidate_key"],
                    "display_name": candidate["display_name"],
                    "family": candidate["family"],
                    "classification": class,
                    "fast_path_compatible": candidate["fast_path_compatible"]
                        .as_bool().unwrap_or(false),
                    "benchmark_required": candidate["benchmark_required"]
                        .as_bool().unwrap_or(false),
                    "license_id": candidate["license_id"].as_str()
                        .unwrap_or("unknown"),
                    "source_uri": candidate["source_uri"].as_str().unwrap_or(""),
                    "notes": candidate["notes"].as_str().unwrap_or(""),
                    "audit_findings": findings }));
            }
            // scan_local filesystem walk supplied as local_hits
            for key in ["created_at", "root"] {
                if let Some(v) = input.get(key) {
                    if !v.is_string() {
                        return Err(err(format!("{key} must be a string")));
                    }
                }
            }
            let hits = match input.get("local_hits") {
                None => Vec::new(),
                Some(v) => v
                    .as_array()
                    .cloned()
                    .ok_or_else(|| err("local_hits must be an array"))?,
            };
            Ok(serde_json::json!({
                "schema": "lucidota.ternary_lab.lens_audit_report.v1",
                "created_at": input["created_at"].as_str().unwrap_or(""),
                "workstream": "Ternary Lens Lab",
                "separate_from_chrono_phase_c": true,
                "fast_path_contract": input["manifest"]["fast_path_contract"],
                "summary": Value::Object(summary),
                "hard_rule_violations": violations,
                "candidates": candidates,
                "local_reference_scan": {
                    "root": input["root"].as_str().unwrap_or(""),
                    "hit_count": hits.len(), "hits": hits },
                "next_actions": [
                    "Seed lucidota_ternary.lens_registry only after explicit execute/apply step.",
                    "Benchmark any adapter candidate before setting fast_path_compatible=true.",
                    "Build tiny Command Envelope Router backend before attempting general ternary LoRA."] }))
        }
        _ => Err(err(format!("unknown op {op}"))),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        index: 0,
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "lens-audit".to_string(),
        codon: "ta".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference ternary lens audit organelle (ALGOS ternary_lens_audit.py port)"
            .to_string(),
        contracts: vec![
            Contract {
                op: "enforce".to_string(),
                description: "Fast-path rule findings for a candidate".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["candidate"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "validate_manifest".to_string(),
                description: "Validate vendor classifications".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["manifest"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "report".to_string(),
                description: "Build audit report (hits supplied)".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["manifest"]}),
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
