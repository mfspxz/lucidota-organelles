//! ref-chelydrid (codon `ch`) — exact port of
//! remote-migrations/diogenes/ALGOS/chelydrid_ambush.py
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

pub fn integrate_strike(
    force: &[f64],
    dt: f64,
    m: f64,
    cd: f64,
    rho: f64,
    area: f64,
    v0: f64,
) -> Result<(f64, f64, f64), OrganelleError> {
    if dt <= 0.0 || m <= 0.0 || cd < 0.0 || rho < 0.0 || area < 0.0 || v0 < 0.0 {
        return Err(err("invalid strike parameters"));
    }
    if ![dt, m, cd, rho, area, v0].iter().all(|v| v.is_finite())
        || force.iter().any(|f| !f.is_finite())
    {
        return Err(err("strike parameters must be finite"));
    }
    let (mut v, mut x, mut peak) = (v0, 0.0, v0);
    for f in force {
        let drag = cd * rho * area * v * v.abs() / (2.0 * m);
        v = (v + (f / m - drag) * dt).max(0.0);
        x += v * dt;
        peak = peak.max(v);
    }
    if ![v, x, peak].iter().all(|n| n.is_finite()) {
        return Err(err("strike result is not finite"));
    }
    Ok((v, x, peak))
}
pub fn pulse_force(peak_force: f64, steps: i64) -> Result<Vec<f64>, OrganelleError> {
    if peak_force < 0.0 || !peak_force.is_finite() || !(1..=1_000_000).contains(&steps) {
        return Err(err(
            "peak_force non-negative and steps in [1, 1000000] required",
        ));
    }
    let mid = (steps - 1) as f64 / 2.0;
    let denom = mid.max(1.0);
    Ok((0..steps)
        .map(|i| peak_force * (1.0 - (i as f64 - mid).abs() / denom).max(0.0))
        .collect())
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "integrate" => {
            let (v, x, peak) = integrate_strike(
                &f64_list(&input["force_series"])?,
                num(input, "dt")?,
                num(input, "m_head")?,
                num_or(input, "drag_cd", 0.3)?,
                num_or(input, "fluid_density", 1000.0)?,
                num_or(input, "area", 0.001)?,
                num_or(input, "v0", 0.0)?,
            )?;
            Ok(serde_json::json!({"velocity": v, "distance": x, "peak_velocity": peak}))
        }
        "pulse" => Ok(serde_json::json!({"force_series": pulse_force(
            num(input, "peak_force")?,
            input["steps"].as_i64().ok_or_else(|| err("steps required"))?)?})),
        "burst" => {
            let steps = match input.get("steps") {
                None => 12i64,
                Some(v) => v.as_i64().ok_or_else(|| err("steps must be an integer"))?,
            };
            let urgency = num(input, "urgency_force")?;
            let cost_drag = num(input, "cost_drag")?;
            if urgency < 0.0 || cost_drag < 0.0 {
                return Err(err("urgency_force and cost_drag must be non-negative"));
            }
            let series = pulse_force(urgency, steps)?;
            let (_, x, _) = integrate_strike(&series, 0.01, 1.0, cost_drag, 1.0, 1.0, 0.0)?;
            let score = num(input, "work_value")? * x;
            if !score.is_finite() {
                return Err(err("burst score is not finite"));
            }
            Ok(serde_json::json!({"score": score, "distance": x}))
        }
        _ => Err(err(format!("unknown op {op}"))),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "chelydrid".to_string(),
        codon: "ch".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference chelydrid ambush organelle (ALGOS chelydrid_ambush.py port)"
            .to_string(),
        contracts: vec![
            Contract {
                op: "integrate".to_string(),
                description: "Strike integration under quadratic drag".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["force_series", "dt", "m_head"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "pulse".to_string(),
                description: "Triangular pulse force series".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["peak_force", "steps"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "burst".to_string(),
                description: "Burst admission score (composition of pulse+integrate)".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["work_value", "cost_drag", "urgency_force"]}),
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
