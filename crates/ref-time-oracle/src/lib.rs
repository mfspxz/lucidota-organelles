//! org-018 — Reference organelle: time-oracle (codon `to`).
//!
//! System-clock time. Declared valence: Candidate — the clock is
//! unverified; callers must not treat it as attested time.

use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
use organelle_manifest::{
    Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
    MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
};
use serde_json::Value;
use std::sync::Arc;
use std::time::Instant;

fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "time-oracle".to_string(),
        codon: "to".to_string(),
        version: "1.0.0".to_string(),
        description: "reference system-clock time organelle (Candidate: clock unverified, not attested); strict empty-object input, extended-invisible echoes masked, missing/null/mistyped named".to_string(),
        contracts: vec![
            Contract {
                op: "now".to_string(),
                description: "current UTC time from one captured instant; returns {utc_iso (microsecond precision), unix_secs}".to_string(),
                input_schema: serde_json::json!({"type": "object", "additionalProperties": false, "properties": {}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "tick".to_string(),
                description:
                    "monotonic nanoseconds since organelle start; returns {monotonic_nanos}"
                        .to_string(),
                input_schema: serde_json::json!({"type": "object", "additionalProperties": false, "properties": {}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
        ],
        authority: Authority {
            mutation_class: MutationClass::ReadOnly,
            declared_valence: Valence::Candidate,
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

fn invisible(c: char) -> bool {
    // Wave158: extended invisible set (variation selectors incl.
    // supplement, tag chars, Hangul fillers, grapheme joiner,
    // braille blank) — these leaked into error echoes/receipts.
    c.is_control()
        || matches!(c, '\u{00ad}' | '\u{034f}' | '\u{061c}' | '\u{115f}' | '\u{1160}'
                | '\u{17b4}' | '\u{17b5}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
                | '\u{2028}' | '\u{2029}' | '\u{202a}'..='\u{202e}'
                | '\u{2060}'..='\u{206f}' | '\u{2800}' | '\u{3164}'
                | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}' | '\u{e0001}'
                | '\u{e0020}'..='\u{e007f}' | '\u{e0100}'..='\u{e01ef}')
}

fn bounded(s: &str) -> String {
    let mut out: String = s
        .chars()
        .take(64)
        .map(|c| if invisible(c) { '?' } else { c })
        .collect();
    if s.chars().nth(64).is_some() {
        out.push('\u{2026}');
    }
    out
}

/// ISO-8601 UTC for one captured instant (Wave88: `now` previously
/// read the clock twice — utc_iso and unix_secs could straddle a
/// second boundary and disagree).
fn iso_from_unix(secs: u64, micros: u32) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let (h, mi, s) = (rem / 3600, (rem % 3600) / 60, rem % 60);
    // Civil-from-days (Hinnant), epoch shifted to 0000-03-01.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02}T{h:02}:{mi:02}:{s:02}.{micros:06}Z")
}

pub struct TimeOracle {
    manifest: OrganelleManifest,
    start: Instant,
}

pub fn organelle() -> Arc<dyn Organelle> {
    Arc::new(TimeOracle {
        manifest: manifest(),
        start: Instant::now(),
    })
}

impl Organelle for TimeOracle {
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
        // Wave56: input was ignored entirely — unknown/typo'd fields and
        // non-object inputs were silently accepted on direct handle.
        if matches!(op, "now" | "tick") {
            // Wave122: input errors are schema-class rejections,
            // not organelle failures.
            let obj = input.as_object().ok_or_else(|| {
                OrganelleError::new(
                    "rejected",
                    format!(
                        "input must be an empty object, got {}",
                        match &input {
                            Value::Null => "null",
                            Value::Bool(_) => "boolean",
                            Value::Number(_) => "number",
                            Value::String(_) => "string",
                            Value::Array(_) => "array",
                            Value::Object(_) => "object",
                        }
                    ),
                )
            })?;
            if let Some((k, v)) = obj.iter().next() {
                // Wave158: name the mistyped value's shape too.
                return Err(OrganelleError::new(
                    "rejected",
                    format!(
                        "unknown field \"{}\" (got {}) for op {op}",
                        bounded(k),
                        match v {
                            Value::Null => "null",
                            Value::Bool(_) => "boolean",
                            Value::Number(_) => "number",
                            Value::String(_) => "string",
                            Value::Array(_) => "array",
                            Value::Object(_) => "object",
                        }
                    ),
                ));
            }
        }
        match op {
            "now" => {
                // Wave122: a clock before the epoch fabricated
                // 1970-01-01 as if it were the current time; an
                // unverified clock (Candidate valence) must fail
                // honestly instead.
                let dur = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_err(|_| OrganelleError::failed("system clock is before the Unix epoch"))?;
                Ok(serde_json::json!({
                    "utc_iso": iso_from_unix(dur.as_secs(), dur.subsec_micros()),
                    "unix_secs": dur.as_secs(),
                }))
            }
            "tick" => Ok(serde_json::json!({
                // Wave122: saturate instead of truncating u128.
                "monotonic_nanos": u64::try_from(self.start.elapsed().as_nanos())
                    .unwrap_or(u64::MAX),
            })),
            _ => Err(OrganelleError::not_found(format!(
                "unknown op {}",
                bounded(op)
            ))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use organelle_host::Host;

    #[test]
    fn now_shape() {
        let h = Host::new();
        h.register(organelle()).unwrap();
        let ctx = CallContext::new("test", vec![]);
        let out = h
            .call(&ctx, "to", "now", serde_json::json!({}))
            .unwrap()
            .output;
        assert!(out["utc_iso"].as_str().unwrap().ends_with('Z'));
        assert!(out["unix_secs"].as_u64().unwrap() > 1_700_000_000);
    }

    #[test]
    fn tick_monotonic() {
        let h = Host::new();
        h.register(organelle()).unwrap();
        let ctx = CallContext::new("test", vec![]);
        let a = h
            .call(&ctx, "to", "tick", serde_json::json!({}))
            .unwrap()
            .output;
        let b = h
            .call(&ctx, "to", "tick", serde_json::json!({}))
            .unwrap()
            .output;
        assert!(b["monotonic_nanos"].as_u64().unwrap() >= a["monotonic_nanos"].as_u64().unwrap());
    }

    #[test]
    fn manifest_validates() {
        let m = serde_json::to_value(manifest()).unwrap();
        assert!(organelle_manifest::validate_manifest_json(&m).is_ok());
    }
}
