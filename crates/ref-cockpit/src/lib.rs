//! ref-cockpit (codon `ck`) — exact port of
//! remote-migrations/diogenes/ALGOS/cockpit_metrics.py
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

fn ratio(a: i64, b: i64) -> f64 {
    if b <= 0 {
        1.0
    } else {
        (a as f64 / b as f64).clamp(0.0, 1.0)
    }
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "metrics" => {
            let g = |k: &str| {
                input[k]
                    .as_i64()
                    .ok_or_else(|| err(format!("{k} required")))
            };
            let (cwe, tce, dok, uok, ema) = (
                g("claims_with_evidence")?,
                g("total_claims_emitted")?,
                g("displayed_ok")?,
                g("unknown_displayed_as_ok")?,
                g("exports_missing_audit_step")?,
            );
            Ok(serde_json::json!({
                "anti_slop_ratio": ratio(cwe, tce),
                "cockpit_honesty": if dok + uok <= 0 { 1.0 }
                    else { (dok as f64 / (dok + uok) as f64).clamp(0.0, 1.0) },
                "audit_debt": ema.max(0) as f64}))
        }
        _ => Err(err(format!("unknown op {op}"))),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "cockpit".to_string(),
        codon: "ck".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference cockpit metrics organelle (ALGOS cockpit_metrics.py port)"
            .to_string(),
        contracts: vec![Contract {
            op: "metrics".to_string(),
            description: "Anti-slop ratio, cockpit honesty, audit debt (labelled composition)"
                .to_string(),
            input_schema: serde_json::json!({"type":"object","required":["claims_with_evidence", "total_claims_emitted", "displayed_ok", "unknown_displayed_as_ok", "exports_missing_audit_step"]}),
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
