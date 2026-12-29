//! ref-algebra (codon `ag`) — port of pattern-analysis-10x/w6-algebra algebra (A35-A39)
//! (batch9 lane AA). ReadOnly, Proven.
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
fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

pub mod contracts;
pub mod domains;
pub mod error;
pub mod formulas;
pub mod value;
use formulas::*;
use value::*;
fn prov(input: &Value) -> Provenance {
    let p = &input["provenance"];
    Provenance {
        state: serde_json::from_value(p["state"].clone()).unwrap_or(State::Claimed),
        source: p["source"].as_str().unwrap_or("batch9 invocation").into(),
        detail: p["detail"].as_str().unwrap_or("").into(),
    }
}
fn val_of(v: &Value, default_unit: &str) -> Result<Val, OrganelleError> {
    if let Some(n) = v.as_f64() {
        return Ok(Val::known(n, default_unit));
    }
    serde_json::from_value(v.clone()).map_err(|e| err(format!("bad Val: {e}")))
}
fn input_of(input: &Value, name: &str, unit: &str) -> Result<Input, OrganelleError> {
    Ok(Input {
        name: name.into(),
        val: val_of(&input[name], unit)?,
        provenance: prov(input),
    })
}
fn scenario(input: &Value) -> String {
    input["scenario"].as_str().unwrap_or("batch9").into()
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "base_viability" => {
            let inputs = BaseViabilityInputs::new(
                input_of(input, "rides", "rides/day")?,
                input_of(input, "fare", "CAD/ride")?,
                input_of(input, "rent_day", "CAD/day")?,
                input_of(input, "licence_day", "CAD/day")?,
                input_of(input, "labour_day", "CAD/day")?,
                input_of(input, "energy_day", "CAD/day")?,
            )
            .map_err(|e| err(e.to_string()))?;
            let r = base_viability(&inputs, &scenario(input));
            Ok(serde_json::json!({"v_day": r.output.v_day,
                "rides_break_even": r.output.rides_break_even,
                "computation": r.computation}))
        }
        "tour_score" => {
            let terms_v = input["terms"]
                .as_array()
                .ok_or_else(|| err("terms array required"))?;
            let mut terms = Vec::new();
            for t in terms_v {
                let name = t["name"].as_str().unwrap_or("").to_string();
                let weight = domains::Fraction::new(
                    t["weight"]
                        .as_f64()
                        .ok_or_else(|| err("term weight required"))?,
                    &format!("w_{name}"),
                )
                .map_err(|e| err(e.to_string()))?;
                terms.push(TourTerm {
                    name: name.clone(),
                    weight,
                    weight_provenance: prov(input),
                    x: Input {
                        name,
                        val: val_of(&t["x"], "fraction")?,
                        provenance: prov(input),
                    },
                });
            }
            let inputs = TourScoreInputs::new(terms).map_err(|e| err(e.to_string()))?;
            let r = tour_score(&inputs, &scenario(input));
            Ok(serde_json::json!({"score": r.output.score,
                "computation": r.computation}))
        }
        "risk" => {
            let inputs = RiskInputs::new(
                input_of(input, "l", "ordinal")?,
                input_of(input, "s", "ordinal")?,
                input_of(input, "e", "fraction")?,
                input_of(input, "m", "fraction")?,
            )
            .map_err(|e| err(e.to_string()))?;
            let thresholds = match (input["stop_at"].as_f64(), input["mitigate_at"].as_f64()) {
                (Some(stop), Some(mit)) => {
                    RiskThresholds::new(stop, mit, prov(input)).map_err(|e| err(e.to_string()))?
                }
                _ => RiskThresholds::file_example(),
            };
            let r = risk(&inputs, &thresholds, &scenario(input));
            Ok(serde_json::json!({"r": r.output.r,
                "r_mitigated": r.output.r_mitigated, "band": r.output.band,
                "computation": r.computation}))
        }
        "accumulation" => {
            let gains_v = input["gains"]
                .as_array()
                .ok_or_else(|| err("gains array required"))?;
            let mut gains = Vec::new();
            for (i, g) in gains_v.iter().enumerate() {
                gains.push(Input {
                    name: format!("gain_{i}"),
                    val: val_of(g, "events/day")?,
                    provenance: prov(input),
                });
            }
            let inputs = AccumulationInputs::new(
                gains,
                input_of(input, "cap_stat", "events")?,
                input_of(input, "cap_total", "events")?,
                input["ev_unit"].as_str().unwrap_or(""),
            )
            .map_err(|e| err(e.to_string()))?;
            let r = accumulation(&inputs, &scenario(input));
            Ok(serde_json::json!({"final_ev": r.output.final_ev,
                "total": r.output.total, "cap_check": r.output.cap_check,
                "steps_capped": r.output.steps_capped,
                "steps_unknown": r.output.steps_unknown,
                "series": r.output.series, "computation": r.computation}))
        }
        "val_op" => {
            let a = val_of(&input["a"], "unit")?;
            let b = val_of(&input["b"], "unit")?;
            let unit = input["unit"].as_str().unwrap_or("unit");
            let out = match input["op"].as_str().unwrap_or("") {
                "add" => a.add(&b, unit),
                "sub" => a.sub(&b, unit),
                "mul" => a.mul(&b, unit),
                "div" => a.div(&b, unit),
                "min" => a.min_with(&b, unit),
                other => return Err(err(format!("unknown val_op {other}"))),
            };
            Ok(serde_json::json!({"result": out,
                "suggested_action": out.kind().map(|k| k.suggested_action())}))
        }
        "contracts" => Ok(serde_json::json!({
            "contracts": contracts::all_contracts(),
            "formula_version": FORMULA_VERSION})),
        _ => Err(err(format!("unknown op {op}"))),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "algebra".to_string(), codon: "ag".to_string(),
        version: "1.0.0".to_string(), description: "Reference algebra primitives BaseViability/TourScore/Risk/Accumulation/Val (w6-algebra port)".to_string(),
        contracts: vec![Contract { op: "base_viability".to_string(), description: "V_day = rides*fare - costs".to_string(), input_schema: serde_json::json!({"type":"object","required":["rides", "fare", "rent_day", "licence_day", "labour_day", "energy_day"]}), mutation_class: None, required_capability: None },
Contract { op: "tour_score".to_string(), description: "Score = sum(w_i*x_i)".to_string(), input_schema: serde_json::json!({"type":"object","required":["terms"]}), mutation_class: None, required_capability: None },
Contract { op: "risk".to_string(), description: "R = L*S*E, R_mitigated, band".to_string(), input_schema: serde_json::json!({"type":"object","required":["l", "s", "e", "m"]}), mutation_class: None, required_capability: None },
Contract { op: "accumulation".to_string(), description: "EV capped accumulation + cap check".to_string(), input_schema: serde_json::json!({"type":"object","required":["gains", "cap_stat", "cap_total", "ev_unit"]}), mutation_class: None, required_capability: None },
Contract { op: "val_op".to_string(), description: "Val arithmetic with unknown propagation".to_string(), input_schema: serde_json::json!({"type":"object","required":["a", "b", "op", "unit"]}), mutation_class: None, required_capability: None },
Contract { op: "contracts".to_string(), description: "Machine-readable formula contracts".to_string(), input_schema: serde_json::json!({"type":"object","required":[]}), mutation_class: None, required_capability: None }],
        authority: Authority { mutation_class: MutationClass::ReadOnly,
            declared_valence: Valence::Proven, required_capability: None,
            granted_capabilities: vec![] },
        transports: Transport::all().to_vec(),
        receipt_policy: ReceiptPolicy { content_addressed: true,
            algorithm: RECEIPT_ALGORITHM.to_string(), chain: true },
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
