//! ref-honeybee (codon `hb`) — exact port of
//! remote-migrations/diogenes/ALGOS/honeybee_store.py
//! (batch5 lane R). ReadOnly, Proven.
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

pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "update" => {
            let alpha = num_or(input, "alpha", 1.0)?;
            let beta = num_or(input, "beta", 1.0)?;
            let dt = num_or(input, "dt", 1.0)?;
            let delta = alpha * f64_list(&input["inflow"])?.iter().sum::<f64>()
                - beta * f64_list(&input["outflow"])?.iter().sum::<f64>();
            let store = (num(input, "store")? + dt * delta).max(0.0);
            Ok(serde_json::json!({"store": store, "delta": delta,
                "dance_duration": (num_or(input, "base", 1.0)?
                    + num_or(input, "gain", 1.0)? * delta)
                    .clamp(0.0, num_or(input, "limit", 10.0)?)}))
        }
        "dance" => Ok(serde_json::json!({"dance_duration":
            (num_or(input, "base", 1.0)? + num_or(input, "gain", 1.0)?
                * num(input, "delta_store")?)
            .clamp(0.0, num_or(input, "limit", 10.0)?)})),
        _ => Err(err(format!("unknown op {op}"))),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "honeybee".to_string(),
        codon: "hb".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference honeybee store organelle (ALGOS honeybee_store.py port)"
            .to_string(),
        contracts: vec![
            Contract {
                op: "update".to_string(),
                description: "Common-store update + dance duration (labelled composition)"
                    .to_string(),
                input_schema: serde_json::json!({"type":"object","required":["store", "inflow", "outflow"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "dance".to_string(),
                description: "Dance duration from store delta".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["delta_store"]}),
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
