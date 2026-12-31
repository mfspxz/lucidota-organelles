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
        description: "reference system-clock time organelle".to_string(),
        contracts: vec![
            Contract {
                op: "now".to_string(),
                description: "current UTC time".to_string(),
                input_schema: serde_json::json!({"type": "object", "additionalProperties": false, "properties": {}}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "tick".to_string(),
                description: "monotonic nanoseconds since organelle start".to_string(),
                input_schema: serde_json::json!({"type": "object", "additionalProperties": false, "properties": {}}),
                mutation_class: None,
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

fn bounded(s: &str) -> String {
    s.chars()
        .take(64)
        .map(|c| if c.is_control() { '?' } else { c })
        .collect()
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
            let obj = input
                .as_object()
                .ok_or_else(|| OrganelleError::failed("input must be an empty object"))?;
            if let Some(k) = obj.keys().next() {
                return Err(OrganelleError::failed(format!(
                    "unknown field \"{}\" for op {op}",
                    bounded(k)
                )));
            }
        }
        match op {
            "now" => {
                let dur = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default();
                Ok(serde_json::json!({
                    "utc_iso": iso_from_unix(dur.as_secs(), dur.subsec_micros()),
                    "unix_secs": dur.as_secs(),
                }))
            }
            "tick" => Ok(serde_json::json!({
                "monotonic_nanos": self.start.elapsed().as_nanos() as u64,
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
