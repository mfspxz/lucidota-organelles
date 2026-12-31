//! ref-infotaxis (codon `it`) — exact port of
//! remote-migrations/diogenes/ALGOS/infotaxis.py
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
    let arr = v.as_array().ok_or_else(|| err("number array required"))?;
    if arr.len() > 1_000_000 {
        return Err(err("number array capped at 1000000"));
    }
    arr.iter()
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

/// Wave99: canonical identity (non-blank, unpadded, <=4096 chars, no
/// control/invisible/bidi characters minting lookalikes).
fn canonical_id(s: &str) -> bool {
    !s.is_empty()
        && s.trim() == s
        && s.chars().count() <= 4096
        && !s.chars().any(|c| {
            c.is_control()
                || matches!(c, '\u{00ad}' | '\u{061c}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
                    | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2064}' | '\u{feff}')
        })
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

pub fn entropy(probs: &[f64], eps: f64) -> Result<f64, OrganelleError> {
    if probs.len() > 1_000_000 {
        return Err(err("probabilities out of range"));
    }
    if !(eps > 0.0 && eps < 1.0) {
        return Err(err("eps must be in (0,1)"));
    }
    if probs.iter().any(|&p| !p.is_finite() || p < 0.0) {
        return Err(err("probabilities must be finite and non-negative"));
    }
    // Scale by the max mass first so huge masses cannot overflow the sum.
    let max = probs.iter().copied().fold(0.0f64, f64::max);
    if max <= 0.0 {
        return Err(err("positive probability mass required"));
    }
    let scaled: Vec<f64> = probs.iter().map(|p| p / max).collect();
    let total: f64 = scaled.iter().sum();
    let h = -scaled
        .iter()
        .filter(|&&p| p > 0.0)
        .map(|p| (p / total) * (p / total).max(eps).ln())
        .sum::<f64>();
    if !h.is_finite() {
        return Err(err("entropy overflow"));
    }
    Ok(if h == 0.0 { 0.0 } else { h })
}
fn expected(p_hit: f64, hit: &[f64], miss: &[f64]) -> Result<f64, OrganelleError> {
    if !p_hit.is_finite() || !(0.0..=1.0).contains(&p_hit) {
        return Err(err("p_hit must be in [0,1]"));
    }
    Ok(p_hit * entropy(hit, 1e-12)? + (1.0 - p_hit) * entropy(miss, 1e-12)?)
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "entropy" => {
            check_keys(input, &["probabilities", "eps"])?;
            // Optional eps parsed first (wave65): mistyped eps must not
            // be masked by probability conversion errors.
            let eps = num_or(input, "eps", 1e-12)?;
            Ok(serde_json::json!({"entropy": entropy(
            &f64_list(&input["probabilities"])?, eps)?}))
        }
        "expected" => {
            check_keys(input, &["p_hit", "hit_state", "miss_state"])?;
            Ok(serde_json::json!({"expected_entropy": expected(
            num(input, "p_hit")?, &f64_list(&input["hit_state"])?,
            &f64_list(&input["miss_state"])?)?}))
        }
        "best_action" => {
            check_keys(input, &["actions"])?;
            let actions = input["actions"]
                .as_object()
                .ok_or_else(|| err("actions required"))?;
            if actions.is_empty() || actions.len() > 100_000 {
                return Err(err("actions out of range"));
            }
            let mut best: Option<(f64, String)> = None;
            // Wave99: total state elements across actions are the work;
            // per-action caps alone left it unbounded.
            let mut total_elems = 0usize;
            for (name, spec) in actions {
                if !canonical_id(name) {
                    return Err(err("action name must be canonical identity"));
                }
                let a = spec
                    .as_array()
                    .ok_or_else(|| err("action [p_hit,hit,miss] required"))?;
                if a.len() != 3 {
                    return Err(err("action [p_hit,hit,miss] required"));
                }
                let elems =
                    a[1].as_array().map_or(0, |s| s.len()) + a[2].as_array().map_or(0, |s| s.len());
                total_elems = total_elems.saturating_add(elems);
                if total_elems > 1_000_000 {
                    return Err(err(
                        "best_action: work budget total state elements at most 1000000 exceeded",
                    ));
                }
                let p = a[0]
                    .as_f64()
                    .filter(|f| f.is_finite())
                    .ok_or_else(|| err("p_hit number required"))?;
                let e = expected(p, &f64_list(&a[1])?, &f64_list(&a[2])?)?;
                let cand = (e, name.clone());
                if best.as_ref().map(|b| cand < *b).unwrap_or(true) {
                    best = Some(cand);
                }
            }
            let (e, name) = best.unwrap();
            Ok(serde_json::json!({"action": name, "expected_entropy": e}))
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
        name: "infotaxis".to_string(),
        codon: "it".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference infotaxis organelle (ALGOS infotaxis.py port)".to_string(),
        contracts: vec![
            Contract {
                op: "entropy".to_string(),
                description: "Normalized Shannon entropy (nats)".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["probabilities"],"properties":{"probabilities":{"type":"array","minItems":1,"maxItems":1000000,"items":{"type":"number","minimum":0}},"eps":{"type":"number","minimum":0,"maximum":1}}}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "expected".to_string(),
                description: "Expected entropy under hit/miss".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["p_hit","hit_state","miss_state"],"properties":{"p_hit":{"type":"number","minimum":0,"maximum":1},"hit_state":{"type":"array","minItems":1,"maxItems":1000000,"items":{"type":"number","minimum":0}},"miss_state":{"type":"array","minItems":1,"maxItems":1000000,"items":{"type":"number","minimum":0}}}}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "best_action".to_string(),
                description: "Action minimizing expected entropy".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["actions"],"properties":{"actions":{"type":"object","additionalProperties":{"type":"array","minItems":3,"maxItems":3}}}}),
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
