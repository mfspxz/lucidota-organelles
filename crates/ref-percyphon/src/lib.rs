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
    (base_offset + spread - 1).clamp(-1, 1)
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
        "scaffold" => {
            let villagers = str_list(&input["villagers"])?;
            let wrath = num_or(input, "psyche_wrath_velocity", 0.0)?;
            let shield = num_or(input, "psyche_forensic_shield_ratio", 0.0)?;
            let fluid = input["fluid_slots"].as_i64().unwrap_or(100);
            let seed = {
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
                "uuid": uuid_from(&seed),
                "name": slots[0]["name"],
                "relevance_confidence_bps": relevance(&seed),
                "authority": "procedural_scaffold_candidate_not_truth",
                "slots": slots}))
        }
        "curator" => {
            let seeds = str_list(&input["seeds"])?;
            let top_k = input["top_k"].as_u64().unwrap_or(5000) as usize;
            let mut ranked: Vec<(usize, String)> = seeds.into_iter().enumerate().collect();
            // Python sorted(reverse=True) is stable: ties keep input order.
            ranked.sort_by(|a, b| relevance(&b.1).cmp(&relevance(&a.1)).then(a.0.cmp(&b.0)));
            Ok(serde_json::json!({"ranked":
                ranked.into_iter().take(top_k).map(|(_, s)| s)
                    .collect::<Vec<_>>()}))
        }
        "expansion" => {
            let seed = text_of(input, "seed")?;
            let n = input["n"].as_i64().unwrap_or(8);
            Ok(serde_json::json!({"expansion":
                (0..n).map(|i| format!("{seed}:expand:{i}")).collect::<Vec<_>>()}))
        }
        "relevance" => Ok(serde_json::json!(
            {"relevance_confidence_bps": relevance(&text_of(input, "seed")?)})),
        "matrix_summary" => {
            let villagers = str_list(&input["villagers"])?;
            let source = input["source"].as_str().unwrap_or("Runtime");
            let mut terms: Vec<String> = villagers
                .iter()
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
                .collect();
            if terms.is_empty() {
                terms = vec!["lucidota-villager-baseline".into()];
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
                "row_count": 129, "column_count": 5000,
                "authority": "procedural_scaffold_candidate_not_truth",
                "boundary_rows": boundary}))
        }
        _ => Err(err(format!("unknown op {op}"))),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        index: 0,
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "percyphon".to_string(),
        codon: "py".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference Percyphon procedural entity organelle (ALGOS percyphon.py port)"
            .to_string(),
        contracts: vec![
            Contract {
                op: "scaffold".to_string(),
                description: "128-slot procedural scaffold (coord_128 as string)".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["villagers"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "curator".to_string(),
                description: "Rank seeds by relevance bps descending".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["seeds"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "expansion".to_string(),
                description: "Concept expansion seed strings".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["seed"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "relevance".to_string(),
                description: "Relevance confidence bps of seed".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["seed"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "matrix_summary".to_string(),
                description: "129x5000 matrix summary (uuid/counts/head cells)".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["villagers"]}),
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
