//! ref-omni-sprint (codon `om`) — exact port of
//! remote-migrations/diogenes/ALGOS/omni_chaotic_sprint.py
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

pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "seismic" => {
            let rows = input["rows"]
                .as_array()
                .ok_or_else(|| err("rows required"))?;
            if input["table_missing"].as_bool().unwrap_or(false) {
                return Ok(serde_json::json!({"status": "MISSING_TABLE",
                    "links_evaluated": 0}));
            }
            if rows.is_empty() {
                return Ok(serde_json::json!({"status": "EMPTY", "links_evaluated": 0}));
            }
            let mut adj: std::collections::BTreeMap<String, Vec<(String, i64)>> =
                Default::default();
            for r in rows {
                if !r.is_object() {
                    return Err(err("rows must be objects"));
                }
                let u = r["item_uuid"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| err("item_uuid required (non-empty string)"))?
                    .to_string();
                let flag = match r.get("detail") {
                    None => "SURE_MAYBE",
                    Some(d) => {
                        if !d.is_object() {
                            return Err(err("detail must be object"));
                        }
                        match d.get("epistemic_flag") {
                            None => "SURE_MAYBE",
                            Some(f) => f
                                .as_str()
                                .ok_or_else(|| err("epistemic_flag must be string"))?,
                        }
                    }
                };
                let impedance = if flag == "FACT" {
                    1
                } else if flag == "PROBABLE" {
                    50
                } else {
                    100
                };
                adj.entry(u.clone()).or_default();
                match r.get("parent_uuid") {
                    Some(Value::Null) | None => {}
                    Some(v) => {
                        let vs = v
                            .as_str()
                            .ok_or_else(|| err("parent_uuid must be string or null"))?;
                        adj.entry(u.clone())
                            .or_default()
                            .push((vs.to_string(), impedance));
                        adj.entry(vs.to_string()).or_default().push((u, impedance));
                    }
                }
            }
            let root = text_of(input, "root")?;
            // Dijkstra: velocity from minimum total stress, not first BFS visit
            let mut dist: std::collections::BTreeMap<String, i64> = Default::default();
            let mut heap: std::collections::BinaryHeap<std::cmp::Reverse<(i64, String)>> =
                Default::default();
            dist.insert(root.clone(), 0);
            heap.push(std::cmp::Reverse((0, root)));
            let mut velocities = serde_json::Map::new();
            let mut links = 0i64;
            while let Some(std::cmp::Reverse((stress, curr))) = heap.pop() {
                if dist.get(&curr) != Some(&stress) {
                    continue;
                }
                if links >= 10000 {
                    break;
                }
                velocities.insert(
                    curr.clone(),
                    serde_json::json!(1.0 / (stress as f64).max(1.0)),
                );
                links += 1;
                if let Some(nbs) = adj.get(&curr) {
                    for (nb, w) in nbs {
                        let nd = stress + w;
                        if nd < *dist.get(nb).unwrap_or(&i64::MAX) {
                            dist.insert(nb.clone(), nd);
                            heap.push(std::cmp::Reverse((nd, nb.clone())));
                        }
                    }
                }
            }
            Ok(serde_json::json!({"status": "FACT_SEISMIC_PROPAGATED",
                "links_evaluated": links,
                "total_nodes_vibrated": velocities.len(),
                "wavefront_velocities": Value::Object(velocities)}))
        }
        "triage" => {
            let events = input["events"]
                .as_array()
                .ok_or_else(|| err("events required"))?;
            let mut pressure: std::collections::BTreeMap<String, i64> = Default::default();
            for ev in events {
                if !ev.is_object() {
                    return Err(err("events must be objects"));
                }
                let cell = ev["voronoi_cell_id"]
                    .as_str()
                    .ok_or_else(|| err("voronoi_cell_id required (string)"))?
                    .to_string();
                let flag = match ev.get("epistemic_flag") {
                    None => "SURE_MAYBE",
                    Some(f) => f
                        .as_str()
                        .ok_or_else(|| err("epistemic_flag must be string"))?,
                };
                let inc = if flag == "BULLSHIT" {
                    10
                } else if flag == "POSSIBLE" {
                    2
                } else {
                    0
                };
                *pressure.entry(cell).or_insert(0) += inc;
            }
            let mut high: Vec<String> = pressure
                .iter()
                .filter(|(_, &v)| v > 50)
                .map(|(k, _)| k.clone())
                .collect();
            high.sort();
            Ok(serde_json::json!({"status": "FACT_HYDRAULIC_ROUTED",
                "total_pressure_cells_tracked": pressure.len(),
                "high_pressure_bottlenecks_bypassed": high,
                "pressure_cells": pressure,
                "memory_limit_applied": "1536MB"}))
        }
        "triad" => {
            let claims = input["claims"]
                .as_array()
                .ok_or_else(|| err("claims required"))?;
            if input["table_missing"].as_bool().unwrap_or(false) {
                return Ok(serde_json::json!({"status": "MISSING_TABLE",
                    "lines_compiled": 0}));
            }
            if claims.is_empty() {
                return Ok(serde_json::json!({"status": "EMPTY", "lines_compiled": 0}));
            }
            let mut lines = vec![
                "LUCIDOTA CANONICAL TIME NARRATIVE DEPLOYED".to_string(),
                "=========================================".to_string(),
                format!("compiled_at_utc: {}", text_of(input, "compiled_at")?),
                "outbound_application_state: draft_only".to_string(),
                String::new(),
            ];
            for (i, c) in claims.iter().enumerate() {
                if !c.is_object() {
                    return Err(err("claims must be objects"));
                }
                let ts = c["candidate_timestamp"]
                    .as_str()
                    .ok_or_else(|| err("candidate_timestamp required (string)"))?;
                let source = c["evidence_source"]
                    .as_str()
                    .ok_or_else(|| err("evidence_source required (string)"))?;
                let weight = c["trust_weight"]
                    .as_f64()
                    .filter(|w| (0.0..=1.0).contains(w))
                    .ok_or_else(|| err("trust_weight must be number in [0,1]"))?;
                let raw_full = c["raw_evidence"]
                    .as_str()
                    .ok_or_else(|| err("raw_evidence required (string)"))?
                    .trim();
                let raw: String = raw_full.chars().take(400).collect();
                let flag = if weight >= 0.99 {
                    "FACT"
                } else if weight >= 0.80 {
                    "PROBABLE"
                } else {
                    "POSSIBLE"
                };
                lines.push(format!(
                    "[{:04}] TIME_MARKER: {} // SOURCE: {} // EPISTEMIC_FLAG: {}\n       EVIDENCE_RAW: {}",
                    i + 1, ts, source, flag, raw));
            }
            Ok(serde_json::json!({"status": "FACT_SNAPSHOT_WRITTEN",
                "lines_compiled": lines.len(), "lines": lines,
                "output_path": "05_OUTPUTS/chaotic_sprint/CHRONO_TRIAD_NARRATIVE_OUTPUT.txt"}))
        }
        _ => Err(err(format!("unknown op {op}"))),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        index: 0,
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "omni-sprint".to_string(),
        codon: "om".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference chaotic omni sprint organelle (ALGOS omni_chaotic_sprint.py port)"
            .to_string(),
        contracts: vec![
            Contract {
                op: "seismic".to_string(),
                description: "Seismic ray trace BFS over supplied graph rows".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["rows", "root"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "triage".to_string(),
                description: "Fluidic triage pressure cells over event stream".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["events"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "triad".to_string(),
                description: "Non-parametric triad narrative lines from claims".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["claims", "compiled_at"]}),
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
