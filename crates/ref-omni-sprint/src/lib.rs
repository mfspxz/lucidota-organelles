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

fn type_name(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}
/// Wave148: extended invisibles (variation selectors, hangul/braille
/// fillers, grapheme joiner, NBSP-class spaces) passed as distinct ids
/// and leaked verbatim into echoed error messages.
fn invisible(c: char) -> bool {
    c.is_control()
        || matches!(c,
            '\u{00a0}' | '\u{00ad}' | '\u{034f}' | '\u{061c}' | '\u{115f}' | '\u{1160}'
            | '\u{1680}' | '\u{17b4}' | '\u{17b5}' | '\u{180b}'..='\u{180e}'
            | '\u{2000}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{202f}'
            | '\u{205f}' | '\u{2060}'..='\u{2064}' | '\u{206a}'..='\u{206f}'
            | '\u{2800}' | '\u{3000}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}'
            | '\u{feff}' | '\u{ffa0}' | '\u{e0100}'..='\u{e01ef}')
}
fn mask_echo(s: &str) -> String {
    let mut out: String = s
        .chars()
        .take(32)
        .map(|c| if invisible(c) { '\u{fffd}' } else { c })
        .collect();
    if s.chars().count() > 32 {
        out.push('\u{2026}');
    }
    out
}
fn check_fields(input: &Value, allowed: &[&str], what: &str) -> Result<(), OrganelleError> {
    let obj = input.as_object().ok_or_else(|| {
        err(format!(
            "{what} must be an object, got {}",
            type_name(input)
        ))
    })?;
    for k in obj.keys() {
        if !allowed.contains(&k.as_str()) {
            return Err(err(format!("unknown field {:?} in {what}", mask_echo(k))));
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
    !s.trim().is_empty() && !padded(s) && s.chars().count() <= 4096 && !s.chars().any(invisible)
}
/// Wave148: missing / null / mistyped were one generic message.
fn field<'a>(input: &'a Value, key: &str, path: &str) -> Result<&'a Value, OrganelleError> {
    input.get(key).ok_or_else(|| err(format!("{path} missing")))
}
fn array_field<'a>(
    input: &'a Value,
    key: &str,
    path: &str,
) -> Result<&'a Vec<Value>, OrganelleError> {
    let v = field(input, key, path)?;
    v.as_array()
        .ok_or_else(|| err(format!("{path} must be array, got {}", type_name(v))))
}
fn ident_value(v: &Value, path: &str) -> Result<String, OrganelleError> {
    let s = v
        .as_str()
        .ok_or_else(|| err(format!("{path} must be string, got {}", type_name(v))))?;
    if !ident_ok(s) {
        return Err(err(format!(
            "{path} required (non-blank unpadded string <=4096 chars, no control/invisible characters)"
        )));
    }
    Ok(s.to_string())
}
fn ident_field(input: &Value, key: &str, path: &str) -> Result<String, OrganelleError> {
    ident_value(field(input, key, path)?, path)
}
fn budget(total: &mut usize, s: &str, what: &str) -> Result<(), OrganelleError> {
    *total = total.saturating_add(s.chars().count());
    if *total > 1_000_000 {
        return Err(err(format!("{what} exceed 1000000 total chars")));
    }
    Ok(())
}
fn flag_of<'a>(v: Option<&'a Value>, path: &str) -> Result<&'a str, OrganelleError> {
    match v {
        None => Ok("SURE_MAYBE"),
        Some(f) => {
            // Wave110: unknown/lowercase flags silently scored as the
            // default impedance/pressure class.
            let s = f
                .as_str()
                .ok_or_else(|| err(format!("{path} must be string, got {}", type_name(f))))?;
            if !matches!(
                s,
                "FACT" | "PROBABLE" | "POSSIBLE" | "BULLSHIT" | "SURE_MAYBE"
            ) {
                return Err(err(format!(
                    "{path} must be FACT/PROBABLE/POSSIBLE/BULLSHIT/SURE_MAYBE"
                )));
            }
            Ok(s)
        }
    }
}
fn table_missing(input: &Value) -> Result<bool, OrganelleError> {
    match input.get("table_missing") {
        None => Ok(false),
        Some(v) => v.as_bool().ok_or_else(|| {
            err(format!(
                "table_missing must be boolean, got {}",
                type_name(v)
            ))
        }),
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
        _ => {
            return Err(OrganelleError::new(
                "not_found",
                format!("unknown op {:?}", mask_echo(op)),
            ))
        }
    };
    check_fields(input, allowed, "input")?;
    match op {
        "seismic" => {
            let rows = array_field(input, "rows", "rows")?;
            if rows.len() > 100_000 {
                return Err(err("rows exceeds 100000 entries"));
            }
            // Validate root/rows before MISSING_TABLE/EMPTY bypasses:
            // malformed input must not be suppressed by those statuses.
            let root = ident_field(input, "root", "root")?;
            let missing = table_missing(input)?;
            let mut total_chars = 0usize;
            budget(&mut total_chars, &root, "row identities")?;
            let mut adj: std::collections::BTreeMap<String, Vec<(String, i64)>> =
                Default::default();
            for (i, r) in rows.iter().enumerate() {
                let rp = format!("rows[{i}]");
                check_fields(r, &["item_uuid", "parent_uuid", "detail"], &rp)?;
                let u = ident_field(r, "item_uuid", &format!("{rp}.item_uuid"))?;
                budget(&mut total_chars, &u, "row identities")?;
                let flag = match r.get("detail") {
                    None => "SURE_MAYBE",
                    Some(d) => {
                        check_fields(d, &["epistemic_flag"], &format!("{rp}.detail"))?;
                        flag_of(
                            d.get("epistemic_flag"),
                            &format!("{rp}.detail.epistemic_flag"),
                        )?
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
                        let vs_owned = ident_value(v, &format!("{rp}.parent_uuid"))?;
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
            // Wave148: disconnected nodes were silently omitted.
            let unreachable: Vec<&String> = adj
                .keys()
                .filter(|k| !velocities.contains_key(*k))
                .collect();
            Ok(serde_json::json!({"status": "FACT_SEISMIC_PROPAGATED",
                "truncated": truncated,
                "links_evaluated": links,
                "total_nodes_vibrated": velocities.len(),
                "unreachable_nodes": unreachable,
                "wavefront_velocities": Value::Object(velocities)}))
        }
        "triage" => {
            let events = array_field(input, "events", "events")?;
            if events.len() > 100_000 {
                return Err(err("events exceeds 100000 entries"));
            }
            let mut pressure: std::collections::BTreeMap<String, i64> = Default::default();
            let mut total_chars = 0usize;
            for (i, ev) in events.iter().enumerate() {
                let ep = format!("events[{i}]");
                check_fields(ev, &["voronoi_cell_id", "epistemic_flag"], &ep)?;
                let cell = ident_field(ev, "voronoi_cell_id", &format!("{ep}.voronoi_cell_id"))?;
                budget(&mut total_chars, &cell, "event identities")?;
                let flag = flag_of(ev.get("epistemic_flag"), &format!("{ep}.epistemic_flag"))?;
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
            let claims = array_field(input, "claims", "claims")?;
            if claims.len() > 100_000 {
                return Err(err("claims exceeds 100000 entries"));
            }
            // Validate compiled_at/claims before MISSING_TABLE/EMPTY.
            let compiled = ident_field(input, "compiled_at", "compiled_at")?;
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
            let mut raw_truncated = 0usize;
            for (i, c) in claims.iter().enumerate() {
                let cp = format!("claims[{i}]");
                check_fields(
                    c,
                    &[
                        "candidate_timestamp",
                        "evidence_source",
                        "trust_weight",
                        "raw_evidence",
                    ],
                    &cp,
                )?;
                let ts_owned = ident_field(
                    c,
                    "candidate_timestamp",
                    &format!("{cp}.candidate_timestamp"),
                )?;
                no_newline(&ts_owned, &format!("{cp}.candidate_timestamp"))?;
                budget(&mut total_chars, &ts_owned, "claim identities")?;
                let ts = ts_owned.as_str();
                let source_owned =
                    ident_field(c, "evidence_source", &format!("{cp}.evidence_source"))?;
                no_newline(&source_owned, &format!("{cp}.evidence_source"))?;
                budget(&mut total_chars, &source_owned, "claim identities")?;
                let source = source_owned.as_str();
                let wv = field(c, "trust_weight", &format!("{cp}.trust_weight"))?;
                let weight = wv.as_f64().ok_or_else(|| {
                    err(format!(
                        "{cp}.trust_weight must be number, got {}",
                        type_name(wv)
                    ))
                })?;
                if !(0.0..=1.0).contains(&weight) {
                    return Err(err(format!("{cp}.trust_weight must be number in [0,1]")));
                }
                let rv = field(c, "raw_evidence", &format!("{cp}.raw_evidence"))?;
                let raw_str = rv.as_str().ok_or_else(|| {
                    err(format!(
                        "{cp}.raw_evidence must be string, got {}",
                        type_name(rv)
                    ))
                })?;
                no_newline(raw_str, &format!("{cp}.raw_evidence"))?;
                // Wave110: control/bidi bytes and blank evidence were
                // embedded verbatim in the compiled lines.
                if raw_str.trim().is_empty()
                    || raw_str.chars().any(|ch| ch != '\t' && invisible(ch))
                {
                    return Err(err(format!(
                        "{cp}.raw_evidence must be non-blank, no control/bidi characters"
                    )));
                }
                budget(&mut raw_chars, raw_str, "raw_evidence")?;
                let raw_full = raw_str.trim();
                // Wave148: >400-char evidence was silently cut.
                let mut raw: String = raw_full.chars().take(400).collect();
                if raw_full.chars().count() > 400 {
                    raw_truncated += 1;
                    raw.push('\u{2026}');
                }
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
                "raw_evidence_truncated_count": raw_truncated,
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
                description: "Seismic ray trace BFS over supplied graph rows; parent_uuid must differ from item_uuid; 10000 link cap with truncated flag; unreachable_nodes disclosed; identities no invisible/format characters".to_string(),
                input_schema: serde_json::json!({"type":"object","description":"10000 link cap; unreachable_nodes disclosed; identities no invisible/format characters","additionalProperties":false,"required":["rows","root"],"properties":{"rows":{"type":"array","maxItems":100000,"items":{"type":"object","additionalProperties":false,"required":["item_uuid"],"properties":{"item_uuid":{"type":"string","minLength":1,"maxLength":4096},"parent_uuid":{"type":"string","minLength":1,"maxLength":4096,"description":"parent_uuid must differ from item_uuid; null means no parent"},"detail":{"type":"object","additionalProperties":false,"properties":{"epistemic_flag":{"type":"string","enum":["FACT","PROBABLE","POSSIBLE","BULLSHIT","SURE_MAYBE"]}}}}}},"root":{"type":"string","minLength":1,"maxLength":4096},"table_missing":{"type":"boolean","default":false}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "triage".to_string(),
                description: "Fluidic triage pressure cells over event stream; high pressure > 50 bypassed; identities no invisible/format characters".to_string(),
                input_schema: serde_json::json!({"type":"object","description":"high pressure > 50 bypassed; identities no invisible/format characters","additionalProperties":false,"required":["events"],"properties":{"events":{"type":"array","maxItems":100000,"items":{"type":"object","additionalProperties":false,"required":["voronoi_cell_id"],"properties":{"voronoi_cell_id":{"type":"string","minLength":1,"maxLength":4096},"epistemic_flag":{"type":"string","enum":["FACT","PROBABLE","POSSIBLE","BULLSHIT","SURE_MAYBE"]}}}}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "triad".to_string(),
                description: "Non-parametric triad narrative lines from claims; raw_evidence truncated at 400 chars disclosed; identities no invisible/format characters".to_string(),
                input_schema: serde_json::json!({"type":"object","description":"raw_evidence truncated at 400 chars disclosed; identities no invisible/format characters","additionalProperties":false,"required":["claims","compiled_at"],"properties":{"claims":{"type":"array","maxItems":100000,"items":{"type":"object","additionalProperties":false,"required":["candidate_timestamp","evidence_source","trust_weight","raw_evidence"],"properties":{"candidate_timestamp":{"type":"string","minLength":1,"maxLength":4096},"evidence_source":{"type":"string","minLength":1,"maxLength":4096},"trust_weight":{"type":"number","minimum":0,"maximum":1.0},"raw_evidence":{"type":"string","minLength":1,"maxLength":1000000}}}},"compiled_at":{"type":"string","minLength":1,"maxLength":4096},"table_missing":{"type":"boolean","default":false}}}),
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
