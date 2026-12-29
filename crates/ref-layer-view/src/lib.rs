//! ref-layer-view (codon `lv`) — port of pattern-analysis-10x/waves/w5/crate/src/derive.rs (A41) (batch10 lane AB). ReadOnly, Proven.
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
        "canonical_id" => {
            let mut pairs: Vec<(String, String)> = Vec::new();
            for p in input["pairs"]
                .as_array()
                .ok_or_else(|| err("pairs array"))?
            {
                let a = p.as_array().ok_or_else(|| err("pair [k,v]"))?;
                pairs.push((
                    a[0].as_str().unwrap_or("").into(),
                    a[1].as_str().unwrap_or("").into(),
                ));
            }
            pairs.sort();
            pairs.dedup_by(|a, b| a.0 == b.0);
            let mut s = String::from("{");
            for (i, (k, v)) in pairs.iter().enumerate() {
                if i > 0 {
                    s.push(',');
                }
                s.push_str(&serde_json::to_string(k).unwrap());
                s.push(':');
                s.push_str(&serde_json::to_string(v).unwrap());
            }
            s.push('}');
            Ok(serde_json::json!({"id":sha256_hex(s.as_bytes()),"canonical":s}))
        }
        "month_to_quarter" => {
            let m = text_of(input, "month")?;
            if m.len() < 7 {
                return Err(err("month YYYY-MM"));
            }
            let q = match m[5..7].parse::<u32>().unwrap_or(0) {
                1..=3 => 1,
                4..=6 => 2,
                7..=9 => 3,
                _ => 4,
            };
            Ok(serde_json::json!({"quarter":format!("{}-Q{}",&m[0..4],q)}))
        }
        "month_range" => {
            let parse = |s: &str| -> (i32, i32) {
                (
                    s.get(0..4).and_then(|x| x.parse().ok()).unwrap_or(0),
                    s.get(5..7).and_then(|x| x.parse().ok()).unwrap_or(0),
                )
            };
            let (mut y, mut m) = parse(&text_of(input, "min")?);
            let (ey, em) = parse(&text_of(input, "max")?);
            let mut out = Vec::new();
            let mut guard = 0;
            while (y, m) <= (ey, em) && guard < 12000 {
                out.push(format!("{y:04}-{m:02}"));
                m += 1;
                if m > 12 {
                    m = 1;
                    y += 1;
                }
                guard += 1;
            }
            Ok(serde_json::json!({"months":out}))
        }
        "derive_stats" => {
            let nodes = input["nodes"].as_array().cloned().unwrap_or_default();
            let edges = input["edges"].as_array().cloned().unwrap_or_default();
            let ids: std::collections::HashSet<String> = nodes
                .iter()
                .filter_map(|n| n["id"].as_str().map(String::from))
                .collect();
            let entity = nodes
                .iter()
                .filter(|n| matches!(n["type"].as_str(), Some("document") | Some("message")))
                .count();
            let ts = edges
                .iter()
                .filter(|e| e.get("timestamp").map(|v| !v.is_null()).unwrap_or(false))
                .count();
            let dang_s = edges
                .iter()
                .filter(|e| {
                    e["subject"]
                        .as_str()
                        .map(|s| !ids.contains(s))
                        .unwrap_or(false)
                })
                .count();
            let dang_o = edges
                .iter()
                .filter(|e| {
                    e["object"]
                        .as_str()
                        .map(|s| !ids.contains(s))
                        .unwrap_or(false)
                })
                .count();
            let mut preds = std::collections::BTreeMap::new();
            for e in &edges {
                *preds
                    .entry(e["predicate"].as_str().unwrap_or("").to_string())
                    .or_insert(0usize) += 1;
            }
            Ok(
                serde_json::json!({"edges_total":edges.len(),"edges_with_timestamps":ts,
   "edges_uncovered":edges.len()-ts,"entity_nodes":entity,
   "dangling_subjects":dang_s,"dangling_objects":dang_o,"predicates":preds,
   "label":"views-not-layers; callgraph-implied only"}),
            )
        }
        _ => Err(err(format!("unknown op {op}"))),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "layer-view".to_string(),
        codon: "lv".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference layer view derivation kernels (derive.rs A41 port)".to_string(),
        contracts: vec![
            Contract {
                op: "canonical_id".to_string(),
                description: "Canonical sorted-key JSON sha256 id".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["pairs"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "month_to_quarter".to_string(),
                description: "YYYY-MM to YYYY-Qn".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["month"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "month_range".to_string(),
                description: "Inclusive month range".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["min", "max"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "derive_stats".to_string(),
                description: "Layer view counts from caller-supplied nodes/edges".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["nodes", "edges"]}),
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
