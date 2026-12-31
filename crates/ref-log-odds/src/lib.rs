//! ref-log-odds (codon `od`) — Bayesian evidence combination in
//! log-odds form: logit(posterior) = logit(prior) + sum log LR_i,
//! LR from a stated likelihood ratio or from sensitivity /
//! false-positive-rate with observed present/absent. Acquired wave6
//! cap312 from unmapped
//! `algo:6b-bayesian-evidence-combination-log-odds-form`.
//! Conditional independence of evidence given the hypothesis is the
//! load-bearing assumption and is stated in every output (dependent
//! evidence double-counts — Dempster-Shafer `ds` / subjective logic
//! `sj` are the sibling treatments). Numerically stable sigmoid for
//! extreme log-odds. Fail-closed: prior/sens/fpr outside (0,1),
//! LR <= 0 or non-finite, empty evidence, ambiguous evidence item.
use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
use organelle_manifest::{
    Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
    MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
};
use serde_json::Value;
use std::sync::Arc;
fn err(m: impl Into<String>) -> OrganelleError {
    OrganelleError::new("rejected", m)
}

/// Wave95: error echoes were unbounded and carried control/bidi/format
/// characters verbatim (log/terminal spoofing, megabyte error strings).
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
fn is_invisible(c: char) -> bool {
    matches!(c, '\u{00ad}' | '\u{061c}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
        | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2064}' | '\u{feff}')
}
fn prob(v: &Value, what: &str) -> Result<f64, OrganelleError> {
    let x = v
        .as_f64()
        .ok_or_else(|| err(format!("{what}: numeric required")))?;
    if !(x > 0.0 && x < 1.0) {
        return Err(err(format!("{what}: (0,1) exclusive required")));
    }
    Ok(x)
}
pub fn logit(p: f64) -> f64 {
    (p / (1.0 - p)).ln()
}
pub fn sigmoid(x: f64) -> f64 {
    // stable for |x| large
    if x >= 0.0 {
        1.0 / (1.0 + (-x).exp())
    } else {
        let e = x.exp();
        e / (1.0 + e)
    }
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
pub fn combine(input: &Value) -> Result<Value, OrganelleError> {
    // Wave61: unknown top-level/evidence fields silently ignored,
    // duplicate evidence names double-counted, padded/blank/control
    // names accepted, name bound counted bytes not chars.
    check_fields(input, &["prior_prob", "evidence"], "input")?;
    let prior = prob(&input["prior_prob"], "prior_prob")?;
    let ev = input["evidence"]
        .as_array()
        .ok_or_else(|| err("evidence: array required"))?;
    if ev.is_empty() || ev.len() > 10_000 {
        return Err(err("evidence: 1..=10000 items required"));
    }
    let mut lo = logit(prior);
    let mut rows = Vec::with_capacity(ev.len());
    let mut seen_names = std::collections::HashSet::new();
    for e in ev {
        check_fields(
            e,
            &[
                "name",
                "likelihood_ratio",
                "sensitivity",
                "false_positive_rate",
                "observed",
            ],
            "evidence[]",
        )?;
        let name = e["name"]
            .as_str()
            .ok_or_else(|| err("evidence[].name: string required"))?;
        if name.is_empty()
            || name.chars().count() > 256
            || name.trim() != name
            || name.chars().any(|c| c.is_control() || is_invisible(c))
        {
            return Err(err("evidence[].name: 1..=256 chars, unpadded, no controls"));
        }
        if !seen_names.insert(name.to_string()) {
            return Err(err(format!("duplicate evidence name {}", echo(name))));
        }
        if e.get("likelihood_ratio").is_some() && e.get("observed").is_some() {
            return Err(err("evidence[]: observed only with sensitivity form"));
        }
        let has_lr = e.get("likelihood_ratio").is_some();
        let has_sf = e.get("sensitivity").is_some() || e.get("false_positive_rate").is_some();
        if has_lr == has_sf {
            return Err(err("evidence[]: exactly one of likelihood_ratio or sensitivity+false_positive_rate required"));
        }
        let lr = if has_lr {
            // Wave95: integer LR beyond 2^53 rounds silently as f64.
            if let Some(u) = e["likelihood_ratio"].as_u64() {
                if u > (1u64 << 53) {
                    return Err(err(
                        "evidence[].likelihood_ratio: integer beyond exact f64 range",
                    ));
                }
            }
            let x = e["likelihood_ratio"]
                .as_f64()
                .ok_or_else(|| err("evidence[].likelihood_ratio: numeric required"))?;
            if !(x > 0.0 && x.is_finite()) {
                return Err(err("evidence[].likelihood_ratio: finite >0 required"));
            }
            x
        } else {
            let sens = prob(&e["sensitivity"], "evidence[].sensitivity")?;
            let fpr = prob(&e["false_positive_rate"], "evidence[].false_positive_rate")?;
            let observed = e["observed"].as_bool().ok_or_else(|| {
                err("evidence[].observed: boolean required with sensitivity form")
            })?;
            if observed {
                sens / fpr
            } else {
                (1.0 - sens) / (1.0 - fpr)
            }
        };
        if !lr.is_finite() || lr <= 0.0 {
            return Err(err("evidence[]: likelihood ratio overflow"));
        }
        let contrib = lr.ln();
        lo += contrib;
        if !lo.is_finite() {
            return Err(err("evidence[]: log-odds overflow"));
        }
        rows.push(serde_json::json!({"name": name, "likelihood_ratio": lr,
            "log_lr": contrib, "running_log_odds": lo, "running_prob": sigmoid(lo)}));
    }
    Ok(
        serde_json::json!({"prior_prob": prior, "prior_log_odds": logit(prior),
        "evidence": rows, "posterior_log_odds": lo, "posterior_prob": sigmoid(lo),
        "assumption": "evidence conditionally independent given hypothesis; dependent evidence double-counts"}),
    )
}
pub fn convert(input: &Value) -> Result<Value, OrganelleError> {
    check_fields(input, &["prob", "log_odds"], "input")?;
    match (input.get("prob"), input.get("log_odds")) {
        (Some(p), None) => {
            let p = prob(p, "prob")?;
            Ok(serde_json::json!({"prob": p, "log_odds": logit(p), "odds": p / (1.0 - p)}))
        }
        (None, Some(x)) => {
            let x = x
                .as_f64()
                .ok_or_else(|| err("log_odds: numeric required"))?;
            // exp(x) overflows above ln(f64::MAX); inf odds serialized as
            // JSON null before wave30
            if !x.is_finite() || x > f64::MAX.ln() {
                return Err(err("log_odds: finite and <= ln(f64::MAX) required"));
            }
            Ok(serde_json::json!({"log_odds": x, "prob": sigmoid(x), "odds": x.exp()}))
        }
        _ => Err(err("exactly one of prob or log_odds required")),
    }
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "combine" => combine(input),
        "convert" => convert(input),
        _ => Err(OrganelleError::not_found(format!(
            "unknown op {}",
            echo(op)
        ))),
    }
}
pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "log-odds".to_string(),
        codon: "od".to_string(),
        version: "1.0.0".to_string(),
        description:
            "Bayesian evidence combination in log-odds form (likelihood-ratio accumulation)"
                .to_string(),
        contracts: vec![
            Contract {
                op: "combine".to_string(),
                description: "Posterior from prior + independent evidence likelihood ratios"
                    .to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["prior_prob","evidence"],"properties":{"prior_prob":{"type":"number","minimum":0,"maximum":1},"evidence":{"type":"array","minItems":1,"maxItems":10000,"items":{"type":"object","additionalProperties":false,"required":["name"],"properties":{"name":{"type":"string","minLength":1,"maxLength":256},"likelihood_ratio":{"type":"number"},"sensitivity":{"type":"number","minimum":0,"maximum":1},"false_positive_rate":{"type":"number","minimum":0,"maximum":1},"observed":{"type":"boolean"}}}}}}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "convert".to_string(),
                description: "Convert between probability, odds and log-odds".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{"prob":{"type":"number","minimum":0,"maximum":1},"log_odds":{"type":"number"}}}),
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
        _c: &CallContext,
        _h: &dyn HostRef,
        op: &str,
        input: Value,
    ) -> Result<Value, OrganelleError> {
        handle_op(op, &input)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn manifest_validates() {
        assert!(organelle_manifest::validate_manifest_json(
            &serde_json::to_value(manifest()).unwrap()
        )
        .is_ok());
    }
    #[test]
    fn combine_exact() {
        // prior 0.1, LR 9 then LR 1/3: odds 1/9*9*(1/3)=1/3, p=1/4
        let o = combine(&serde_json::json!({"prior_prob":0.1,"evidence":[
            {"name":"a","likelihood_ratio":9.0},
            {"name":"b","likelihood_ratio":1.0/3.0}]}))
        .unwrap();
        assert!((o["posterior_prob"].as_f64().unwrap() - 0.25).abs() < 1e-12);
        assert!((o["evidence"][0]["running_prob"].as_f64().unwrap() - 0.5).abs() < 1e-12);
    }
    #[test]
    fn sens_fpr_form() {
        // sens .9 fpr .1 observed: LR=9; absent: LR=.1/.9=1/9
        let o = combine(&serde_json::json!({"prior_prob":0.5,"evidence":[
            {"name":"test","sensitivity":0.9,"false_positive_rate":0.1,"observed":true}]}))
        .unwrap();
        assert!((o["posterior_prob"].as_f64().unwrap() - 0.9).abs() < 1e-12);
        let o = combine(&serde_json::json!({"prior_prob":0.5,"evidence":[
            {"name":"test","sensitivity":0.9,"false_positive_rate":0.1,"observed":false}]}))
        .unwrap();
        assert!((o["posterior_prob"].as_f64().unwrap() - 0.1).abs() < 1e-12);
    }
    #[test]
    fn neutral_evidence_no_change() {
        let o = combine(&serde_json::json!({"prior_prob":0.3,"evidence":[
            {"name":"noise","likelihood_ratio":1.0}]}))
        .unwrap();
        assert!((o["posterior_prob"].as_f64().unwrap() - 0.3).abs() < 1e-12);
    }
    #[test]
    fn extreme_log_odds_stable() {
        let o = convert(&serde_json::json!({"log_odds": 709.0})).unwrap();
        assert_eq!(o["prob"], 1.0);
        let o = convert(&serde_json::json!({"log_odds": -800.0})).unwrap();
        assert_eq!(o["prob"], 0.0);
        let o = convert(&serde_json::json!({"prob": 0.75})).unwrap();
        assert!((o["log_odds"].as_f64().unwrap() - 3f64.ln()).abs() < 1e-12);
        assert!((o["odds"].as_f64().unwrap() - 3.0).abs() < 1e-12);
    }
    #[test]
    fn fail_closed() {
        assert!(combine(&serde_json::json!({"prior_prob":0.0,"evidence":[
            {"name":"a","likelihood_ratio":2.0}]}))
        .is_err());
        assert!(combine(&serde_json::json!({"prior_prob":0.5,"evidence":[]})).is_err());
        assert!(combine(&serde_json::json!({"prior_prob":0.5,"evidence":[
            {"name":"a","likelihood_ratio":0.0}]}))
        .is_err());
        assert!(combine(&serde_json::json!({"prior_prob":0.5,"evidence":[
            {"name":"a","likelihood_ratio":2.0,"sensitivity":0.9,
             "false_positive_rate":0.1,"observed":true}]}))
        .is_err());
        assert!(convert(&serde_json::json!({"prob":0.5,"log_odds":0.0})).is_err());
        assert!(handle_op("x", &serde_json::json!({})).is_err());
    }
}
