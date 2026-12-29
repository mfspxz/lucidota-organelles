//! ref-physarum (codon `ph`) — exact port of
//! remote-migrations/diogenes/ALGOS/physarum_network.py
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

pub fn flux(c: f64, len: f64, pa: f64, pb: f64, eps: f64) -> Result<f64, OrganelleError> {
    if ![c, len, pa, pb, eps].iter().all(|x| x.is_finite()) {
        return Err(err("finite numbers required"));
    }
    if c < 0.0 {
        return Err(err("conductance must be non-negative"));
    }
    if len <= 0.0 {
        return Err(err("edge_length must be positive"));
    }
    if eps <= 0.0 {
        return Err(err("eps must be positive"));
    }
    let out = c / len.max(eps) * (pa - pb);
    if out.is_finite() {
        Ok(out)
    } else {
        Err(err("flux not finite"))
    }
}
pub fn update_conductance(
    c: f64,
    q: f64,
    dt: f64,
    gain: f64,
    decay: f64,
) -> Result<f64, OrganelleError> {
    if ![c, q, dt, gain, decay].iter().all(|x| x.is_finite()) {
        return Err(err("finite numbers required"));
    }
    if c < 0.0 {
        return Err(err("conductance must be non-negative"));
    }
    if dt < 0.0 || decay < 0.0 || gain < 0.0 {
        return Err(err("dt, gain and decay must be non-negative"));
    }
    let out = (c + dt * (gain * q.abs() - decay * c)).max(0.0);
    if out.is_finite() {
        Ok(out)
    } else {
        Err(err("conductance not finite"))
    }
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "flux" => Ok(serde_json::json!({"flux": flux(num(input, "conductance")?,
            num(input, "edge_length")?, num(input, "pressure_a")?,
            num(input, "pressure_b")?, num_or(input, "eps", 1e-12)?)?})),
        "update" => Ok(serde_json::json!({"conductance": update_conductance(
            num(input, "conductance")?, num(input, "q")?,
            num_or(input, "dt", 1.0)?, num_or(input, "gain", 1.0)?,
            num_or(input, "decay", 0.05)?)?})),
        "step" => {
            let c = num(input, "conductance")?;
            let q = flux(
                c,
                num(input, "edge_length")?,
                num(input, "pressure_a")?,
                num(input, "pressure_b")?,
                num_or(input, "eps", 1e-12)?,
            )?;
            Ok(
                serde_json::json!({"flux": q, "conductance": update_conductance(c, q,
                num_or(input, "dt", 1.0)?, num_or(input, "gain", 1.0)?,
                num_or(input, "decay", 0.05)?)?}),
            )
        }
        _ => Err(err(format!("unknown op {op}"))),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "physarum".to_string(),
        codon: "ph".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference physarum network organelle (ALGOS physarum_network.py port)"
            .to_string(),
        contracts: vec![
            Contract {
                op: "flux".to_string(),
                description: "Flux from conductance/length/pressure diff".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["conductance", "edge_length", "pressure_a", "pressure_b"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "update".to_string(),
                description: "Conductance update from |flux|".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["conductance", "q"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "step".to_string(),
                description: "Flux + conductance update (labelled composition)".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["conductance", "edge_length", "pressure_a", "pressure_b"]}),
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
