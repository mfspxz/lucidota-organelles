//! ref-fisher (codon `fi`) — exact port of
//! remote-migrations/diogenes/ALGOS/fisher_localization.py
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

/// Wave99: bounded/masked error echo.
fn echo(s: &str) -> String {
    s.chars()
        .take(64)
        .map(|c| {
            if c.is_control()
                || matches!(c, '\u{00ad}' | '\u{061c}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
                    | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2064}' | '\u{feff}')
            {
                '?'
            } else {
                c
            }
        })
        .collect()
}
#[allow(dead_code)]
fn f64_list(v: &Value) -> Result<Vec<f64>, OrganelleError> {
    v.as_array()
        .ok_or_else(|| err("number array required"))?
        .iter()
        .map(|x| {
            // Integers beyond 2^53 round through f64; distinct values
            // looked identical. Reject (wave65, as ssim/auc/gini).
            if let Some(u) = x.as_u64() {
                if u > (1u64 << 53) {
                    return Err(err("integer beyond exact f64 range"));
                }
            }
            if let Some(i) = x.as_i64() {
                if i.unsigned_abs() > (1u64 << 53) {
                    return Err(err("integer beyond exact f64 range"));
                }
            }
            x.as_f64()
                .filter(|f| f.is_finite())
                .ok_or_else(|| err("finite numbers required"))
        })
        .collect()
}
#[allow(dead_code)]
fn num(input: &Value, key: &str) -> Result<f64, OrganelleError> {
    // Integers beyond 2^53 round through f64; reject rather than
    // silently accept the rounded value (wave65, as ssim).
    if let Some(u) = input[key].as_u64() {
        if u > (1u64 << 53) {
            return Err(err("integer beyond exact f64 range"));
        }
    }
    if let Some(i) = input[key].as_i64() {
        if i.unsigned_abs() > (1u64 << 53) {
            return Err(err("integer beyond exact f64 range"));
        }
    }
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

fn check_keys(input: &Value, allowed: &[&str]) -> Result<(), OrganelleError> {
    let obj = input
        .as_object()
        .ok_or_else(|| err("object input required"))?;
    if let Some(k) = obj.keys().find(|k| !allowed.contains(&k.as_str())) {
        return Err(err(format!("unknown field {}", echo(k))));
    }
    Ok(())
}

fn check_beam_inputs(theta: f64, center: f64, width: f64) -> Result<(), OrganelleError> {
    if !theta.is_finite() || !center.is_finite() || !width.is_finite() {
        return Err(err("finite numbers required"));
    }
    if width <= 0.0 {
        return Err(err("width must be positive"));
    }
    Ok(())
}
fn scaled_z(theta: f64, center: f64, width: f64) -> f64 {
    // theta-center can overflow while (theta-center)/width is modest.
    let diff = theta - center;
    if diff.is_finite() {
        diff / width
    } else {
        theta / width - center / width
    }
}
pub fn gaussian_beam(theta: f64, center: f64, width: f64) -> Result<f64, OrganelleError> {
    check_beam_inputs(theta, center, width)?;
    let z = scaled_z(theta, center, width);
    // |z| >= 40: exp(-z^2/2) underflows to 0 anyway; avoids inf*inf NaN paths.
    if !z.is_finite() || z.abs() >= 40.0 {
        return Ok(0.0);
    }
    Ok((-0.5 * z * z).exp())
}
pub fn fisher_score(theta: f64, center: f64, width: f64, eps: f64) -> Result<f64, OrganelleError> {
    check_beam_inputs(theta, center, width)?;
    if !eps.is_finite() || eps <= 0.0 || eps > 1.0 {
        return Err(err("eps out of range"));
    }
    let intensity = gaussian_beam(theta, center, width)?.max(eps);
    // (theta-center)/width^2 == z/width: avoids width^2 over/underflow.
    let z = scaled_z(theta, center, width);
    let factor = z / width;
    let score = intensity * factor * factor;
    if !score.is_finite() {
        return Err(err("score out of range"));
    }
    Ok(score)
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "beam" => {
            check_keys(input, &["theta", "center", "width"])?;
            Ok(serde_json::json!({"intensity": gaussian_beam(
            num(input, "theta")?, num(input, "center")?, num(input, "width")?)?}))
        }
        "score" => {
            check_keys(input, &["theta", "center", "width", "eps"])?;
            // Optional eps parsed first (wave65): mistyped eps must not
            // be masked by required-field errors.
            let eps = num_or(input, "eps", 1e-12)?;
            Ok(serde_json::json!({"score": fisher_score(
            num(input, "theta")?, num(input, "center")?, num(input, "width")?,
            eps)?}))
        }
        "best_angle" => {
            check_keys(input, &["candidates", "center", "width"])?;
            // Wave99: scalars parsed first (mistyped center/width must
            // not be masked by candidate errors) and cap checked before
            // converting candidates.
            let (center, width) = (num(input, "center")?, num(input, "width")?);
            let cands_arr = input["candidates"]
                .as_array()
                .ok_or_else(|| err("number array required"))?;
            if cands_arr.len() > 100_000 {
                return Err(err("candidates out of range"));
            }
            if cands_arr.is_empty() {
                return Err(err("candidates required"));
            }
            let cands = f64_list(&input["candidates"])?;
            let mut best = cands[0];
            let mut best_key = (
                fisher_score(best, center, width, 1e-12)?,
                -scaled_z(best, center, width).abs(),
            );
            for t in &cands[1..] {
                let key = (
                    fisher_score(*t, center, width, 1e-12)?,
                    -scaled_z(*t, center, width).abs(),
                );
                if key > best_key {
                    best = *t;
                    best_key = key;
                }
            }
            Ok(
                serde_json::json!({"theta": if best == 0.0 { 0.0 } else { best },
                "score": best_key.0}),
            )
        }
        _ => Err(OrganelleError::not_found(format!(
            "unknown op {}",
            echo(op)
        ))),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "fisher".to_string(),
        codon: "fi".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference Fisher localization organelle (ALGOS fisher_localization.py port)"
            .to_string(),
        contracts: vec![
            Contract {
                op: "beam".to_string(),
                description: "Gaussian beam intensity".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["theta","center","width"],"properties":{"theta":{"type":"number"},"center":{"type":"number"},"width":{"type":"number","minimum":0}}}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "score".to_string(),
                description: "Fisher score".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["theta","center","width"],"properties":{"theta":{"type":"number"},"center":{"type":"number"},"width":{"type":"number","minimum":0},"eps":{"type":"number","minimum":0,"maximum":1}}}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "best_angle".to_string(),
                description: "Candidate maximizing Fisher score".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["candidates","center","width"],"properties":{"candidates":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"number"}},"center":{"type":"number"},"width":{"type":"number","minimum":0}}}),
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
