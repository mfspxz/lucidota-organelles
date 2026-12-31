//! ref-gini (codon `gi`) — exact port of
//! remote-migrations/diogenes/ALGOS/gini_coefficient.py
//! (batch4 lane Q). ReadOnly, Proven.
use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
use organelle_manifest::{
    Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
    MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
};
use serde_json::Value;
use std::sync::Arc;

fn err(msg: impl Into<String>) -> OrganelleError {
    OrganelleError::new("rejected", msg)
}

/// Wave97: bounded/masked error echo.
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
fn check_fields(input: &Value, allowed: &[&str], what: &str) -> Result<(), OrganelleError> {
    let obj = input
        .as_object()
        .ok_or_else(|| err(format!("{what}: object required")))?;
    if let Some(k) = obj.keys().find(|k| !allowed.contains(&k.as_str())) {
        return Err(err(format!("unknown field {}", echo(k))));
    }
    Ok(())
}
#[allow(dead_code)]
fn f64_list(v: &Value) -> Result<Vec<f64>, OrganelleError> {
    let a = v.as_array().ok_or_else(|| err("number array required"))?;
    if a.len() > 1_000_000 {
        return Err(err("values out of range"));
    }
    a.iter()
        .map(|x| {
            // Integers beyond 2^53 round through f64; reject rather
            // than silently accept the rounded value (wave63, as auc).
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

pub fn gini_coefficient(values: &[f64]) -> Result<f64, OrganelleError> {
    if values.len() > 1_000_000 {
        return Err(err("values out of range"));
    }
    if values.iter().any(|x| !x.is_finite()) {
        return Err(err("finite numbers required"));
    }
    if values.iter().any(|x| *x < 0.0) {
        return Err(err("values must be non-negative"));
    }
    let mut xs: Vec<f64> = values.to_vec();
    xs.sort_by(|a, b| a.partial_cmp(b).unwrap());
    // Scale extreme inputs so total/numerator cannot overflow/underflow;
    // gini is scale-invariant, ordinary magnitudes keep the exact original path.
    if let Some(max) = xs.last() {
        if *max > 1e100 || (*max > 0.0 && *max < 1e-100) {
            let m = *max;
            xs.iter_mut().for_each(|x| *x /= m);
        }
    }
    let total: f64 = xs.iter().sum();
    if xs.is_empty() || total == 0.0 {
        return Ok(0.0);
    }
    let n = xs.len() as f64;
    let num: f64 = xs
        .iter()
        .enumerate()
        .map(|(i, x)| (2.0 * (i + 1) as f64 - n - 1.0) * x)
        .sum();
    let g = num / (n * total);
    if !g.is_finite() {
        return Err(err("gini out of range"));
    }
    // Rounding can push equal-value inputs a hair below 0 (or past the
    // (n-1)/n maximum); the coefficient's range is exact (wave32).
    Ok(g.clamp(0.0, (n - 1.0) / n))
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "gini" => {
            check_fields(input, &["values"], "gini")?;
            let xs = f64_list(&input["values"])?;
            Ok(serde_json::json!({"gini": gini_coefficient(&xs)?, "n": xs.len()}))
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
        name: "gini".to_string(),
        codon: "gi".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference Gini coefficient organelle (ALGOS gini_coefficient.py port)"
            .to_string(),
        contracts: vec![Contract {
            op: "gini".to_string(),
            description: "Gini inequality coefficient of non-negative values".to_string(),
            input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["values"],"properties":{"values":{"type":"array","maxItems":1000000,"items":{"type":"number","minimum":0}}}}),
            mutation_class: None,
            required_capability: None,
        }],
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
