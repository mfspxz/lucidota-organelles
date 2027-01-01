//! ref-fellegi-sunter (codon `fs`) — Fellegi–Sunter record linkage
//! (1969): per-field agreement weight log2(m/u), disagreement weight
//! log2((1-m)/(1-u)), total weight W, posterior odds = prior odds *
//! 2^W; classify by upper/lower weight thresholds into
//! match / possible / non-match (the FS decision rule with an
//! explicit clerical-review region). Acquired wave6 cap311 from
//! unmapped `algo:1a-fellegi-sunter-1969-the-foundation-full-derivation`.
//! m = P(agree | match), u = P(agree | non-match), caller-supplied
//! (estimation/EM is a separate capability, not silently invented).
//! Conditional independence of fields given match status is the FS
//! assumption and is stated in every output. Fail-closed: m/u/prior
//! outside (0,1), empty fields, upper <= lower thresholds.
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

/// Wave130: extended invisible set (variation selectors incl.
/// supplement, tag chars, Hangul fillers, grapheme joiner, braille
/// blank, ...) — the wave94/95 set let these mint lookalike
/// identities and leak through error echoes.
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
fn type_name(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}
/// Wave130: missing vs null vs mistyped were conflated into one
/// message; distinguish them (schema `required` is not `null`).
fn field<'a>(input: &'a Value, key: &str, path: &str) -> Result<&'a Value, OrganelleError> {
    match input.get(key) {
        None => Err(err(format!("{path}: missing (required)"))),
        Some(Value::Null) => Err(err(format!("{path}: null not allowed"))),
        Some(v) => Ok(v),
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
fn canonical_name(v: &Value, what: &str) -> Result<String, OrganelleError> {
    let name = v
        .as_str()
        .ok_or_else(|| err(format!("{what}: string required, got {}", type_name(v))))?;
    // Wave62: padded/blank/control names were distinct identities that
    // bypassed duplicate guards; bound promised chars but counted bytes.
    // Wave130: non-ASCII spaces (NBSP/ideographic) minted lookalike
    // identities duplicate detection could not see.
    if name.trim() != name
        || name.is_empty()
        || name
            .chars()
            .any(|c| c.is_control() || is_invisible(c) || (c.is_whitespace() && c != ' '))
    {
        return Err(err(format!("{what}: canonical name required")));
    }
    if name.chars().count() > 256 {
        return Err(err(format!("{what}: 1..=256 chars required")));
    }
    Ok(name.to_string())
}
fn prob(v: &Value, what: &str) -> Result<f64, OrganelleError> {
    let x = v
        .as_f64()
        .ok_or_else(|| err(format!("{what}: numeric required, got {}", type_name(v))))?;
    if !(x > 0.0 && x < 1.0) {
        return Err(err(format!("{what}: (0,1) exclusive required")));
    }
    Ok(x)
}
/// (total weight W, per-field rows) for one comparison vector.
pub fn weight(fields: &Value) -> Result<(f64, Vec<Value>), OrganelleError> {
    let arr = fields
        .as_array()
        .ok_or_else(|| err(format!("fields: array required, got {}", type_name(fields))))?;
    if arr.is_empty() || arr.len() > 1024 {
        return Err(err("fields: 1..=1024 required"));
    }
    let mut rows = Vec::with_capacity(arr.len());
    let mut names = std::collections::BTreeSet::new();
    let mut weighted: Vec<(String, f64)> = Vec::with_capacity(arr.len());
    for (i, f) in arr.iter().enumerate() {
        check_fields(f, &["name", "m", "u", "agree"], "fields[]")?;
        let name = canonical_name(
            field(f, "name", &format!("fields[{i}].name"))?,
            &format!("fields[{i}].name"),
        )?;
        if !names.insert(name.clone()) {
            return Err(err("fields[]: duplicate field name"));
        }
        let m = prob(
            field(f, "m", &format!("fields[{i}].m"))?,
            &format!("fields[{i}].m"),
        )?;
        let u = prob(
            field(f, "u", &format!("fields[{i}].u"))?,
            &format!("fields[{i}].u"),
        )?;
        let agree_v = field(f, "agree", &format!("fields[{i}].agree"))?;
        let agree = agree_v.as_bool().ok_or_else(|| {
            err(format!(
                "fields[{i}].agree: boolean required, got {}",
                type_name(agree_v)
            ))
        })?;
        // Wave95: ratio over/underflowed f64 at extreme m/u while the
        // log2 weight itself is finite; compute in the log domain.
        let w = if agree {
            m.log2() - u.log2()
        } else {
            (1.0 - m).log2() - (1.0 - u).log2()
        };
        if !w.is_finite() {
            return Err(err("fields[]: weight overflow (m/u ratio)"));
        }
        weighted.push((name.clone(), w));
        rows.push(serde_json::json!({"name": name, "m": m, "u": u, "agree": agree, "weight": w}));
    }
    // Wave130: summation in input order made the same field set
    // total differ under permutation; names are unique, so sum in
    // canonical name order.
    weighted.sort_by(|a, b| a.0.cmp(&b.0));
    let total: f64 = weighted.iter().map(|(_, w)| w).sum();
    if !total.is_finite() {
        return Err(err("fields: total weight overflow"));
    }
    Ok((total, rows))
}
pub fn score(input: &Value) -> Result<Value, OrganelleError> {
    check_fields(input, &["prior_match_prob", "fields"], "input")?;
    let prior = prob(
        field(input, "prior_match_prob", "prior_match_prob")?,
        "prior_match_prob",
    )?;
    let (w, rows) = weight(field(input, "fields", "fields")?)?;
    let lr = 2f64.powf(w);
    let post_odds = prior / (1.0 - prior) * lr;
    if !lr.is_finite() || !post_odds.is_finite() {
        return Err(err("score: likelihood ratio overflow"));
    }
    Ok(
        serde_json::json!({"fields": rows, "total_weight": w, "likelihood_ratio": lr,
        "prior_match_prob": prior, "posterior_odds": post_odds,
        "posterior_match_prob": post_odds / (1.0 + post_odds),
        "assumption": "fields conditionally independent given match status (Fellegi-Sunter)"}),
    )
}
pub fn classify(input: &Value) -> Result<Value, OrganelleError> {
    check_fields(input, &["upper", "lower", "pairs"], "input")?;
    let upper_v = field(input, "upper", "upper")?;
    let upper = upper_v.as_f64().ok_or_else(|| {
        err(format!(
            "upper: numeric required, got {}",
            type_name(upper_v)
        ))
    })?;
    let lower_v = field(input, "lower", "lower")?;
    let lower = lower_v.as_f64().ok_or_else(|| {
        err(format!(
            "lower: numeric required, got {}",
            type_name(lower_v)
        ))
    })?;
    if !upper.is_finite() || !lower.is_finite() || upper <= lower {
        return Err(err("thresholds: finite upper > lower required"));
    }
    let pairs_v = field(input, "pairs", "pairs")?;
    let pairs = pairs_v
        .as_array()
        .ok_or_else(|| err(format!("pairs: array required, got {}", type_name(pairs_v))))?;
    if pairs.is_empty() || pairs.len() > 10_000 {
        return Err(err("pairs: 1..=10000 required"));
    }
    let (mut nm, mut np, mut nn) = (0u64, 0u64, 0u64);
    let mut rows = Vec::with_capacity(pairs.len());
    let mut ids = std::collections::BTreeSet::new();
    for (i, p) in pairs.iter().enumerate() {
        check_fields(p, &["id", "fields"], "pairs[]")?;
        let id = canonical_name(
            field(p, "id", &format!("pairs[{i}].id"))?,
            &format!("pairs[{i}].id"),
        )?;
        if !ids.insert(id.clone()) {
            return Err(err("pairs[]: duplicate pair id"));
        }
        let (w, _) = weight(field(p, "fields", &format!("pairs[{i}].fields"))?)?;
        let class = if w >= upper {
            nm += 1;
            "match"
        } else if w <= lower {
            nn += 1;
            "non_match"
        } else {
            np += 1;
            "possible"
        };
        rows.push(serde_json::json!({"id": id, "total_weight": w, "class": class}));
    }
    Ok(
        serde_json::json!({"pairs": rows, "upper": upper, "lower": lower,
        "counts": {"match": nm, "possible": np, "non_match": nn},
        "assumption": "fields conditionally independent given match status (Fellegi-Sunter)"}),
    )
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "score" => score(input),
        "classify" => classify(input),
        _ => Err(OrganelleError::not_found(format!(
            "unknown op {}",
            echo(op)
        ))),
    }
}
pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "fellegi-sunter".to_string(),
        codon: "fs".to_string(),
        version: "1.0.0".to_string(),
        description:
            "Fellegi-Sunter (1969) record-linkage weights, posterior and threshold classification"
                .to_string(),
        contracts: vec![
            Contract {
                op: "score".to_string(),
                description:
                    "Total weight, likelihood ratio and posterior match probability for one pair"
                        .to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["prior_match_prob","fields"],"properties":{"prior_match_prob":{"type":"number","minimum":0,"maximum":1,"description":"(0,1) exclusive (handler-enforced; validator subset refuses exclusiveMinimum)"},"fields":{"type":"array","minItems":1,"maxItems":1024,"description":"field names unique (handler-enforced; validator subset refuses uniqueItems)","items":{"type":"object","additionalProperties":false,"required":["name","m","u","agree"],"properties":{"name":{"type":"string","minLength":1,"maxLength":256},"m":{"type":"number","minimum":0,"maximum":1,"description":"(0,1) exclusive (handler-enforced)"},"u":{"type":"number","minimum":0,"maximum":1,"description":"(0,1) exclusive (handler-enforced)"},"agree":{"type":"boolean"}}}}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "classify".to_string(),
                description:
                    "Match/possible/non-match classification of pairs by weight thresholds"
                        .to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["upper","lower","pairs"],"properties":{"upper":{"type":"number"},"lower":{"type":"number"},"pairs":{"type":"array","minItems":1,"maxItems":10000,"description":"pair ids unique (handler-enforced)","items":{"type":"object","additionalProperties":false,"required":["id","fields"],"properties":{"id":{"type":"string","minLength":1,"maxLength":256},"fields":{"type":"array","minItems":1,"maxItems":1024,"description":"field names unique (handler-enforced; validator subset refuses uniqueItems)","items":{"type":"object","additionalProperties":false,"required":["name","m","u","agree"],"properties":{"name":{"type":"string","minLength":1,"maxLength":256},"m":{"type":"number","minimum":0,"maximum":1,"description":"(0,1) exclusive (handler-enforced)"},"u":{"type":"number","minimum":0,"maximum":1,"description":"(0,1) exclusive (handler-enforced)"},"agree":{"type":"boolean"}}}}}}}}}),
                mutation_class: Some(MutationClass::ReadOnly),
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
    fn fields(agree: [bool; 2]) -> Value {
        serde_json::json!([
        {"name":"surname","m":0.9,"u":0.01,"agree":agree[0]},
        {"name":"dob","m":0.95,"u":0.001,"agree":agree[1]}])
    }
    #[test]
    fn manifest_validates() {
        assert!(organelle_manifest::validate_manifest_json(
            &serde_json::to_value(manifest()).unwrap()
        )
        .is_ok());
    }
    #[test]
    fn weights_exact() {
        let (w, rows) = weight(&fields([true, true])).unwrap();
        assert!((rows[0]["weight"].as_f64().unwrap() - 90f64.log2()).abs() < 1e-12);
        assert!((w - (90f64.log2() + 950f64.log2())).abs() < 1e-12);
        let (w2, _) = weight(&fields([false, false])).unwrap();
        let expect = (0.1f64 / 0.99).log2() + (0.05f64 / 0.999).log2();
        assert!((w2 - expect).abs() < 1e-12);
    }
    #[test]
    fn posterior_exact() {
        // prior 0.001, both agree: LR=90*950=85500
        let o = score(&serde_json::json!({"prior_match_prob":0.001,"fields":fields([true,true])}))
            .unwrap();
        assert!((o["likelihood_ratio"].as_f64().unwrap() - 85500.0).abs() < 1e-6);
        let odds = 0.001 / 0.999 * 85500.0;
        assert!((o["posterior_match_prob"].as_f64().unwrap() - odds / (1.0 + odds)).abs() < 1e-12);
    }
    #[test]
    fn disagreement_lowers_posterior() {
        let hi = score(&serde_json::json!({"prior_match_prob":0.5,"fields":fields([true,true])}))
            .unwrap();
        let lo = score(&serde_json::json!({"prior_match_prob":0.5,"fields":fields([false,false])}))
            .unwrap();
        assert!(hi["posterior_match_prob"].as_f64().unwrap() > 0.99);
        assert!(lo["posterior_match_prob"].as_f64().unwrap() < 0.01);
    }
    #[test]
    fn classify_three_regions() {
        let o = classify(&serde_json::json!({"upper":10.0,"lower":0.0,"pairs":[
            {"id":"a","fields":fields([true,true])},
            {"id":"b","fields":fields([true,false])},
            {"id":"c","fields":fields([false,false])}]}))
        .unwrap();
        assert_eq!(
            o["counts"],
            serde_json::json!({"match":1,"possible":1,"non_match":1})
        );
        assert_eq!(o["pairs"][1]["class"], "possible");
    }
    #[test]
    fn fail_closed() {
        assert!(
            score(&serde_json::json!({"prior_match_prob":1.0,"fields":fields([true,true])}))
                .is_err()
        );
        assert!(score(&serde_json::json!({"prior_match_prob":0.5,"fields":[]})).is_err());
        assert!(score(&serde_json::json!({"prior_match_prob":0.5,"fields":[
            {"name":"x","m":1.0,"u":0.1,"agree":true}]}))
        .is_err());
        assert!(
            classify(&serde_json::json!({"upper":0.0,"lower":0.0,"pairs":[
            {"id":"a","fields":fields([true,true])}]}))
            .is_err()
        );
        assert!(handle_op("x", &serde_json::json!({})).is_err());
    }
}
