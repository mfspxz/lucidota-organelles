//! ref-auc (codon `au`) — A14 Mann-Whitney AUC, verbatim w1/src/bridges.rs:206-237. ReadOnly, Proven.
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

/// Mann–Whitney AUC with average ranks for ties. NaN when either side is empty.
pub const MAX_SIDE: usize = 1_000_000;
pub fn auc_mann_whitney(pos: &[f64], neg: &[f64]) -> f64 {
    if pos.is_empty() || neg.is_empty() || pos.len() > MAX_SIDE || neg.len() > MAX_SIDE {
        // Over-cap sides are undefined -> NaN, like empty (wave63: the
        // direct API allocated pos+neg unbounded; the op already capped).
        return f64::NAN;
    }
    // Non-finite scores: NaN tie-grouping never advanced (infinite loop)
    // and inf produced a fake finite AUC. Undefined -> NaN (wave32).
    if pos.iter().chain(neg.iter()).any(|x| !x.is_finite()) {
        return f64::NAN;
    }
    let mut all: Vec<(f64, bool)> = Vec::with_capacity(pos.len() + neg.len());
    for &s in pos {
        all.push((s, true));
    }
    for &s in neg {
        all.push((s, false));
    }
    all.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let mut rank_sum_pos = 0f64;
    let mut i = 0usize;
    while i < all.len() {
        let mut j = i + 1;
        while j < all.len() && all[j].0 == all[i].0 {
            j += 1;
        }
        let avg_rank = (i + j + 1) as f64 / 2.0;
        for item in &all[i..j] {
            if item.1 {
                rank_sum_pos += avg_rank;
            }
        }
        i = j;
    }
    let n_pos = pos.len() as f64;
    let n_neg = neg.len() as f64;
    (rank_sum_pos - n_pos * (n_pos + 1.0) / 2.0) / (n_pos * n_neg)
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "auc" => {
            check_fields(input, &["pos", "neg"], "auc")?;
            // Both caps before any element conversion, so a mistyped
            // element cannot mask an over-cap side (wave63).
            for k in ["pos", "neg"] {
                let a = input[k]
                    .as_array()
                    .ok_or_else(|| err(format!("{k} required")))?;
                if a.len() > MAX_SIDE {
                    return Err(err(format!("{k} out of range")));
                }
            }
            let get = |k: &str| -> Result<Vec<f64>, OrganelleError> {
                let a = input[k].as_array().unwrap();
                a.iter()
                    .map(|v| {
                        // Integers beyond 2^53 round through f64 and can
                        // silently become ties; reject (float form of a
                        // representable value stays accepted).
                        if let Some(u) = v.as_u64() {
                            if u > (1u64 << 53) {
                                return Err(err("integer beyond exact f64 range"));
                            }
                        }
                        if let Some(i) = v.as_i64() {
                            if i.unsigned_abs() > (1u64 << 53) {
                                return Err(err("integer beyond exact f64 range"));
                            }
                        }
                        v.as_f64()
                            .filter(|x| x.is_finite())
                            .ok_or_else(|| err("finite numbers required"))
                    })
                    .collect()
            };
            let (pos, neg) = (get("pos")?, get("neg")?);
            if pos.is_empty() || neg.is_empty() {
                return Err(err("pos/neg must be non-empty"));
            }
            Ok(serde_json::json!({"auc": auc_mann_whitney(&pos, &neg),
                "n_pos": pos.len(), "n_neg": neg.len()}))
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
        name: "auc".to_string(),
        codon: "au".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference Mann-Whitney AUC organelle (inventory A14)".to_string(),
        contracts: vec![Contract {
            op: "auc".to_string(),
            description: "Mann-Whitney AUC, average ranks for ties".to_string(),
            input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["pos","neg"],"properties":{"pos":{"type":"array","minItems":1,"maxItems":1000000,"items":{"type":"number"}},"neg":{"type":"array","minItems":1,"maxItems":1000000,"items":{"type":"number"}}}}),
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
