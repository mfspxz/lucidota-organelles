//! ref-dempster-shafer (codon `ds`) — Dempster-Shafer belief combination.
//! Acquired wave3 laneA cap303 from unmapped `algo:6a-dempster-shafer-theory`.
//! Frame = caller-named hypotheses; each source assigns mass to subsets
//! (focal elements, comma-joined names; "" or "theta" = whole frame).
//! Dempster's rule with explicit conflict K; total conflict (K=1) rejects
//! fail-closed instead of dividing by zero. Outputs combined masses,
//! belief/plausibility per hypothesis, pignistic probabilities.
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

use std::collections::BTreeMap;
type Mass = BTreeMap<Vec<String>, f64>;
fn parse_source(v: &Value, frame: &[String]) -> Result<Mass, OrganelleError> {
    let obj = v
        .as_object()
        .ok_or_else(|| err("sources[]: object of subset->mass required"))?;
    if obj.len() > 512 {
        return Err(err("sources[]: <= 512 focal elements"));
    }
    let mut m: Mass = BTreeMap::new();
    let mut sum = 0f64;
    for (k, val) in obj {
        // Wave94: subset keys were unbounded (split/clone/sort of an
        // arbitrary-length key, echoed whole on error). A subset of a
        // <=64 frame needs at most 64 parts.
        if k.len() > 16384 || k.matches(',').count() >= 64 {
            return Err(err(format!("subset key too large: {}", echo(k))));
        }
        if val.is_null() {
            return Err(err("mass: null not allowed"));
        }
        let mass = val
            .as_f64()
            .filter(|x| x.is_finite() && *x >= 0.0)
            .ok_or_else(|| err(format!("mass must be finite >= 0, got {}", type_name(val))))?;
        let subset: Vec<String> = if k.is_empty() || k == "theta" {
            frame.to_vec()
        } else {
            let mut s: Vec<String> = k.split(',').map(|x| x.trim().to_string()).collect();
            s.sort();
            let before = s.len();
            s.dedup();
            if s.len() != before {
                return Err(err(format!("duplicate hypothesis in subset {}", echo(k))));
            }
            if s.iter().any(|x| !frame.contains(x)) {
                return Err(err(format!("unknown hypothesis in subset {}", echo(k))));
            }
            s
        };
        if subset.is_empty() {
            return Err(err("empty focal element (mass on empty set)"));
        }
        // Wave61: duplicate canonical focal elements ("A" + " A ",
        // "theta" + "", "A,B" + "B,A") were silently merged by summing.
        if m.contains_key(&subset) {
            return Err(err(format!("duplicate focal element {}", echo(k))));
        }
        m.insert(subset, mass);
        sum += mass;
    }
    if (sum - 1.0).abs() > 1e-9 {
        return Err(err(format!("source masses must sum to 1, got {sum}")));
    }
    // Wave61: normalize within-tolerance sums so belief/plausibility
    // can never exceed 1 (1.0000000005 was accepted unnormalized).
    Ok(m.into_iter()
        .map(|(s, v)| (s, v / sum))
        .filter(|(_, v)| *v > 0.0)
        .collect())
}
pub fn combine(frame: &[String], sources: &[Value]) -> Result<Value, OrganelleError> {
    if !(2..=64).contains(&frame.len()) {
        return Err(err("frame: 2..=64 hypotheses required"));
    }
    let mut f = frame.to_vec();
    f.sort();
    f.dedup();
    if f.len() != frame.len()
        || f.iter().any(|x| {
            x.is_empty()
                || x.chars().count() > 64
                || x.contains(',')
                || x == "theta"
                // Wave61: padded/control names were distinct hypotheses
                // subset keys (trimmed) could never address.
                || x.trim() != x.as_str()
                // Wave129: extended invisibles / non-ASCII spaces
                // mint lookalike hypotheses subset keys cannot
                // distinguish.
                || x.chars().any(|c| {
                    c.is_control()
                        || is_invisible(c)
                        || (c.is_whitespace() && c != ' ')
                })
        })
    {
        return Err(err(
            "frame: unique hypotheses, 1..=64 chars, no comma, not \"theta\"",
        ));
    }
    if sources.is_empty() || sources.len() > 64 {
        return Err(err("sources: 1..=64 required"));
    }
    let mut acc = parse_source(&sources[0], &f)?;
    let mut conflicts = Vec::new();
    for s in &sources[1..] {
        let other = parse_source(s, &f)?;
        let mut next: Mass = BTreeMap::new();
        let mut k = 0f64;
        for (a, ma) in &acc {
            for (b, mb) in &other {
                let inter: Vec<String> = a.iter().filter(|x| b.contains(x)).cloned().collect();
                if inter.is_empty() {
                    k += ma * mb;
                } else {
                    *next.entry(inter).or_insert(0.0) += ma * mb;
                    if next.len() > 8192 {
                        return Err(err("combined focal elements > 8192"));
                    }
                }
            }
        }
        // Wave129: Dempster's rule is undefined only at K = 1
        // exactly; the 1 - 1e-12 gate rejected defined combinations
        // (K = 1 - 5e-13 normalizes exactly). The denom check below
        // is the fail-closed guard for no non-conflict mass.
        if k >= 1.0 {
            return Err(err(format!(
                "total conflict K={k}: Dempster rule undefined"
            )));
        }
        conflicts.push(k);
        // Wave94: divide by the actual non-conflict mass sum, not
        // (1 - k) by cancellation: near total conflict (K = 1-4e-12)
        // masses summed to 1.000022 instead of 1.
        let denom: f64 = next.values().sum();
        if denom <= 0.0 || !denom.is_finite() {
            return Err(err("total conflict: no non-conflict mass"));
        }
        acc = next.into_iter().map(|(s, m)| (s, m / denom)).collect();
    }
    let masses: serde_json::Map<String, Value> = acc
        .iter()
        .map(|(s, m)| (s.join(","), serde_json::json!(m)))
        .collect();
    let mut bel = serde_json::Map::new();
    let mut pl = serde_json::Map::new();
    let mut pig = serde_json::Map::new();
    for h in &f {
        let b: f64 = acc
            .iter()
            .filter(|(s, _)| s.len() == 1 && &s[0] == h)
            .map(|(_, m)| *m)
            .sum();
        let p: f64 = acc
            .iter()
            .filter(|(s, _)| s.contains(h))
            .map(|(_, m)| *m)
            .sum();
        let g: f64 = acc
            .iter()
            .filter(|(s, _)| s.contains(h))
            .map(|(s, m)| *m / s.len() as f64)
            .sum();
        bel.insert(h.clone(), serde_json::json!(b));
        pl.insert(h.clone(), serde_json::json!(p));
        pig.insert(h.clone(), serde_json::json!(g));
    }
    Ok(
        serde_json::json!({"frame":f,"sources":sources.len(),"conflict":conflicts,
      "masses":masses,"belief":bel,"plausibility":pl,"pignistic":pig}),
    )
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    // Wave61: unknown op masked by input-shape errors; unknown fields
    // silently ignored.
    if op != "combine" {
        return Err(OrganelleError::not_found(format!(
            "unknown op {}",
            echo(op)
        )));
    }
    let obj = input
        .as_object()
        .ok_or_else(|| err("input: object required"))?;
    if let Some(k) = obj
        .keys()
        .find(|k| !["frame", "sources"].contains(&k.as_str()))
    {
        return Err(err(format!("unknown field {}", echo(k))));
    }
    match op {
        "combine" => {
            let frame_v = field(input, "frame")?;
            let frame: Vec<String> = frame_v
                .as_array()
                .ok_or_else(|| err(format!("frame: array required, got {}", type_name(frame_v))))?
                .iter()
                .map(|x| {
                    x.as_str()
                        .map(|s| s.to_string())
                        .ok_or_else(|| err(format!("frame: strings only, got {}", type_name(x))))
                })
                .collect::<Result<_, _>>()?;
            let sources_v = field(input, "sources")?;
            let sources = sources_v.as_array().ok_or_else(|| {
                err(format!(
                    "sources: array required, got {}",
                    type_name(sources_v)
                ))
            })?;
            combine(&frame, sources)
        }
        _ => unreachable!("op checked above"),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(), name: "dempster-shafer".to_string(), codon: "ds".to_string(),
        version: "1.0.0".to_string(), description: "Dempster-Shafer belief combination with conflict, belief/plausibility, pignistic probabilities".to_string(),
        contracts: vec![Contract { op: "combine".to_string(), description: "combine mass functions over a hypothesis frame".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["frame","sources"],"properties":{"frame":{"type":"array","minItems":2,"maxItems":64,"description":"unique hypotheses; duplicates rejected by handler (validator subset has no uniqueItems)","items":{"type":"string","minLength":1,"maxLength":64}},"sources":{"type":"array","minItems":1,"maxItems":64,"items":{"type":"object","description":"at most 512 focal elements; enforced by handler (validator subset has no maxProperties)","additionalProperties":{"type":"number","minimum":0}}}}}), mutation_class: Some(MutationClass::ReadOnly), required_capability: None }],
        authority: Authority { mutation_class: MutationClass::ReadOnly, declared_valence: Valence::Proven, required_capability: None, granted_capabilities: vec![] },
        transports: Transport::all().to_vec(),
        receipt_policy: ReceiptPolicy { content_addressed: true, algorithm: RECEIPT_ALGORITHM.to_string(), chain: true },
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
    fn run(s: Value) -> Result<Value, OrganelleError> {
        handle_op("combine", &s)
    }
    #[test]
    fn manifest_validates() {
        assert!(organelle_manifest::validate_manifest_json(
            &serde_json::to_value(manifest()).unwrap()
        )
        .is_ok());
    }
    #[test]
    fn classic_two_source() {
        // m1(A)=.6,m1(theta)=.4 ; m2(A)=.5,m2(B)=.5
        // K=.6*.5=.3 ; m(A)=(.3+.2)/.7=.714.., m(B)=(.2)/.7=.2857 (theta&B=.4*.5)
        let o=run(serde_json::json!({"frame":["A","B"],"sources":[{"A":0.6,"theta":0.4},{"A":0.5,"B":0.5}]})).unwrap();
        assert!((o["conflict"][0].as_f64().unwrap() - 0.3).abs() < 1e-12);
        assert!((o["masses"]["A"].as_f64().unwrap() - 0.5 / 0.7).abs() < 1e-12);
        assert!((o["belief"]["A"].as_f64().unwrap() - 0.5 / 0.7).abs() < 1e-12);
        assert!(
            (o["pignistic"]["A"].as_f64().unwrap() + o["pignistic"]["B"].as_f64().unwrap() - 1.0)
                .abs()
                < 1e-12
        );
    }
    #[test]
    fn vacuous_source_identity() {
        let o =
            run(serde_json::json!({"frame":["A","B"],"sources":[{"A":0.7,"B":0.3},{"theta":1.0}]}))
                .unwrap();
        assert!((o["masses"]["A"].as_f64().unwrap() - 0.7).abs() < 1e-12);
        assert_eq!(o["conflict"][0], 0.0);
    }
    #[test]
    fn subset_mass_bel_pl_gap() {
        let o = run(serde_json::json!({"frame":["A","B","C"],"sources":[{"A,B":0.8,"C":0.2}]}))
            .unwrap();
        assert_eq!(o["belief"]["A"], 0.0);
        assert!((o["plausibility"]["A"].as_f64().unwrap() - 0.8).abs() < 1e-12);
        assert!((o["pignistic"]["A"].as_f64().unwrap() - 0.4).abs() < 1e-12);
    }
    #[test]
    fn total_conflict_rejected() {
        assert!(
            run(serde_json::json!({"frame":["A","B"],"sources":[{"A":1.0},{"B":1.0}]})).is_err()
        );
    }
    #[test]
    fn fail_closed() {
        assert!(run(serde_json::json!({"frame":["A"],"sources":[{"A":1.0}]})).is_err());
        assert!(run(serde_json::json!({"frame":["A","B"],"sources":[{"A":0.5}]})).is_err());
        assert!(run(serde_json::json!({"frame":["A","B"],"sources":[{"Z":1.0}]})).is_err());
        assert!(handle_op("x", &serde_json::json!({})).is_err());
    }
}
