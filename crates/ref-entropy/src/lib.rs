//! ref-entropy (codon `en`) — exact port of
//! remote-migrations/diogenes/ALGOS/shannon_entropy.py
//! (batch4 lane Q). ReadOnly, Proven.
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

/// Wave133: extended invisible set (variation selectors incl.
/// supplement, tag chars, Hangul fillers, grapheme joiner, braille
/// blank, ...) — the earlier set leaked these through error echoes;
/// truncation is now marked with U+2026.
fn is_invisible(c: char) -> bool {
    matches!(c,
        '\u{00ad}' | '\u{034f}' | '\u{061c}' | '\u{115f}' | '\u{1160}'
        | '\u{17b4}' | '\u{17b5}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
        | '\u{2028}' | '\u{2029}' | '\u{202a}'..='\u{202e}'
        | '\u{2060}'..='\u{206f}' | '\u{2800}' | '\u{3164}'
        | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}'
        | '\u{e0001}' | '\u{e0020}'..='\u{e007f}' | '\u{e0100}'..='\u{e01ef}')
}
fn echo(s: &str) -> String {
    let mut out: String = s
        .chars()
        .take(64)
        .map(|c| {
            if c.is_control() || is_invisible(c) {
                '?'
            } else {
                c
            }
        })
        .collect();
    if s.chars().count() > 64 {
        out.push('\u{2026}');
    }
    out
}
/// Wave133: name the actual JSON shape; non-object inputs and
/// mistyped fields were masked behind a generic "required".
fn shape(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}
/// Wave133: missing vs null vs mistyped are distinct error classes.
fn field<'a>(input: &'a Value, key: &str) -> Result<&'a Value, OrganelleError> {
    input
        .get(key)
        .ok_or_else(|| err(format!("{key}: missing required field")))
}
#[allow(dead_code)]
fn req_str<'a>(input: &'a Value, key: &str) -> Result<&'a str, OrganelleError> {
    let v = field(input, key)?;
    v.as_str()
        .ok_or_else(|| err(format!("{key}: expected string, got {}", shape(v))))
}
#[allow(dead_code)]
fn req_array<'a>(input: &'a Value, key: &str) -> Result<&'a Vec<Value>, OrganelleError> {
    let v = field(input, key)?;
    v.as_array()
        .ok_or_else(|| err(format!("{key}: expected array, got {}", shape(v))))
}
#[allow(dead_code)]
fn f64_list(v: &Value) -> Result<Vec<f64>, OrganelleError> {
    v.as_array()
        .ok_or_else(|| err(format!("observations: expected array, got {}", shape(v))))?
        .iter()
        .enumerate()
        .map(|(i, x)| {
            x.as_f64().filter(|f| f.is_finite()).ok_or_else(|| {
                err(format!(
                    "observations[{i}]: expected finite number, got {}",
                    shape(x)
                ))
            })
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

pub fn shannon_entropy_probs(probs: &[f64]) -> f64 {
    let e = -probs
        .iter()
        .filter(|&&p| p > 0.0)
        .map(|p| p * p.log2())
        .sum::<f64>();
    if e == 0.0 {
        0.0 // normalize -0.0
    } else {
        e
    }
}
fn check_keys(input: &Value, allowed: &[&str]) -> Result<(), OrganelleError> {
    let obj = input
        .as_object()
        .ok_or_else(|| err(format!("object input required, got {}", shape(input))))?;
    if let Some(k) = obj.keys().find(|k| !allowed.contains(&k.as_str())) {
        return Err(err(format!("unknown field {}", echo(k))));
    }
    Ok(())
}

pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "entropy" => {
            check_keys(input, &["observations", "is_distribution"])?;
            // Optional parsed first: a mistyped is_distribution must not
            // be masked by observations shape/cap errors (wave65).
            let is_dist = match input.get("is_distribution") {
                None => false,
                Some(v) => v.as_bool().ok_or_else(|| {
                    err(format!(
                        "is_distribution: expected boolean, got {}",
                        shape(v)
                    ))
                })?,
            };
            let xs = req_array(input, "observations")?;
            if xs.len() > 1_000_000 {
                return Err(err("observations capped at 1000000"));
            }
            if xs.is_empty() && !is_dist {
                return Ok(serde_json::json!({"entropy": 0.0, "n": 0}));
            }
            let probs: Vec<f64> = if is_dist {
                let p = f64_list(&input["observations"])?;
                let sum: f64 = p.iter().sum();
                if p.iter().any(|&x| x < 0.0) || (sum - 1.0).abs() > 1e-6 {
                    return Err(err("distribution must sum to 1"));
                }
                // Within-tolerance sums (e.g. 1.0000005) otherwise yield
                // negative entropy; normalize to an exact distribution.
                p.iter().map(|x| x / sum).collect()
            } else {
                // Counter over JSON values (Python Counter parity: 1 == 1.0 == True).
                fn key(x: &Value) -> String {
                    match x {
                        Value::Bool(b) => format!("i:{}", i64::from(*b)),
                        Value::Number(n) => {
                            if let Some(i) = n.as_i64() {
                                format!("i:{i}")
                            } else if let Some(u) = n.as_u64() {
                                format!("u:{u}")
                            } else {
                                let f = n.as_f64().unwrap_or(f64::NAN);
                                if f == f.trunc() && f.abs() < 9.223_372_036_854_776e18 {
                                    format!("i:{}", f as i64)
                                } else if f == f.trunc()
                                    && (0.0..1.844_674_407_370_955_2e19).contains(&f)
                                {
                                    // 1e19 == 10000000000000000000 (Counter parity)
                                    format!("u:{}", f as u64)
                                } else {
                                    format!("f:{}", f.to_bits())
                                }
                            }
                        }
                        other => format!("j:{other}"),
                    }
                }
                let mut counts: std::collections::HashMap<String, usize> =
                    std::collections::HashMap::new();
                for x in xs {
                    *counts.entry(key(x)).or_insert(0) += 1;
                }
                let total = xs.len() as f64;
                let mut cs: Vec<usize> = counts.into_values().collect();
                cs.sort_unstable();
                cs.iter().map(|c| *c as f64 / total).collect()
            };
            Ok(serde_json::json!({"entropy": shannon_entropy_probs(&probs),
                "n": xs.len(), "n_distinct_or_bins": probs.len()}))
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
        name: "entropy".to_string(),
        codon: "en".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference Shannon entropy organelle (ALGOS shannon_entropy.py port)"
            .to_string(),
        contracts: vec![Contract {
            op: "entropy".to_string(),
            description: "Shannon entropy (bits) of observations or a probability distribution"
                .to_string(),
            input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["observations"],"properties":{"observations":{"type":"array","maxItems":1000000,"description":"any JSON values counted when is_distribution is false (empty allowed, entropy 0); when true, finite numbers >= 0 that sum to 1 within 1e-6 (handler-enforced)"},"is_distribution":{"type":"boolean","description":"default false"}}}),
            mutation_class: Some(MutationClass::ReadOnly),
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
