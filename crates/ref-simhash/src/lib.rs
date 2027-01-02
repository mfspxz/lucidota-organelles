//! ref-simhash (codon `sx`) — Charikar 2002 SimHash: weighted feature
//! hashing into a 64-bit fingerprint; Hamming distance estimates cosine
//! similarity. Acquired wave3 laneA cap302 from unmapped
//! `algo:5b-simhash-the-theorem-charikar-2002`. Feature hash = first 8
//! bytes of sha256(token) big-endian; bit i set iff weighted vote > 0.
//! Exact deterministic; fail-closed on empty/zero-weight/non-finite input.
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

/// Wave129: extended invisible set (variation selectors incl.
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
        | '\u{00a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}'
        | '\u{202f}' | '\u{205f}' | '\u{3000}'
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
/// Wave129: missing vs null vs mistyped were conflated into one
/// message; distinguish them (schema `required` is not `null`).
fn field<'a>(input: &'a Value, key: &str) -> Result<&'a Value, OrganelleError> {
    match input.get(key) {
        None => Err(err(format!("{key}: missing (required)"))),
        Some(Value::Null) => Err(err(format!("{key}: null not allowed"))),
        Some(v) => Ok(v),
    }
}

use sha2::{Digest, Sha256};
fn feature_hash(token: &str) -> u64 {
    let h = Sha256::digest(token.as_bytes());
    u64::from_be_bytes(h[..8].try_into().unwrap())
}
pub fn fingerprint(features: &[(String, f64)]) -> Result<Value, OrganelleError> {
    if features.is_empty() || features.len() > 10_000 {
        return Err(err("fingerprint: 1..=10000 features required"));
    }
    // Wave129: vote summation order flipped bits near
    // cancellation ((1e6 + 5e-11) - 1e6 == 0 but (1e6 - 1e6) + 5e-11
    // > 0). Validate, then sum in canonical token order so
    // permutations of the same feature set fingerprint identically.
    let mut canon: Vec<(String, f64)> = Vec::with_capacity(features.len());
    for (idx, (tok, w)) in features.iter().enumerate() {
        // Wave61: padded/blank/control tokens were hashed as distinct
        // identities while case was folded.
        // Wave94: cap is chars, not bytes (multibyte tokens were
        // refused early), and invisible/format/bidi characters minted
        // lookalike token identities.
        // Wave165: decomposed accents, Kelvin/Angstrom signs and
        // dotted capital I minted lookalike/colliding identities
        // under case folding.
        if tok.is_empty()
            || tok.chars().count() > 256
            || tok.trim() != tok.as_str()
            || tok.chars().any(|c| {
                c.is_control()
                    || is_invisible(c)
                    || matches!(c,
                        '\u{0300}'..='\u{036f}' | '\u{0483}'..='\u{0489}'
                        | '\u{1ab0}'..='\u{1aff}' | '\u{1dc0}'..='\u{1dff}'
                        | '\u{20d0}'..='\u{20ff}' | '\u{fe20}'..='\u{fe2f}'
                        | '\u{0130}' | '\u{212a}' | '\u{212b}')
            })
        {
            return Err(err(format!(
                "fingerprint: features[{idx}] token 1..=256 chars, unpadded, no controls/invisibles"
            )));
        }
        if !w.is_finite() || *w == 0.0 || w.abs() > 1_000_000.0 {
            return Err(err(format!(
                "fingerprint: features[{idx}] weight finite non-zero, |w| <= 1e6"
            )));
        }
        canon.push((tok.to_lowercase(), *w));
    }
    // Duplicate tokens are pinned weighted multiplicity (wave61);
    // canonical order still makes permutations agree.
    canon.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
    let mut votes = [0f64; 64];
    let mut total = 0f64;
    for (tok, w) in &canon {
        let h = feature_hash(tok);
        total += w.abs();
        for (i, vote) in votes.iter_mut().enumerate() {
            if (h >> i) & 1 == 1 {
                *vote += w;
            } else {
                *vote -= w;
            }
        }
    }
    let mut fp = 0u64;
    for (i, vote) in votes.iter().enumerate() {
        if *vote > 0.0 {
            fp |= 1u64 << i;
        }
    }
    Ok(
        serde_json::json!({"fingerprint":format!("{fp:016x}"),"bits_set":fp.count_ones(),
      "features":features.len(),"total_weight":total}),
    )
}
fn parse_fp(v: &Value, key: &str) -> Result<u64, OrganelleError> {
    if v.is_null() {
        return Err(err(format!("{key}: null not allowed")));
    }
    let s = v.as_str().ok_or_else(|| {
        err(format!(
            "{key}: 16-hex fingerprint required, got {}",
            type_name(v)
        ))
    })?;
    if s.len() != 16 || !s.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(err(format!("{key}: 16-hex fingerprint required")));
    }
    u64::from_str_radix(s, 16).map_err(|_| err(format!("{key}: bad hex")))
}
pub fn distance(a: u64, b: u64) -> Value {
    let d = (a ^ b).count_ones();
    // Charikar: cos(theta) ~= cos(pi * d / 64)
    let cos_est = (std::f64::consts::PI * d as f64 / 64.0).cos();
    serde_json::json!({"hamming":d,"similarity":1.0-d as f64/64.0,"cosine_estimate":cos_est})
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    // Wave61: unknown op masked by input-shape errors, unknown fields
    // (top-level and per-feature) silently ignored, count cap fired
    // only after converting every feature.
    let allowed: &[&str] = match op {
        "fingerprint" => &["features"],
        "distance" => &["a", "b"],
        _ => {
            return Err(OrganelleError::not_found(format!(
                "unknown op {}",
                echo(op)
            )))
        }
    };
    let obj = input
        .as_object()
        .ok_or_else(|| err(format!("input: object required, got {}", type_name(input))))?;
    if let Some(k) = obj.keys().find(|k| !allowed.contains(&k.as_str())) {
        return Err(err(format!(
            "unknown field {} ({})",
            echo(k),
            type_name(&obj[k])
        )));
    }
    match op {
        "fingerprint" => {
            let features = field(input, "features")?;
            let arr = features.as_array().ok_or_else(|| {
                err(format!(
                    "features: array required, got {}",
                    type_name(features)
                ))
            })?;
            if arr.len() > 10_000 {
                return Err(err("fingerprint: 1..=10000 features required"));
            }
            let mut f = Vec::new();
            for (idx, x) in arr.iter().enumerate() {
                // Wave165: element errors name index and shape;
                // weight null is distinct from mistyped.
                match x {
                    Value::String(s) => f.push((s.clone(), 1.0)),
                    Value::Object(o) => {
                        if let Some(k) = o
                            .keys()
                            .find(|k| !["token", "weight"].contains(&k.as_str()))
                        {
                            return Err(err(format!(
                                "unknown field features[{idx}].{} ({})",
                                echo(k),
                                type_name(&o[k])
                            )));
                        }
                        let token = field(x, "token").map_err(|e| {
                            err(format!(
                                "features[{idx}].token: {}",
                                e.message.split(": ").nth(1).unwrap_or("required")
                            ))
                        })?;
                        f.push((
                            token
                                .as_str()
                                .ok_or_else(|| {
                                    err(format!(
                                        "features[{idx}].token: string required, got {}",
                                        type_name(token)
                                    ))
                                })?
                                .to_string(),
                            // absent weight defaults to 1.0; present-but-mistyped
                            // must not silently default (wave30)
                            match x.get("weight") {
                                None => 1.0,
                                Some(Value::Null) => {
                                    return Err(err(format!(
                                        "features[{idx}].weight: null not allowed"
                                    )))
                                }
                                Some(w) => w.as_f64().ok_or_else(|| {
                                    err(format!(
                                        "features[{idx}].weight: numeric required, got {}",
                                        type_name(w)
                                    ))
                                })?,
                            },
                        ))
                    }
                    _ => {
                        return Err(err(format!(
                            "features[{idx}]: string or {{token,weight}} required, got {}",
                            type_name(x)
                        )))
                    }
                }
            }
            fingerprint(&f)
        }
        "distance" => Ok(distance(
            parse_fp(field(input, "a")?, "a")?,
            parse_fp(field(input, "b")?, "b")?,
        )),
        _ => unreachable!("op checked above"),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "simhash".to_string(),
        codon: "sx".to_string(),
        version: "1.0.0".to_string(),
        description: "SimHash fingerprint + Hamming distance (Charikar 2002); strict canonical input handling".to_string(),
        contracts: vec![
            Contract {
                op: "fingerprint".to_string(),
                description: "64-bit SimHash of weighted features; strict canonical input handling".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["features"],"properties":{"features":{"type":"array","minItems":1,"maxItems":10000,"items":{"maxLength":256,"description":"string token 1..=256 chars, or closed {token,weight} object: token 1..=256 chars, weight finite non-zero |w|<=1e6; enforced by handler (validator subset has no anyOf)"}}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "distance".to_string(),
                description: "Hamming distance + cosine estimate of two fingerprints; strict canonical input handling".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["a","b"],"properties":{"a":{"type":"string","pattern":"^[0-9a-fA-F]{16}$"},"b":{"type":"string","pattern":"^[0-9a-fA-F]{16}$"}}}),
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
    fn f(v: &[&str]) -> Vec<(String, f64)> {
        v.iter().map(|s| (s.to_string(), 1.0)).collect()
    }
    #[test]
    fn manifest_validates() {
        assert!(organelle_manifest::validate_manifest_json(
            &serde_json::to_value(manifest()).unwrap()
        )
        .is_ok());
    }
    #[test]
    fn identical_zero_distance() {
        let a = fingerprint(&f(&["capability", "gap", "detection"])).unwrap();
        let fp = parse_fp(&a["fingerprint"], "a").unwrap();
        assert_eq!(distance(fp, fp)["hamming"], 0);
        assert_eq!(distance(fp, fp)["cosine_estimate"], 1.0);
    }
    #[test]
    fn order_and_case_invariant() {
        assert_eq!(
            fingerprint(&f(&["Alpha", "beta"])).unwrap()["fingerprint"],
            fingerprint(&f(&["beta", "alpha"])).unwrap()["fingerprint"]
        );
    }
    #[test]
    fn near_dup_closer_than_disjoint() {
        let base = parse_fp(
            &fingerprint(&f(&[
                "capability",
                "gap",
                "detection",
                "organelle",
                "registry",
                "chain",
                "receipt",
                "proof",
            ]))
            .unwrap()["fingerprint"],
            "x",
        )
        .unwrap();
        let near = parse_fp(
            &fingerprint(&f(&[
                "capability",
                "gap",
                "detection",
                "organelle",
                "registry",
                "chain",
                "receipt",
                "evidence",
            ]))
            .unwrap()["fingerprint"],
            "x",
        )
        .unwrap();
        let far = parse_fp(
            &fingerprint(&f(&[
                "banana", "tractor", "velvet", "harbor", "quilt", "meadow", "cinder", "plaza",
            ]))
            .unwrap()["fingerprint"],
            "x",
        )
        .unwrap();
        assert!((base ^ near).count_ones() < (base ^ far).count_ones());
    }
    #[test]
    fn weight_dominates() {
        let o = fingerprint(&[("solo".into(), 100.0), ("other".into(), 1.0)]).unwrap();
        assert_eq!(o["fingerprint"], format!("{:016x}", feature_hash("solo")));
    }
    #[test]
    fn fail_closed() {
        assert!(fingerprint(&[]).is_err());
        assert!(fingerprint(&[("x".into(), 0.0)]).is_err());
        assert!(handle_op(
            "distance",
            &serde_json::json!({"a":"zz","b":"0123456789abcdef"})
        )
        .is_err());
        assert!(handle_op("x", &serde_json::json!({})).is_err());
    }
}
