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
/// Wave148: extended invisible set (variation selectors incl.
/// supplement, tag chars, Hangul fillers, grapheme joiner, braille
/// blank, ...) — the earlier set leaked these through error echoes
/// and identity checks; truncation is marked with U+2026.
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
/// Wave148: name the actual JSON shape; missing vs null vs mistyped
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
fn identity_ok(s: &str) -> bool {
    // Wave109: control-only check let bidi/invisible lookalikes through
    // as distinct candidate/family/license identities.
    s.chars().count() <= 4096 && !s.chars().any(|c| c.is_control() || is_invisible(c))
}
/// Iterative passthrough budget: nodes/depth/total string+key chars.
fn budget_ok(v: &Value) -> bool {
    let (mut nodes, mut chars) = (0usize, 0usize);
    let mut stack: Vec<(&Value, usize)> = vec![(v, 0)];
    while let Some((cur, depth)) = stack.pop() {
        nodes += 1;
        if nodes > 100_000 || depth > 100 {
            return false;
        }
        match cur {
            Value::String(s) => chars += s.chars().count(),
            Value::Array(a) => stack.extend(a.iter().map(|x| (x, depth + 1))),
            Value::Object(o) => {
                for (k, x) in o {
                    chars += k.chars().count();
                    stack.push((x, depth + 1));
                }
            }
            _ => {}
        }
        if chars > 1_000_000 {
            return false;
        }
    }
    true
}
fn aggregate_ok(list: &[Value]) -> bool {
    // Wave109: per-candidate caps but no aggregate; report clones every
    // candidate's notes/evidence (20 x 600k-char notes passed).
    let (mut nodes, mut chars) = (0usize, 0usize);
    let mut stack: Vec<&Value> = list.iter().collect();
    while let Some(cur) = stack.pop() {
        nodes += 1;
        if nodes > 1_000_000 {
            return false;
        }
        match cur {
            Value::String(s) => chars += s.chars().count(),
            Value::Array(a) => stack.extend(a.iter()),
            Value::Object(o) => {
                for (k, x) in o {
                    chars += k.chars().count();
                    stack.push(x);
                }
            }
            _ => {}
        }
        if chars > 10_000_000 {
            return false;
        }
    }
    true
}
fn substantive(v: &Value) -> bool {
    let mut stack: Vec<&Value> = vec![v];
    while let Some(cur) = stack.pop() {
        match cur {
            Value::String(s) if !s.trim().is_empty() => return true,
            Value::Number(n) if n.as_f64().map(|f| f != 0.0).unwrap_or(false) => return true,
            Value::Bool(true) => return true,
            Value::Array(a) => stack.extend(a.iter()),
            Value::Object(o) => stack.extend(o.values()),
            _ => {}
        }
    }
    false
}
fn enforce(candidate: &Value) -> Result<Vec<String>, OrganelleError> {
    if !candidate.is_object() {
        return Err(err(format!(
            "candidate must be an object, got {}",
            shape(candidate)
        )));
    }
    check_fields(
        candidate,
        &[
            "candidate_key",
            "family",
            "notes",
            "classification",
            "display_name",
            "license_id",
            "source_uri",
            "fast_path_compatible",
            "benchmark_required",
            "benchmark_evidence",
        ],
    )?;
    // field types/bounds (optionals included) before key/classification semantics
    for key in [
        "candidate_key",
        "family",
        "classification",
        "display_name",
        "license_id",
        "source_uri",
    ] {
        if let Some(v) = candidate.get(key) {
            if !v.is_string() || !v.as_str().map(identity_ok).unwrap_or(false) {
                return Err(err(format!(
                    "{key} must be a string <=4096 chars, no control characters, got {}",
                    shape(v)
                )));
            }
        }
    }
    // Wave109: present-but-blank/padded family/display/license/source
    // were distinct identities (empty license_id reported as "" not
    // "unknown").
    for key in ["family", "display_name", "license_id", "source_uri"] {
        if let Some(v) = candidate.get(key) {
            let t = v.as_str().unwrap_or("");
            if t.trim().is_empty() || t.trim() != t {
                return Err(err(format!("{key} must be non-blank and unpadded")));
            }
        }
    }
    if let Some(v) = candidate.get("notes") {
        if !v.is_string()
            || v.as_str()
                .map(|s| s.chars().count() > 1_000_000)
                .unwrap_or(false)
        {
            return Err(err(format!(
                "notes must be a string <= 1000000 chars, got {}",
                shape(v)
            )));
        }
    }
    for key in ["fast_path_compatible", "benchmark_required"] {
        if let Some(v) = candidate.get(key) {
            if !v.is_boolean() {
                return Err(err(format!("{key} must be a boolean, got {}", shape(v))));
            }
        }
    }
    if let Some(ev) = candidate.get("benchmark_evidence") {
        match ev {
            Value::Null | Value::String(_) | Value::Array(_) | Value::Object(_) => {}
            _ => {
                return Err(err(format!(
                    "benchmark_evidence must be a string, array, object, or null, got {}",
                    shape(ev)
                )))
            }
        }
        if !budget_ok(ev) {
            return Err(err(
                "benchmark_evidence exceeds budget (100000 nodes, depth 100, 1000000 chars)",
            ));
        }
    }
    for key in ["candidate_key", "classification"] {
        field(candidate, key)?;
    }
    let key0 = candidate["candidate_key"].as_str().unwrap_or("");
    if key0.trim().is_empty() || key0.trim() != key0 {
        return Err(err("candidate_key must be non-blank and unpadded"));
    }
    if !CLASSIFICATIONS.contains(&candidate["classification"].as_str().unwrap_or("")) {
        return Err(err("classification must be a known classification"));
    }
    let mut findings = Vec::new();
    let key = candidate["candidate_key"].as_str().unwrap_or("");
    let family = candidate["family"].as_str().unwrap_or("");
    let notes = candidate["notes"].as_str().unwrap_or("");
    // Wave109: scan covered key+family only; display_name evaded it.
    // Wave148: notes evaded it too — a candidate described only in
    // notes as standard LoRA/QLoRA was clean.
    let display = candidate["display_name"].as_str().unwrap_or("");
    let kf = format!("{key} {family} {display} {notes}");
    // re standard.*lora|peft|qlora (case-insensitive, . excludes newline)
    let standard_lora = kf.to_lowercase().split('\n').any(|line| {
        line.find("standard")
            .map(|i| line[i..].contains("lora"))
            .unwrap_or(false)
    });
    let evidence_missing = !substantive(&candidate["benchmark_evidence"]);
    // Wave148: finding text says "unless benchmark proves hot-path
    // safety" but fired even with substantive evidence present.
    if (standard_lora || contains_ci(&kf, "peft") || contains_ci(&kf, "qlora"))
        && (candidate["classification"].as_str() != Some("unsafe_for_fastpath")
            || candidate["fast_path_compatible"].as_bool().unwrap_or(false))
        && evidence_missing
    {
        findings.push("STANDARD_LORA_RULE_VIOLATION: normal PEFT/QLoRA must be unsafe_for_fastpath unless benchmark proves hot-path safety".into());
    }
    // Wave109: fp-16/float16 spellings evaded the substring scan, and the
    // finding fired even with substantive evidence present.
    // Wave148: fp_16/float_32 spellings and display_name evaded it;
    // scan the same descriptive haystack with separators removed.
    let squashed: String = kf
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect();
    if ["fp16", "float16", "fp32", "float32", "halfprecision"]
        .iter()
        .any(|p| squashed.contains(p))
        && candidate["fast_path_compatible"].as_bool().unwrap_or(false)
        && evidence_missing
    {
        findings.push("FP_HOTPATH_CONFLICT: FP16/FP32 adapter note cannot be fast_path_compatible without benchmark evidence".into());
    }
    if candidate["fast_path_compatible"].as_bool().unwrap_or(false)
        && candidate["benchmark_required"].as_bool().unwrap_or(false)
        && evidence_missing
    {
        findings.push("FAST_PATH_CLAIM_NEEDS_BENCHMARK_EVIDENCE".into());
    }
    Ok(findings)
}
fn vendors(input: &Value) -> Result<&Vec<Value>, OrganelleError> {
    let manifest = field(input, "manifest")?;
    if !manifest.is_object() {
        return Err(err(format!(
            "manifest must be an object, got {}",
            shape(manifest)
        )));
    }
    check_fields(manifest, &["vendors", "fast_path_contract"])?;
    let vendors_v = field(manifest, "vendors")?;
    let list = vendors_v.as_array().ok_or_else(|| {
        err(format!(
            "vendors must be an array, got {}",
            shape(vendors_v)
        ))
    })?;
    if list.len() > 100_000 {
        return Err(err("manifest.vendors exceeds 100000 entries"));
    }
    if !aggregate_ok(list) {
        return Err(err(
            "manifest.vendors aggregate exceeds budget (1000000 nodes, 10000000 chars)",
        ));
    }
    // Wave109: contract budget was checked in report but not validate.
    if let Some(contract) = manifest.get("fast_path_contract") {
        if !budget_ok(contract) {
            return Err(err(
                "fast_path_contract exceeds budget (100000 nodes, depth 100, 1000000 chars)",
            ));
        }
    }
    let mut seen = std::collections::HashSet::new();
    for (i, c) in list.iter().enumerate() {
        enforce(c).map_err(|e| err(format!("vendors[{i}]: {}", e.message)))?;
        let k = c["candidate_key"].as_str().unwrap_or("");
        if !seen.insert(k.to_string()) {
            return Err(err(format!("duplicate candidate_key {}", echo(k))));
        }
    }
    Ok(list)
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "enforce" => {
            check_fields(input, &["candidate"])?;
            Ok(serde_json::json!({"findings":
            enforce(field(input, "candidate")?)?}))
        }
        "validate_manifest" => {
            check_fields(input, &["manifest"])?;
            let list = vendors(input)?;
            Ok(serde_json::json!({"valid": true, "vendors": list.len()}))
        }
        "report" => {
            check_fields(input, &["manifest", "local_hits", "root", "created_at"])?;
            // optionals validated before the manifest
            for key in ["created_at", "root"] {
                if let Some(v) = input.get(key) {
                    if !v.is_string() || !v.as_str().map(identity_ok).unwrap_or(false) {
                        return Err(err(format!(
                            "{key} must be a string <=4096 chars, no control characters, got {}",
                            shape(v)
                        )));
                    }
                }
            }
            let hits: &[Value] = match input.get("local_hits") {
                None => &[],
                Some(v) => {
                    let a = v.as_array().ok_or_else(|| {
                        err(format!("local_hits must be an array, got {}", shape(v)))
                    })?;
                    if a.len() > 100_000 {
                        return Err(err("local_hits exceeds 100000 entries"));
                    }
                    if !budget_ok(v) {
                        return Err(err(
                            "local_hits exceeds budget (100000 nodes, depth 100, 1000000 chars)",
                        ));
                    }
                    a
                }
            };
            if let Some(contract) = input["manifest"].get("fast_path_contract") {
                if !budget_ok(contract) {
                    return Err(err(
                        "fast_path_contract exceeds budget (100000 nodes, depth 100, 1000000 chars)",
                    ));
                }
            }
            let list = vendors(input)?;
            let mut summary = serde_json::Map::new();
            let mut sorted = CLASSIFICATIONS;
            sorted.sort();
            for c in sorted {
                summary.insert(c.into(), serde_json::json!(0));
            }
            let mut candidates = Vec::new();
            let mut violations = Vec::new();
            for candidate in list {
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
        _ => Err(OrganelleError::not_found(format!(
            "unknown op {}",
            echo(op)
        ))),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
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
                input_schema: serde_json::json!({"type":"object","description":"rule scan covers notes display_name family candidate_key; extended invisible identity rejected; substantive benchmark evidence suppresses fast-path findings","additionalProperties":false,"required":["candidate"],"properties":{"candidate":{"type":"object","additionalProperties":false,"required":["candidate_key","classification"],"properties":{"candidate_key":{"type":"string","minLength":1,"maxLength":4096},"family":{"type":"string","minLength":1,"maxLength":4096},"display_name":{"type":"string","minLength":1,"maxLength":4096},"license_id":{"type":"string","minLength":1,"maxLength":4096},"source_uri":{"type":"string","minLength":1,"maxLength":4096},"notes":{"type":"string","maxLength":1000000},"classification":{"type":"string","enum":["usable_now","research_only","needs_conversion","unsafe_for_fastpath","unsupported"]},"fast_path_compatible":{"type":"boolean"},"benchmark_required":{"type":"boolean"},"benchmark_evidence":{}}}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "validate_manifest".to_string(),
                description: "Validate vendor classifications".to_string(),
                input_schema: serde_json::json!({"type":"object","description":"duplicate candidate_key rejected; vendors aggregate budget 1000000 nodes 10000000 chars; extended invisible identity rejected","additionalProperties":false,"required":["manifest"],"properties":{"manifest":{"type":"object","additionalProperties":false,"required":["vendors"],"properties":{"vendors":{"type":"array","maxItems":100000,"items":{"type":"object","additionalProperties":false,"required":["candidate_key","classification"],"properties":{"candidate_key":{"type":"string","minLength":1,"maxLength":4096},"family":{"type":"string","minLength":1,"maxLength":4096},"display_name":{"type":"string","minLength":1,"maxLength":4096},"license_id":{"type":"string","minLength":1,"maxLength":4096},"source_uri":{"type":"string","minLength":1,"maxLength":4096},"notes":{"type":"string","maxLength":1000000},"classification":{"type":"string","enum":["usable_now","research_only","needs_conversion","unsafe_for_fastpath","unsupported"]},"fast_path_compatible":{"type":"boolean"},"benchmark_required":{"type":"boolean"},"benchmark_evidence":{}}}},"fast_path_contract":{}}}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "report".to_string(),
                description: "Build audit report (hits supplied)".to_string(),
                input_schema: serde_json::json!({"type":"object","description":"local_hits capped at 100000; duplicate candidate_key rejected; substantive benchmark evidence suppresses fast-path findings; rule scan covers notes","additionalProperties":false,"required":["manifest"],"properties":{"manifest":{"type":"object","additionalProperties":false,"required":["vendors"],"properties":{"vendors":{"type":"array","maxItems":100000,"items":{"type":"object","additionalProperties":false,"required":["candidate_key","classification"],"properties":{"candidate_key":{"type":"string","minLength":1,"maxLength":4096},"family":{"type":"string","minLength":1,"maxLength":4096},"display_name":{"type":"string","minLength":1,"maxLength":4096},"license_id":{"type":"string","minLength":1,"maxLength":4096},"source_uri":{"type":"string","minLength":1,"maxLength":4096},"notes":{"type":"string","maxLength":1000000},"classification":{"type":"string","enum":["usable_now","research_only","needs_conversion","unsafe_for_fastpath","unsupported"]},"fast_path_compatible":{"type":"boolean"},"benchmark_required":{"type":"boolean"},"benchmark_evidence":{}}}},"fast_path_contract":{}}},"local_hits":{"type":"array","maxItems":100000},"root":{"type":"string","maxLength":4096},"created_at":{"type":"string","maxLength":4096}}}),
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
