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

fn check_fields(input: &Value, allowed: &[&str]) -> Result<(), OrganelleError> {
    let obj = input
        .as_object()
        .ok_or_else(|| err("input must be an object"))?;
    for k in obj.keys() {
        if !allowed.contains(&k.as_str()) {
            let _ = k;
            return Err(err("unknown field"));
        }
    }
    Ok(())
}
fn padded(s: &str) -> bool {
    s.trim() != s
}
fn cap_str(s: &str, what: &str) -> Result<(), OrganelleError> {
    if s.chars().count() > 1_000_000 {
        return Err(err(format!("{what} exceeds 1000000 chars")));
    }
    Ok(())
}
fn ident_ok(s: &str) -> bool {
    // Wave110: C1/bidi/invisible lookalikes passed as distinct ids.
    !s.trim().is_empty()
        && !padded(s)
        && s.chars().count() <= 4096
        && !s.chars().any(|c| {
            c.is_control()
                || matches!(c, '\u{00ad}' | '\u{061c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2064}' | '\u{feff}')
        })
}
fn ident(v: Option<&Value>, what: &str) -> Result<String, OrganelleError> {
    let s = v
        .and_then(|x| x.as_str())
        .filter(|s| ident_ok(s))
        .ok_or_else(|| {
            err(format!(
                "{what} required (non-blank unpadded string <=4096 chars, no control characters)"
            ))
        })?;
    Ok(s.to_string())
}
fn budget(total: &mut usize, s: &str, what: &str) -> Result<(), OrganelleError> {
    *total = total.saturating_add(s.chars().count());
    if *total > 1_000_000 {
        return Err(err(format!("{what} exceed 1000000 total chars")));
    }
    Ok(())
}
fn flag_of(v: Option<&Value>) -> Result<&str, OrganelleError> {
    match v {
        None => Ok("SURE_MAYBE"),
        Some(f) => {
            // Wave110: unknown/lowercase flags silently scored as the
            // default impedance/pressure class.
            let s = f
                .as_str()
                .filter(|s| {
                    matches!(
                        *s,
                        "FACT" | "PROBABLE" | "POSSIBLE" | "BULLSHIT" | "SURE_MAYBE"
                    )
                })
                .ok_or_else(|| {
                    err("epistemic_flag must be FACT/PROBABLE/POSSIBLE/BULLSHIT/SURE_MAYBE")
                })?;
            Ok(s)
        }
    }
}
fn table_missing(input: &Value) -> Result<bool, OrganelleError> {
    match input.get("table_missing") {
        None => Ok(false),
        Some(v) => v.as_bool().ok_or_else(|| err("table_missing must be bool")),
    }
}
fn no_newline(s: &str, what: &str) -> Result<(), OrganelleError> {
    if s.contains('\n') || s.contains('\r') {
        return Err(err(format!("{what} must not contain newline")));
    }
    cap_str(s, what)
}

pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    let allowed: &[&str] = match op {
        "seismic" => &["rows", "root", "table_missing"],
        "triage" => &["events"],
        "triad" => &["claims", "compiled_at", "table_missing"],
        _ => return Err(OrganelleError::new("not_found", "unknown op")),
    };
    check_fields(input, allowed)?;
    match op {
        "seismic" => {
            let rows = input["rows"]
                .as_array()
                .ok_or_else(|| err("rows required"))?;
            if rows.len() > 100_000 {
                return Err(err("rows exceeds 100000 entries"));
            }
            // Validate root/rows before MISSING_TABLE/EMPTY bypasses:
            // malformed input must not be suppressed by those statuses.
            let root = ident(input.get("root"), "root")?;
            let missing = table_missing(input)?;
            let mut total_chars = 0usize;
            budget(&mut total_chars, &root, "row identities")?;
            let mut adj: std::collections::BTreeMap<String, Vec<(String, i64)>> =
                Default::default();
            for r in rows {
                check_fields(r, &["item_uuid", "parent_uuid", "detail"])
                    .map_err(|_| err("rows must be objects with known fields"))?;
                let u = ident(r.get("item_uuid"), "item_uuid")?;
                budget(&mut total_chars, &u, "row identities")?;
                let flag = match r.get("detail") {
                    None => "SURE_MAYBE",
                    Some(d) => {
                        check_fields(d, &["epistemic_flag"])
                            .map_err(|_| err("detail must be object with known fields"))?;
                        flag_of(d.get("epistemic_flag"))?
                    }
                };
                budget(&mut total_chars, flag, "row identities")?;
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
                        let vs_owned = ident(Some(v), "parent_uuid")?;
                        if vs_owned == u {
                            return Err(err("parent_uuid must differ from item_uuid"));
                        }
                        budget(&mut total_chars, &vs_owned, "row identities")?;
                        let vs = vs_owned.as_str();
                        adj.entry(u.clone())
                            .or_default()
                            .push((vs.to_string(), impedance));
                        adj.entry(vs.to_string()).or_default().push((u, impedance));
                    }
                }
            }
            if missing {
                return Ok(serde_json::json!({"status": "MISSING_TABLE",
                    "links_evaluated": 0}));
            }
            if rows.is_empty() {
                return Ok(serde_json::json!({"status": "EMPTY", "links_evaluated": 0}));
            }
            if !adj.contains_key(&root) {
                return Err(err("root must name a node in rows"));
            }
            // Dijkstra: velocity from minimum total stress, not first BFS visit
            let mut dist: std::collections::BTreeMap<String, i64> = Default::default();
            let mut heap: std::collections::BinaryHeap<std::cmp::Reverse<(i64, String)>> =
                Default::default();
            dist.insert(root.clone(), 0);
            heap.push(std::cmp::Reverse((0, root)));
            let mut velocities = serde_json::Map::new();
            let mut links = 0i64;
            // Wave110: hitting the link cap reported a plain propagated
            // status with partial velocities and no truncation mark.
            let mut truncated = false;
            while let Some(std::cmp::Reverse((stress, curr))) = heap.pop() {
                if dist.get(&curr) != Some(&stress) {
                    continue;
                }
                if links >= 10000 {
                    truncated = true;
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
                "truncated": truncated,
                "links_evaluated": links,
                "total_nodes_vibrated": velocities.len(),
                "wavefront_velocities": Value::Object(velocities)}))
        }
        "triage" => {
            let events = input["events"]
                .as_array()
                .ok_or_else(|| err("events required"))?;
            if events.len() > 100_000 {
                return Err(err("events exceeds 100000 entries"));
            }
            let mut pressure: std::collections::BTreeMap<String, i64> = Default::default();
            let mut total_chars = 0usize;
            for ev in events {
                check_fields(ev, &["voronoi_cell_id", "epistemic_flag"])
                    .map_err(|_| err("events must be objects with known fields"))?;
                let cell = ident(ev.get("voronoi_cell_id"), "voronoi_cell_id")?;
                budget(&mut total_chars, &cell, "event identities")?;
                let flag = flag_of(ev.get("epistemic_flag"))?;
                budget(&mut total_chars, flag, "event identities")?;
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
            if claims.len() > 100_000 {
                return Err(err("claims exceeds 100000 entries"));
            }
            // Validate compiled_at/claims before MISSING_TABLE/EMPTY.
            let compiled = ident(input.get("compiled_at"), "compiled_at")?;
            no_newline(&compiled, "compiled_at")?;
            let missing = table_missing(input)?;
            let mut total_chars = 0usize;
            budget(&mut total_chars, &compiled, "claim identities")?;
            let mut raw_chars = 0usize;
            let mut lines = vec![
                "LUCIDOTA CANONICAL TIME NARRATIVE DEPLOYED".to_string(),
                "=========================================".to_string(),
                format!("compiled_at_utc: {compiled}"),
                "outbound_application_state: draft_only".to_string(),
                String::new(),
            ];
            for (i, c) in claims.iter().enumerate() {
                check_fields(
                    c,
                    &[
                        "candidate_timestamp",
                        "evidence_source",
                        "trust_weight",
                        "raw_evidence",
                    ],
                )
                .map_err(|_| err("claims must be objects with known fields"))?;
                let ts_owned = ident(c.get("candidate_timestamp"), "candidate_timestamp")?;
                no_newline(&ts_owned, "candidate_timestamp")?;
                budget(&mut total_chars, &ts_owned, "claim identities")?;
                let ts = ts_owned.as_str();
                let source_owned = ident(c.get("evidence_source"), "evidence_source")?;
                no_newline(&source_owned, "evidence_source")?;
                budget(&mut total_chars, &source_owned, "claim identities")?;
                let source = source_owned.as_str();
                let weight = c["trust_weight"]
                    .as_f64()
                    .filter(|w| (0.0..=1.0).contains(w))
                    .ok_or_else(|| err("trust_weight must be number in [0,1]"))?;
                let raw_str = c["raw_evidence"]
                    .as_str()
                    .ok_or_else(|| err("raw_evidence required (string)"))?;
                no_newline(raw_str, "raw_evidence")?;
                // Wave110: control/bidi bytes and blank evidence were
                // embedded verbatim in the compiled lines.
                if raw_str.trim().is_empty()
                    || raw_str.chars().any(|ch| {
                        (ch.is_control() && ch != '\t')
                            || matches!(ch, '\u{00ad}' | '\u{061c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2064}' | '\u{feff}')
                    })
                {
                    return Err(err(
                        "raw_evidence must be non-blank, no control/bidi characters",
                    ));
                }
                budget(&mut raw_chars, raw_str, "raw_evidence")?;
                let raw_full = raw_str.trim();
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
            if missing {
                return Ok(serde_json::json!({"status": "MISSING_TABLE",
                    "lines_compiled": 0}));
            }
            if claims.is_empty() {
                return Ok(serde_json::json!({"status": "EMPTY", "lines_compiled": 0}));
            }
            Ok(serde_json::json!({"status": "FACT_SNAPSHOT_WRITTEN",
                "lines_compiled": lines.len(), "lines": lines,
                "output_path": "05_OUTPUTS/chaotic_sprint/CHRONO_TRIAD_NARRATIVE_OUTPUT.txt"}))
        }
        _ => unreachable!("op checked above"),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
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
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["rows","root"],"properties":{"rows":{"type":"array","maxItems":100000,"items":{"type":"object","additionalProperties":false,"required":["item_uuid"],"properties":{"item_uuid":{"type":"string","minLength":1,"maxLength":4096},"parent_uuid":{"type":"string","minLength":1,"maxLength":4096},"detail":{"type":"object","additionalProperties":false,"properties":{"epistemic_flag":{"type":"string","enum":["FACT","PROBABLE","POSSIBLE","BULLSHIT","SURE_MAYBE"]}}}}}},"root":{"type":"string","minLength":1,"maxLength":4096},"table_missing":{"type":"boolean","default":false}}}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "triage".to_string(),
                description: "Fluidic triage pressure cells over event stream".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["events"],"properties":{"events":{"type":"array","maxItems":100000,"items":{"type":"object","additionalProperties":false,"required":["voronoi_cell_id"],"properties":{"voronoi_cell_id":{"type":"string","minLength":1,"maxLength":4096},"epistemic_flag":{"type":"string","enum":["FACT","PROBABLE","POSSIBLE","BULLSHIT","SURE_MAYBE"]}}}}}}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "triad".to_string(),
                description: "Non-parametric triad narrative lines from claims".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["claims","compiled_at"],"properties":{"claims":{"type":"array","maxItems":100000,"items":{"type":"object","additionalProperties":false,"required":["candidate_timestamp","evidence_source","trust_weight","raw_evidence"],"properties":{"candidate_timestamp":{"type":"string","minLength":1,"maxLength":4096},"evidence_source":{"type":"string","minLength":1,"maxLength":4096},"trust_weight":{"type":"number","minimum":0,"maximum":1.0},"raw_evidence":{"type":"string","minLength":1,"maxLength":1000000}}}},"compiled_at":{"type":"string","minLength":1,"maxLength":4096},"table_missing":{"type":"boolean","default":false}}}),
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
