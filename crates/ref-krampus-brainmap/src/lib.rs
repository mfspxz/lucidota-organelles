//! ref-krampus-brainmap (codon `kb`) — exact port of
//! remote-migrations/diogenes/ALGOS/krampus_brainmap.py
//! (batch8 lane Z). ReadOnly, Proven.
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

/// Wave141: extended invisible set (variation selectors incl.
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
/// Wave141: name the actual JSON shape; missing vs null vs mistyped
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
/// Wave107: canonical identity (non-blank unpadded, <=4096 chars, no
/// control/invisible/bidi lookalikes).
fn canonical(s: &str) -> bool {
    !s.trim().is_empty()
        && s.trim() == s
        && s.chars().count() <= 4096
        && !s.chars().any(|c| c.is_control() || is_invisible(c))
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
fn ident(s: &str) -> bool {
    canonical(s)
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
#[allow(dead_code)]
fn matvec(w: &[Vec<f64>], x: &[f64]) -> Vec<f64> {
    w.iter()
        .map(|row| row.iter().zip(x).map(|(a, b)| a * b).sum())
        .collect()
}
#[allow(dead_code)]
fn matmul(a: &[Vec<f64>], b: &[Vec<f64>]) -> Vec<Vec<f64>> {
    a.iter()
        .map(|row| {
            (0..b.first().map_or(0, |r| r.len()))
                .map(|j| row.iter().zip(b).map(|(x, brow)| x * brow[j]).sum())
                .collect()
        })
        .collect()
}
#[allow(dead_code)]
fn transpose(a: &[Vec<f64>]) -> Vec<Vec<f64>> {
    (0..a.first().map_or(0, |r| r.len()))
        .map(|j| a.iter().map(|row| row[j]).collect())
        .collect()
}
#[allow(dead_code)]
fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

fn exact_f64(v: &Value) -> Option<f64> {
    if let Some(u) = v.as_u64() {
        if u > 9_007_199_254_740_992 {
            return None;
        }
    }
    if let Some(i) = v.as_i64() {
        if i.unsigned_abs() > 9_007_199_254_740_992 {
            return None;
        }
    }
    v.as_f64()
}

fn feature_value(v: &Value, k: &str) -> Result<f64, OrganelleError> {
    v.as_f64()
        .filter(|f| f.is_finite() && *f >= 0.0)
        .map(|f| f + 0.0)
        .ok_or_else(|| {
            err(format!(
                "{k}: expected non-negative finite number, got {}",
                shape(v)
            ))
        })
}
fn merge_into(
    dst: &mut serde_json::Map<String, Value>,
    src: &Value,
    section: &str,
) -> Result<(), OrganelleError> {
    let obj = src
        .as_object()
        .ok_or_else(|| err(format!("{section}: expected object, got {}", shape(src))))?;
    for (k, v) in obj {
        if !ident(k) {
            return Err(err(format!(
                "{section}: feature key must be canonical identity"
            )));
        }
        feature_value(v, &format!("{section}.{}", echo(k)))?;
        // Preserve the caller's exact number; only -0.0 normalizes.
        let value = if v.as_f64() == Some(0.0) && v.as_f64().unwrap().is_sign_negative() {
            serde_json::json!(0.0)
        } else {
            v.clone()
        };
        dst.insert(k.clone(), value);
    }
    Ok(())
}
fn feature_value_exact(v: &Value, k: &str) -> Result<f64, OrganelleError> {
    // Projection paths convert to f64: integers beyond 2^53 would round.
    // full_features preserves the caller's exact number and does not use this.
    exact_f64(v)
        .filter(|f| f.is_finite() && *f >= 0.0)
        .map(|f| f + 0.0)
        .ok_or_else(|| {
            err(format!(
                "{k}: expected non-negative finite exact number (integers within 2^53), got {}",
                shape(v)
            ))
        })
}
fn getf_in(m: &Value, k: &str, ctx: &str) -> Result<f64, OrganelleError> {
    match m.get(k) {
        None => Ok(0.0),
        Some(v) => feature_value_exact(v, &format!("{ctx}.{k}")),
    }
}
const MASTER_MAP: [(&str, &str); 24] = [
    ("visceral_ratio", "operator_visceral_ratio"),
    ("tech_ratio", "operator_tech_ratio"),
    ("legal_osint_ratio", "operator_legal_osint_ratio"),
    ("ledger_density", "operator_ledger_density"),
    ("recursion_score", "operator_recursion_score"),
    ("directive_ratio", "operator_directive_ratio"),
    ("target_density", "operator_target_density"),
    ("forensic_shield_ratio", "psyche_forensic_shield_ratio"),
    ("poetic_entropy", "psyche_poetic_entropy"),
    ("dissociative_index", "psyche_dissociative_index"),
    ("wrath_velocity", "psyche_wrath_velocity"),
    (
        "bureaucratic_weaponization_index",
        "resilience_bureaucratic_weaponization_index",
    ),
    (
        "resource_exhaustion_metric",
        "resilience_resource_exhaustion_metric",
    ),
    (
        "swarm_orchestration_density",
        "resilience_swarm_orchestration_density",
    ),
    (
        "logic_crucifixion_index",
        "resilience_logic_crucifixion_index",
    ),
    (
        "conspiracy_grounding_ratio",
        "resilience_conspiracy_grounding_ratio",
    ),
    ("chaotic_good_tax", "resilience_chaotic_good_tax"),
    ("corporate_grit_tension", "rainmaker_corporate_grit_tension"),
    ("countdown_density", "rainmaker_countdown_density"),
    (
        "asset_structuring_weight",
        "rainmaker_asset_structuring_weight",
    ),
    ("pitch_formatting_ratio", "rainmaker_pitch_formatting_ratio"),
    ("agent_symmetry_ratio", "telemetry_agent_symmetry_ratio"),
    ("protocol_discipline", "telemetry_protocol_discipline"),
    ("manic_velocity", "telemetry_manic_velocity"),
];
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "full_features" => {
            check_fields(
                input,
                &["operator", "psyche", "resilience", "rainmaker", "telemetry"],
            )?;
            // krampus_stickers extractors supplied as dicts, merged in
            // Python update() order: operator, psyche, resilience,
            // rainmaker, telemetry.
            // Count cap from shape before merging/cloning any section.
            let total_keys: usize = ["operator", "psyche", "resilience", "rainmaker", "telemetry"]
                .iter()
                .map(|key| {
                    input
                        .get(key)
                        .and_then(|s| s.as_object())
                        .map_or(0, |o| o.len())
                })
                .sum();
            if total_keys > 100_000 {
                return Err(err("features exceeds 100000 cap"));
            }
            // Wave107: total key text budget on borrowed keys, before
            // merging/cloning any section.
            let total_key_bytes: usize =
                ["operator", "psyche", "resilience", "rainmaker", "telemetry"]
                    .iter()
                    .map(|key| {
                        input
                            .get(key)
                            .and_then(|s| s.as_object())
                            .map_or(0, |o| o.keys().map(|k| k.len()).sum::<usize>())
                    })
                    .sum();
            if total_key_bytes > 10_000_000 {
                return Err(err("total feature key text exceeds 10000000 bytes"));
            }
            let mut out = serde_json::Map::new();
            let mut present = 0;
            for key in ["operator", "psyche", "resilience", "rainmaker", "telemetry"] {
                if let Some(section) = input.get(key) {
                    present += 1;
                    merge_into(&mut out, section, key)?;
                    if out.len() > 100_000 {
                        return Err(err("features exceeds 100000"));
                    }
                }
            }
            if present == 0 {
                return Err(err("at least one feature section required"));
            }
            Ok(serde_json::json!({"features": Value::Object(out)}))
        }
        "master_vector" => {
            check_fields(input, &["features", "text"])?;
            let mut blank_text = false;
            if let Some(t) = input.get("text") {
                let t = t
                    .as_str()
                    .ok_or_else(|| err(format!("text: expected string, got {}", shape(t))))?;
                if t.chars().count() > 1_000_000 {
                    return Err(err("text exceeds 1000000 chars"));
                }
                blank_text = t.trim().is_empty();
            }
            if blank_text && input.get("features").is_none() {
                return Ok(serde_json::json!({"master": {}}));
            }
            let f = field(input, "features")?;
            let fobj = f
                .as_object()
                .ok_or_else(|| err(format!("features: expected object, got {}", shape(f))))?;
            for (k, v) in fobj {
                if !MASTER_MAP.iter().any(|(_, src)| src == k) {
                    return Err(err(format!("unknown feature {}", echo(k))));
                }
                feature_value_exact(v, &format!("features.{}", echo(k)))?;
            }
            if blank_text {
                return Ok(serde_json::json!({"master": {}}));
            }
            let mut master = serde_json::Map::new();
            for (dst, src) in MASTER_MAP {
                master.insert(
                    dst.to_string(),
                    serde_json::json!(getf_in(f, src, "features")?),
                );
            }
            Ok(serde_json::json!({"master": Value::Object(master)}))
        }
        "brain_xyz" => {
            check_fields(input, &["master"])?;
            let m = field(input, "master")?;
            let mobj = m
                .as_object()
                .ok_or_else(|| err(format!("master: expected object, got {}", shape(m))))?;
            for (k, v) in mobj {
                if !MASTER_MAP.iter().any(|(dst, _)| dst == k) {
                    return Err(err(format!("unknown master feature {}", echo(k))));
                }
                feature_value_exact(v, &format!("master.{}", echo(k)))?;
            }
            let x = getf_in(m, "visceral_ratio", "master")? * 8.0
                + getf_in(m, "ledger_density", "master")? * 6.0
                + getf_in(m, "directive_ratio", "master")?.min(8.0) / 8.0
                + getf_in(m, "recursion_score", "master")? * 4.0;
            let y = getf_in(m, "forensic_shield_ratio", "master")? * 6.0
                + getf_in(m, "poetic_entropy", "master")? * 4.0
                + getf_in(m, "dissociative_index", "master")?.min(8.0) / 8.0
                + getf_in(m, "resource_exhaustion_metric", "master")? * 6.0
                + getf_in(m, "bureaucratic_weaponization_index", "master")? * 4.0;
            let z = getf_in(m, "corporate_grit_tension", "master")? * 6.0
                + getf_in(m, "countdown_density", "master")? * 6.0
                + getf_in(m, "asset_structuring_weight", "master")? * 4.0
                + getf_in(m, "swarm_orchestration_density", "master")? * 4.0
                + getf_in(m, "chaotic_good_tax", "master")? * 4.0
                + getf_in(m, "agent_symmetry_ratio", "master")? * 0.5
                + getf_in(m, "protocol_discipline", "master")? * 0.2
                + getf_in(m, "manic_velocity", "master")? * 0.4;
            if ![x, y, z].iter().all(|v| v.is_finite()) {
                return Err(err("brain projection overflowed finite range"));
            }
            Ok(serde_json::json!({"x": x + 0.0, "y": y + 0.0, "z": z + 0.0}))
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
        name: "krampus-brainmap".to_string(),
        codon: "kb".to_string(),
        version: "1.0.0".to_string(),
        description:
            "Reference Krampus brain-map projection organelle (ALGOS krampus_brainmap.py port)"
                .to_string(),
        contracts: vec![
            Contract {
                op: "full_features".to_string(),
                description: "Merge supplied extractor feature dicts in order".to_string(),
                input_schema: serde_json::json!({"type":"object","required":[],"additionalProperties":false,"properties":{"operator":{"description":"at least one feature section required; canonical feature keys; 10000000 total feature key text","type":"object","additionalProperties":{"type":"number","minimum":0}},"psyche":{"description":"at least one feature section required; canonical feature keys; 10000000 total feature key text","type":"object","additionalProperties":{"type":"number","minimum":0}},"resilience":{"description":"at least one feature section required; canonical feature keys; 10000000 total feature key text","type":"object","additionalProperties":{"type":"number","minimum":0}},"rainmaker":{"description":"at least one feature section required; canonical feature keys; 10000000 total feature key text","type":"object","additionalProperties":{"type":"number","minimum":0}},"telemetry":{"description":"at least one feature section required; canonical feature keys; 10000000 total feature key text","type":"object","additionalProperties":{"type":"number","minimum":0}}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "master_vector".to_string(),
                description: "20+ dim master vector from feature dict".to_string(),
                input_schema: serde_json::json!({"type":"object","required":[],"additionalProperties":false,"properties":{"features":{"description":"features required unless text is blank; known master source features only; integers within 2^53","type":"object","additionalProperties":{"type":"number","minimum":0}},"text":{"type":"string","maxLength":1000000}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "brain_xyz".to_string(),
                description: "3-axis projection of master vector".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["master"],"additionalProperties":false,"properties":{"master":{"description":"known master features only; integers within 2^53","type":"object","additionalProperties":{"type":"number","minimum":0}}}}),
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
