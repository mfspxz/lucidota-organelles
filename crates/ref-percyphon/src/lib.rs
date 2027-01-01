//! ref-percyphon (codon `py`) — exact port of
//! remote-migrations/diogenes/ALGOS/percyphon.py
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

/// Wave145: extended invisible set (variation selectors incl.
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
/// Wave145: name the actual JSON shape; missing vs null vs mistyped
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

fn exact(v: &Value) -> Option<f64> {
    // Integer magnitude compared before f64 conversion: integers beyond
    // 2^53 would silently round through as_f64.
    if let Some(u) = v.as_u64() {
        if u > 9_007_199_254_740_992 {
            return None;
        }
        return Some(u as f64);
    }
    if let Some(i) = v.as_i64() {
        if i.unsigned_abs() > 9_007_199_254_740_992 {
            return None;
        }
        return Some(i as f64);
    }
    v.as_f64()
}
#[allow(dead_code)]
fn f64_list(v: &Value) -> Result<Vec<f64>, OrganelleError> {
    v.as_array()
        .ok_or_else(|| err("number array required"))?
        .iter()
        .map(|x| {
            exact(x)
                .filter(|f| f.is_finite())
                .ok_or_else(|| err("finite numbers required"))
        })
        .collect()
}
#[allow(dead_code)]
fn num(input: &Value, key: &str) -> Result<f64, OrganelleError> {
    let v = field(input, key)?;
    exact(v).filter(|f| f.is_finite()).ok_or_else(|| {
        err(format!(
            "{key} must be a finite number (integers within 2^53), got {}",
            shape(v)
        ))
    })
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
fn str_list_named(v: &Value, name: &str) -> Result<Vec<String>, OrganelleError> {
    let a = v
        .as_array()
        .ok_or_else(|| err(format!("{name} must be an array, got {}", shape(v))))?;
    if a.len() > 100_000 {
        return Err(err("string array exceeds 100000 entries"));
    }
    // Total identity budget on borrowed entries, before cloning.
    let total_chars: usize = a
        .iter()
        .filter_map(|x| x.as_str())
        .map(|s| s.chars().count())
        .sum();
    if total_chars > 1_000_000 {
        return Err(err("string array exceeds 1000000 total chars"));
    }
    a.iter()
        .enumerate()
        .map(|(i, x)| {
            x.as_str()
                .filter(|s| s.chars().count() <= 1_000_000)
                .map(String::from)
                .ok_or_else(|| {
                    err(format!(
                        "{name}[{i}] must be a string <=1000000 chars, got {}",
                        shape(x)
                    ))
                })
        })
        .collect()
}
#[allow(dead_code)]
fn str_list(v: &Value) -> Result<Vec<String>, OrganelleError> {
    str_list_named(v, "value")
}
fn clean(s: &str, what: &str) -> Result<(), OrganelleError> {
    if s.trim().is_empty() || s.trim() != s {
        return Err(err(format!("{what} must be non-blank and unpadded")));
    }
    // Wave112: bidi/invisible lookalikes accepted as distinct identities.
    if s.chars().count() > 4096 || s.chars().any(|c| c.is_control() || is_invisible(c)) {
        return Err(err(format!("{what} exceeds 4096 chars or has controls")));
    }
    Ok(())
}
fn opt_count(input: &Value, key: &str, default: i64) -> Result<i64, OrganelleError> {
    match input.get(key) {
        None => Ok(default),
        Some(v) => v
            .as_i64()
            .filter(|n| (0..=100_000).contains(n))
            .ok_or_else(|| {
                err(format!(
                    "{key} must be an integer in 0..=100000, got {}",
                    shape(v)
                ))
            }),
    }
}
#[allow(dead_code)]
fn text_of(input: &Value, key: &str) -> Result<String, OrganelleError> {
    let v = field(input, key)?;
    v.as_str()
        .map(String::from)
        .ok_or_else(|| err(format!("{key} must be a string, got {}", shape(v))))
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

fn sha256_hex(data: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(data.as_bytes());
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

const PERSONAS: [&str; 6] = [
    "ledger",
    "runner",
    "witness",
    "archivist",
    "carrier",
    "scribe",
];
fn uuid_from(seed: &str) -> String {
    let h = sha256_hex(seed);
    format!(
        "{}-{}-{}-{}-{}",
        &h[0..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..32]
    )
}
fn slot_name(seed: &str, idx: i64) -> (String, String, String) {
    let h = sha256_hex(&format!("{seed}:{idx}"));
    let name = format!(
        "Villager-{:04}",
        i64::from_str_radix(&h[0..6], 16).unwrap() % 5000
    );
    let alias = format!("Alias-{}", &h[6..10]);
    let persona = PERSONAS[(i64::from_str_radix(&h[10..12], 16).unwrap() % 6) as usize].to_string();
    (name, alias, persona)
}
fn ternary_state(seed: &str, idx: i64, base_offset: i64) -> i64 {
    let h = sha256_hex(&format!("{seed}:ternary:{idx}"));
    let spread = i64::from_str_radix(&h[0..2], 16).unwrap() % 3;
    // Wave112: saturated (wrath*100) as i64 overflowed base+spread-1.
    (base_offset.clamp(-2, 2) + spread - 1).clamp(-1, 1)
}
fn coord128(data: &str) -> String {
    // xxhash absent in estate env: sha256 fallback, first 16 bytes BE.
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(data.as_bytes());
    let d = h.finalize();
    u128::from_be_bytes(d[..16].try_into().unwrap()).to_string()
}
fn relevance(seed: &str) -> i64 {
    let h = sha256_hex(&format!("relevance:{seed}"));
    i64::from_str_radix(&h[0..4], 16).unwrap() % 10001
}
fn slot_json(
    idx: i64,
    seed_name: &str,
    seed: &str,
    ternary_base: i64,
    coord_key: &str,
    uuid_key: &str,
) -> Value {
    let (name, alias, persona) = slot_name(seed_name, idx);
    serde_json::json!({"slot_index": idx, "name": name, "alias": alias,
        "persona": persona, "uuid": uuid_from(uuid_key),
        "ternary_offset": ternary_state(seed, idx, ternary_base),
        "coord_128": coord128(coord_key)})
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "scaffold" => check_fields(
            input,
            &[
                "villagers",
                "psyche_wrath_velocity",
                "psyche_forensic_shield_ratio",
                "fluid_slots",
            ],
        )?,
        "curator" => check_fields(input, &["seeds", "top_k"])?,
        "expansion" => check_fields(input, &["seed", "n"])?,
        "relevance" => check_fields(input, &["seed"])?,
        "matrix_summary" => check_fields(input, &["villagers", "source"])?,
        _ => {
            return Err(OrganelleError::not_found(format!(
                "unknown op {}",
                echo(op)
            )))
        }
    }
    match op {
        "scaffold" => {
            // Optionals first: mistyped values masked by malformed villagers.
            let wrath = num_or(input, "psyche_wrath_velocity", 0.0)?;
            let shield = num_or(input, "psyche_forensic_shield_ratio", 0.0)?;
            let fluid = opt_count(input, "fluid_slots", 100)?;
            let villagers = str_list_named(field(input, "villagers")?, "villagers")?;
            for v in &villagers {
                clean(v, "villager")?;
            }
            // Wave145: duplicate villager identities inflated source_count.
            if villagers
                .iter()
                .collect::<std::collections::HashSet<_>>()
                .len()
                != villagers.len()
            {
                return Err(err("villagers must be unique"));
            }
            let seed = {
                let joined_len: usize = villagers.iter().take(5000).map(|v| v.len() + 1).sum();
                if joined_len > 1_000_001 {
                    return Err(err("joined seed exceeds 1000000 chars"));
                }
                let joined = villagers
                    .iter()
                    .take(5000)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join("|");
                if joined.is_empty() {
                    "lucidota-villager-baseline".into()
                } else {
                    joined
                }
            };
            // Wave112: seed hashed once per slot with no work cap.
            if (29 + fluid as usize).saturating_mul(seed.len()) > 50_000_000 {
                return Err(err("scaffold work exceeds cap"));
            }
            let mut slots = Vec::new();
            for idx in 1..30i64 {
                slots.push(slot_json(
                    idx,
                    &seed,
                    &seed,
                    (wrath * 100.0) as i64,
                    &format!("{seed}:coord:{idx}"),
                    &format!("{seed}:fixed:{idx}"),
                ));
            }
            for i in 0..fluid {
                let vref = if villagers.is_empty() {
                    seed.clone()
                } else {
                    villagers[(i as usize) % villagers.len()].clone()
                };
                let idx = 29 + i;
                slots.push(slot_json(
                    idx,
                    &format!("{seed}:{vref}"),
                    &seed,
                    (shield * 100.0) as i64,
                    &format!("{seed}:fluid:{i}:{vref}"),
                    &format!("{seed}:fluid:{idx}:{vref}"),
                ));
            }
            Ok(serde_json::json!({
                "schema": "lucidota.percyphon.scaffold.v1", "zero_vram": true,
                "seed": seed, "slot_count": slots.len(),
                "fluid_slot_count": slots.iter()
                    .filter(|s| s["slot_index"].as_i64().unwrap() >= 29).count(),
                "source_count": if villagers.is_empty() { 5000 }
                    else { villagers.len().min(5000) },
                // Wave112: >5000 villagers silently truncated.
                "truncated": villagers.len() > 5000,
                "uuid": uuid_from(&seed),
                "name": slots[0]["name"],
                "relevance_confidence_bps": relevance(&seed),
                "authority": "procedural_scaffold_candidate_not_truth",
                "slots": slots}))
        }
        "curator" => {
            let top_k = opt_count(input, "top_k", 5000)? as usize;
            let seeds = str_list_named(field(input, "seeds")?, "seeds")?;
            for s in &seeds {
                clean(s, "seed")?;
            }
            // Wave145: duplicate seed identities ranked twice.
            if seeds.iter().collect::<std::collections::HashSet<_>>().len() != seeds.len() {
                return Err(err("seeds must be unique"));
            }
            // Relevance precomputed once per seed (was per comparison).
            let mut ranked: Vec<(usize, String, i64)> = seeds
                .into_iter()
                .enumerate()
                .map(|(i, s)| {
                    let r = relevance(&s);
                    (i, s, r)
                })
                .collect();
            // Python sorted(reverse=True) is stable: ties keep input order.
            ranked.sort_by(|a, b| b.2.cmp(&a.2).then(a.0.cmp(&b.0)));
            let truncated = ranked.len() > top_k;
            Ok(serde_json::json!({"ranked":
                ranked.into_iter().take(top_k).map(|(_, s, _)| s)
                    .collect::<Vec<_>>(), "truncated": truncated}))
        }
        "expansion" => {
            let n = opt_count(input, "n", 8)?;
            let seed = text_of(input, "seed")?;
            clean(&seed, "seed")?;
            // Wave112: cap ignored the ":expand:{i}" suffix per entry.
            let total: usize = (0..n)
                .map(|i| seed.len() + ":expand:".len() + i.to_string().len())
                .sum();
            if total > 10_000_000 {
                return Err(err("expansion output exceeds 10000000 chars"));
            }
            Ok(serde_json::json!({"expansion":
                (0..n).map(|i| format!("{seed}:expand:{i}")).collect::<Vec<_>>()}))
        }
        "relevance" => {
            let seed = text_of(input, "seed")?;
            clean(&seed, "seed")?;
            if seed.chars().count() > 1_000_000 {
                return Err(err("seed exceeds 1000000 chars"));
            }
            Ok(serde_json::json!(
                {"relevance_confidence_bps": relevance(&seed)}))
        }
        "matrix_summary" => {
            // Optional source first: mistyped source masked by villagers.
            let source = match input.get("source") {
                None => "Runtime",
                Some(v) => v
                    .as_str()
                    .ok_or_else(|| err(format!("source must be a string, got {}", shape(v))))?,
            };
            clean(source, "source")?;
            let villagers = str_list_named(field(input, "villagers")?, "villagers")?;
            let mut terms: Vec<String> = villagers
                .iter()
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
                .collect();
            if terms.is_empty() {
                terms = vec!["lucidota-villager-baseline".into()];
            }
            // Wave112: matrix villagers skipped clean(); lookalike and
            // control identities entered the seed (padding trim pinned).
            if terms
                .iter()
                .any(|t| t.chars().any(|c| c.is_control() || is_invisible(c)))
            {
                return Err(err("villager identity has controls or lookalikes"));
            }
            let truncated = terms.len() > 5000;
            // Repeated-term seed length checked before building it
            // (one long term x 5000 columns was unbounded amplification).
            let seed_len: usize = (0..5000).map(|i| terms[i % terms.len()].len() + 1).sum();
            if seed_len > 1_000_001 {
                return Err(err("joined seed exceeds 1000000 chars"));
            }
            let seed_terms: Vec<String> = if terms.len() >= 5000 {
                terms[..5000].to_vec()
            } else {
                let mut out = terms.clone();
                while out.len() < 5000 {
                    out.extend(terms.iter().cloned());
                }
                out[..5000].to_vec()
            };
            let seed = seed_terms.join("|");
            let matrix_uuid = uuid_from(&format!("percyphon-matrix:{seed}"));
            // Boundary rows only: full 129x5000 stream hashes a ~75KB
            // seed per cell (48GB); summary computes first/last cells of
            // boundary rows (labelled composition).
            let mut boundary: Vec<Value> = Vec::new();
            for row_index in [1i64, 28, 29, 128, 129] {
                let (label, kind) = if row_index <= 28 {
                    (format!("identity_trunk_{row_index:03}"), "identity_trunk")
                } else if row_index <= 128 {
                    (
                        format!("procedural_engine_{:03}", row_index - 28),
                        "procedural_engine",
                    )
                } else {
                    ("interlock_summary".into(), "interlock_summary")
                };
                let row_seed = format!("{seed}:{row_index}:{kind}");
                let cell = |col: usize| {
                    let term = &seed_terms[col - 1];
                    format!(
                        "{term}:{}",
                        &sha256_hex(&format!("{row_seed}:{col}:{term}"))[..12]
                    )
                };
                boundary.push(serde_json::json!({"row_index": row_index,
                    "row_label": label, "row_kind": kind,
                    "first_cell": cell(1), "last_cell": cell(5000)}));
            }
            Ok(serde_json::json!({
                "schema": "lucidota.percyphon.matrix.v1", "zero_vram": true,
                "source": source, "seed": seed, "matrix_uuid": matrix_uuid,
                "row_count": 129, "column_count": 5000, "truncated": truncated,
                "authority": "procedural_scaffold_candidate_not_truth",
                "boundary_rows": boundary}))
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
        name: "percyphon".to_string(),
        codon: "py".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference Percyphon procedural entity organelle (ALGOS percyphon.py port)"
            .to_string(),
        contracts: vec![
            Contract {
                op: "scaffold".to_string(),
                description: "128-slot procedural scaffold (coord_128 as string); handler-enforced: canonical unique villagers, integers within 2^53".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["villagers"],"properties":{"villagers":{"type":"array","maxItems":100000,"items":{"type":"string","minLength":1,"maxLength":4096}},"psyche_wrath_velocity":{"type":"number","default":0},"psyche_forensic_shield_ratio":{"type":"number","default":0},"fluid_slots":{"type":"integer","minimum":0,"maximum":100000,"default":100}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "curator".to_string(),
                description: "Rank seeds by relevance bps descending; handler-enforced: canonical unique seeds, integers within 2^53".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["seeds"],"properties":{"seeds":{"type":"array","maxItems":100000,"items":{"type":"string","minLength":1,"maxLength":4096}},"top_k":{"type":"integer","minimum":0,"maximum":100000,"default":5000}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "expansion".to_string(),
                description: "Concept expansion seed strings; handler-enforced: canonical seed identity, 10000000 expansion output cap, integers within 2^53".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["seed"],"properties":{"seed":{"type":"string","minLength":1,"maxLength":4096},"n":{"type":"integer","minimum":0,"maximum":100000,"default":8}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "relevance".to_string(),
                description: "Relevance confidence bps of seed; handler-enforced: canonical seed identity".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["seed"],"properties":{"seed":{"type":"string","minLength":1,"maxLength":4096}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "matrix_summary".to_string(),
                description: "129x5000 matrix summary (uuid/counts/head cells); handler-enforced: canonical source identity, canonical villager identity".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["villagers"],"properties":{"villagers":{"type":"array","maxItems":100000,"items":{"type":"string","maxLength":1000000}},"source":{"type":"string","minLength":1,"maxLength":4096,"default":"Runtime"}}}),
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
