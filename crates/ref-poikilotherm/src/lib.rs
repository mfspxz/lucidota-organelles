//! ref-poikilotherm (codon `pk`) — exact port of
//! remote-migrations/diogenes/ALGOS/poikilotherm_schoolfield.py
//! (batch6 lane S). ReadOnly, Proven.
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

const K25: f64 = 298.15;
fn rate(temp_k: f64, input: &Value) -> Result<f64, OrganelleError> {
    let rho = num_or(input, "rho_25", 1.0)?;
    let dha = num_or(input, "delta_h_activation", 12000.0)?;
    let t_low = num_or(input, "t_low", 283.15)?;
    let t_high = num_or(input, "t_high", 307.15)?;
    let dhl = num_or(input, "delta_h_low", -45000.0)?;
    let dhh = num_or(input, "delta_h_high", 65000.0)?;
    let r = num_or(input, "r_cal", 1.987)?;
    if temp_k <= 0.0 || rho < 0.0 {
        return Err(err(
            "temperature must be Kelvin-positive and rho_25 non-negative",
        ));
    }
    if r <= 0.0 {
        return Err(err("r_cal must be positive"));
    }
    if t_low <= 0.0 || t_high <= 0.0 || t_low >= t_high {
        return Err(err(
            "t_low/t_high must be Kelvin-positive with t_low < t_high",
        ));
    }
    let numerator = rho * (temp_k / K25) * ((dha / r) * ((1.0 / K25) - (1.0 / temp_k))).exp();
    let low = ((dhl / r) * ((1.0 / t_low) - (1.0 / temp_k))).exp();
    let high = ((dhh / r) * ((1.0 / t_high) - (1.0 / temp_k))).exp();
    let rate = numerator / (1.0 + low + high);
    if !rate.is_finite() || rate < 0.0 {
        return Err(err("rate is not finite"));
    }
    Ok(rate)
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "c_to_k" => {
            let celsius = num(input, "celsius")?;
            if celsius < -273.15 {
                return Err(err("celsius below absolute zero"));
            }
            Ok(serde_json::json!({"kelvin": celsius + 273.15}))
        }
        "rate" => Ok(serde_json::json!({"rate": rate(num(input, "temp_k")?, input)?})),
        "activity" => {
            let temp_c = num(input, "temp_c")?;
            let low_c = num_or(input, "low_c", 5.0)?;
            let high_c = num_or(input, "high_c", 40.0)?;
            if low_c < -273.15 || high_c <= low_c {
                return Err(err("activity range must satisfy -273.15 <= low_c < high_c"));
            }
            let samples = match input.get("samples") {
                None => 141i64,
                Some(v) => v
                    .as_i64()
                    .filter(|n| (2..=1_000_000).contains(n))
                    .ok_or_else(|| err("samples must be an integer in [2, 1000000]"))?,
            };
            let mut p = input.clone();
            p["t_low"] = serde_json::json!(low_c + 273.15);
            p["t_high"] = serde_json::json!(high_c + 273.15);
            let r = rate(temp_c + 273.15, &p)?;
            let mut max_rate = f64::NEG_INFINITY;
            for i in 0..samples {
                let t = low_c + (high_c - low_c) * i as f64 / (samples - 1).max(1) as f64;
                max_rate = max_rate.max(rate(t + 273.15, &p)?);
            }
            Ok(serde_json::json!({"activity": if max_rate <= 0.0 { 0.0 }
                else { (r / max_rate).clamp(0.0, 1.0) },
                "rate": r, "max_rate": max_rate}))
        }
        _ => Err(err(format!("unknown op {op}"))),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "poikilotherm".to_string(),
        codon: "pk".to_string(),
        version: "1.0.0".to_string(),
        description:
            "Reference Schoolfield poikilotherm organelle (ALGOS poikilotherm_schoolfield.py port)"
                .to_string(),
        contracts: vec![
            Contract {
                op: "rate".to_string(),
                description: "Developmental rate at temp_k".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["temp_k"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "activity".to_string(),
                description: "Normalized activity gate 0..1".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["temp_c"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "c_to_k".to_string(),
                description: "Celsius to Kelvin".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["celsius"]}),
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
