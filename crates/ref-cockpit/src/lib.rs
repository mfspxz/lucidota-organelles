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

/// Wave132: extended invisible set (variation selectors incl.
/// supplement, tag chars, Hangul fillers, grapheme joiner, braille
/// blank, ...) — the wave97 set leaked these through error echoes;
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
/// Wave132: name the actual JSON shape; non-object inputs and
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

fn ratio(a: u64, b: u64) -> f64 {
    // Callers validate a <= b; b == 0 is the consistent 0/0 case,
    // defined as 1.0 upstream. No clamp: impossible counts are rejected,
    // not laundered into clean-looking ratios. a < b must not saturate
    // to 1.0 through f64 rounding of huge counts.
    if b == 0 || a == b {
        1.0
    } else {
        let r = a as f64 / b as f64;
        if r >= 1.0 {
            1.0 - 2f64.powi(-53)
        } else {
            r
        }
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
        "metrics" => {
            check_keys(
                input,
                &[
                    "claims_with_evidence",
                    "total_claims_emitted",
                    "displayed_ok",
                    "unknown_displayed_as_ok",
                    "exports_missing_audit_step",
                ],
            )?;
            // Wave132: missing vs null vs mistyped are distinct.
            let g = |k: &str| match input.get(k) {
                None => Err(err(format!("missing field {k}"))),
                Some(v) => v
                    .as_u64()
                    .ok_or_else(|| err(format!("{k}: expected u64 integer, got {}", shape(v)))),
            };
            let (cwe, tce, dok, uok, ema) = (
                g("claims_with_evidence")?,
                g("total_claims_emitted")?,
                g("displayed_ok")?,
                g("unknown_displayed_as_ok")?,
                g("exports_missing_audit_step")?,
            );
            if cwe > tce {
                return Err(err(
                    "claims_with_evidence cannot exceed total_claims_emitted",
                ));
            }
            Ok(serde_json::json!({
                "anti_slop_ratio": ratio(cwe, tce),
                // f64 sum: dok + uok as i64 overflows at i64::MAX.
                "cockpit_honesty": if dok == 0 && uok == 0 { 1.0 }
                    else {
                        let h = dok as f64 / (dok as f64 + uok as f64);
                        if uok > 0 && h >= 1.0 { 1.0 - 2f64.powi(-53) } else { h }
                    },
                // Exact count, not an f64 approximation of it.
                "audit_debt": ema}))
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
        name: "cockpit".to_string(),
        codon: "ck".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference cockpit metrics organelle (ALGOS cockpit_metrics.py port)"
            .to_string(),
        contracts: vec![Contract {
            op: "metrics".to_string(),
            description: "Anti-slop ratio, cockpit honesty, audit debt (labelled composition)"
                .to_string(),
            input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["claims_with_evidence","total_claims_emitted","displayed_ok","unknown_displayed_as_ok","exports_missing_audit_step"],"properties":{"claims_with_evidence":{"type":"integer","minimum":0,"maximum":18446744073709551615u64,"description":"claims_with_evidence <= total_claims_emitted (handler-enforced)"},"total_claims_emitted":{"type":"integer","minimum":0,"maximum":18446744073709551615u64},"displayed_ok":{"type":"integer","minimum":0,"maximum":18446744073709551615u64},"unknown_displayed_as_ok":{"type":"integer","minimum":0,"maximum":18446744073709551615u64},"exports_missing_audit_step":{"type":"integer","minimum":0,"maximum":18446744073709551615u64}}}),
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
