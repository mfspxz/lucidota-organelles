//! ref-pheromone (codon `pm`) — exact port of
//! remote-migrations/diogenes/ALGOS/pheromone.py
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

const MAX_DB_ROWS: i64 = 1000;
fn clamp_limit(limit: i64) -> i64 {
    limit.clamp(1, MAX_DB_ROWS)
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "clamp_limit" => Ok(serde_json::json!({"limit":
            clamp_limit(input["limit"].as_i64().ok_or_else(|| err("limit int required"))?)})),
        "decay" => {
            let limit = clamp_limit(input["limit"].as_i64().unwrap_or(20));
            let rows_in = input["rows"]
                .as_array()
                .ok_or_else(|| err("rows array required"))?;
            let mut rows = Vec::new();
            for r in rows_in.iter().take(limit as usize) {
                let hours = num(r, "age_hours")?.max(0.0);
                let half = (num(r, "half_life_seconds")? / 3600.0).max(1.0);
                let decayed = num(r, "signal_value")? * 0.5f64.powf(hours / half);
                let mut row = r.clone();
                row["decayed_value"] = serde_json::json!(decayed);
                rows.push(row);
            }
            Ok(serde_json::json!({"action": "decay", "status": "PASS",
                "rows_seen": rows.len(), "rows_updated": rows.len(), "rows": rows,
                "graph_writes_performed": false}))
        }
        "signal_report" => Ok(serde_json::json!({
            "action": "signal",
            "execute_performed": input["execute"].as_bool().unwrap_or(false),
            "db_writes_performed": false, "graph_writes_performed": false,
            "surface_key": text_of(input, "surface_key")?,
            "signal_kind": input["signal_kind"].as_str().unwrap_or("used"),
            "signal_value": num_or(input, "signal_value", 1.0)?,
            "pheromone_uuid": input.get("pheromone_uuid").cloned().unwrap_or(Value::Null),
            "status": "PASS"})),
        _ => Err(err(format!("unknown op {op}"))),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "pheromone".to_string(),
        codon: "pm".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference surface pheromone organelle (ALGOS pheromone.py port)".to_string(),
        contracts: vec![
            Contract {
                op: "clamp_limit".to_string(),
                description: "Clamp row limit to [1, MAX_DB_ROWS=1000]".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["limit"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "decay".to_string(),
                description: "Half-life decay of supplied signal rows".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["rows"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "signal_report".to_string(),
                description: "Signal report shape (DB write rejected)".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["surface_key"]}),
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
