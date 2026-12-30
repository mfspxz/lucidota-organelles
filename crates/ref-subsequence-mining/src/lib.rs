//! ref-subsequence-mining (codon `sm`) — frequent contiguous subsequence
//! mining (workflow discovery). Acquired wave2 lane3 cap299 from unmapped
//! `algo:open-sable-workflow-discovery` ("frequent contiguous subsequence
//! mining, PrefixSpan family"). Exact n-gram support counting with maximal
//! marking; bounded input, fail-closed. Support = #sequences containing the
//! pattern at least once; occurrences = total (overlapping) count.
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
use std::collections::{BTreeMap, BTreeSet};
pub fn mine(
    seqs: &[Vec<String>],
    min_support: usize,
    max_len: usize,
) -> Result<Value, OrganelleError> {
    if seqs.is_empty() {
        return Err(err("mine: sequences required"));
    }
    if min_support == 0 || min_support > seqs.len() {
        return Err(err("mine: min_support in 1..=sequences"));
    }
    if !(2..=16).contains(&max_len) {
        return Err(err("mine: max_len in 2..=16"));
    }
    // Wave29: sequence count and token size were unbounded (direct mine()
    // also accepted empty tokens the organelle boundary rejects).
    if seqs.len() > 10_000 {
        return Err(err("mine: at most 10000 sequences"));
    }
    if seqs.iter().map(|s| s.len()).sum::<usize>() > 1_000_000 {
        return Err(err("mine: input too large"));
    }
    // Wave59: empty sequences inflated the count min_support is
    // measured against; padded/blank/control tokens are non-canonical
    // identities; the token bound is chars, not bytes.
    if seqs.iter().any(|s| s.is_empty()) {
        return Err(err("mine: sequences must be non-empty"));
    }
    if seqs.iter().flatten().any(|t| {
        t.is_empty()
            || t.chars().count() > 256
            || t.trim() != t.as_str()
            || t.trim().is_empty()
            || t.chars().any(char::is_control)
    }) {
        return Err(err("mine: tokens must be canonical 1..=256 chars"));
    }
    // pattern -> (support set of seq idx, occurrences)
    let mut map: BTreeMap<Vec<String>, (BTreeSet<usize>, usize)> = BTreeMap::new();
    for (i, seq) in seqs.iter().enumerate() {
        for len in 2..=max_len.min(seq.len()) {
            for w in seq.windows(len) {
                // Wave59: distinct-pattern budget. The frequent cap
                // below only applies after the counting map has grown
                // to every distinct window; fail closed while building.
                if !map.contains_key(w) && map.len() >= 100_000 {
                    return Err(err("mine: too many distinct patterns (cap 100000)"));
                }
                let e = map.entry(w.to_vec()).or_default();
                e.0.insert(i);
                e.1 += 1;
            }
        }
    }
    let freq: Vec<_> = map
        .iter()
        .filter(|(_, v)| v.0.len() >= min_support)
        .collect();
    // Wave29: unbounded pattern output (and quadratic maximal marking over
    // it) — fail closed before the maximal pass.
    if freq.len() > 10_000 {
        return Err(err("mine: too many frequent patterns (cap 10000)"));
    }
    // maximal: no longer frequent pattern with same support contains it contiguously
    let is_max = |p: &Vec<String>, sup: usize| {
        !freq.iter().any(|(q, v)| {
            q.len() > p.len() && v.0.len() == sup && q.windows(p.len()).any(|w| w == p.as_slice())
        })
    };
    let mut rows: Vec<Value> = freq
        .iter()
        .map(|(p, v)| {
            serde_json::json!({
        "pattern":p,"support":v.0.len(),"occurrences":v.1,"maximal":is_max(p,v.0.len())})
        })
        .collect();
    rows.sort_by(|a, b| {
        b["support"]
            .as_u64()
            .cmp(&a["support"].as_u64())
            .then(
                b["pattern"]
                    .as_array()
                    .unwrap()
                    .len()
                    .cmp(&a["pattern"].as_array().unwrap().len()),
            )
            .then(a["pattern"].to_string().cmp(&b["pattern"].to_string()))
    });
    Ok(serde_json::json!({"sequences":seqs.len(),"min_support":min_support,"patterns":rows}))
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "mine" => {
            // Wave59: unknown/typo'd fields were silently ignored.
            let obj = input
                .as_object()
                .ok_or_else(|| err("mine: input must be object"))?;
            for k in obj.keys() {
                if !["sequences", "min_support", "max_len"].contains(&k.as_str()) {
                    return Err(err(format!("mine: unknown field {k:?}")));
                }
            }
            let raw = input["sequences"]
                .as_array()
                .ok_or_else(|| err("sequences: array of token arrays"))?;
            let mut seqs = Vec::new();
            for s in raw {
                let a = s
                    .as_array()
                    .ok_or_else(|| err("each sequence must be an array"))?;
                seqs.push(
                    a.iter()
                        .map(|t| {
                            t.as_str()
                                .filter(|x| !x.is_empty())
                                .map(str::to_string)
                                .ok_or_else(|| err("tokens must be non-empty strings"))
                        })
                        .collect::<Result<Vec<_>, _>>()?,
                );
            }
            // Wave29: present-but-mistyped max_len silently defaulted to 4;
            // absent keeps the default. Huge u64 values must not truncate.
            let bounded = |v: &Value, what: &str| -> Result<usize, OrganelleError> {
                // Wave59: integral floats (2.0) are valid JSON Schema
                // integers the host gate accepts; accept them here.
                if let Some(n) = v.as_u64() {
                    return usize::try_from(n).map_err(|_| err(format!("{what} too large")));
                }
                match v.as_f64() {
                    Some(f) if f.is_finite() && f.fract() == 0.0 && f >= 0.0 => {
                        if f > usize::MAX as f64 {
                            Err(err(format!("{what} too large")))
                        } else {
                            Ok(f as usize)
                        }
                    }
                    _ => Err(err(format!("{what} must be a non-negative integer"))),
                }
            };
            let max_len = match input.get("max_len") {
                None => 4,
                Some(v) => bounded(v, "max_len")?,
            };
            mine(
                &seqs,
                bounded(
                    input
                        .get("min_support")
                        .ok_or_else(|| err("min_support required"))?,
                    "min_support",
                )?,
                max_len,
            )
        }
        _ => Err(OrganelleError::not_found(format!("unknown op {op}"))),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(), name: "subsequence-mining".to_string(), codon: "sm".to_string(),
        version: "1.0.0".to_string(), description: "Frequent contiguous subsequence mining for workflow discovery (open-sable.workflow-discovery)".to_string(),
        contracts: vec![Contract { op: "mine".to_string(), description: "frequent contiguous patterns with support/occurrences/maximal".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["sequences","min_support"],"properties":{"sequences":{"type":"array","minItems":1,"maxItems":10000,"items":{"type":"array","minItems":1,"items":{"type":"string","minLength":1,"maxLength":256}}},"min_support":{"type":"integer","minimum":1},"max_len":{"type":"integer","minimum":2,"maximum":16}}}), mutation_class: None, required_capability: None }],
        authority: Authority { mutation_class: MutationClass::ReadOnly, declared_valence: Valence::Proven, required_capability: None, granted_capabilities: vec![] },
        transports: Transport::all().to_vec(),
        receipt_policy: ReceiptPolicy { content_addressed: true, algorithm: RECEIPT_ALGORITHM.into(), chain: true },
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
    fn seqs() -> Vec<Vec<String>> {
        vec![
            vec!["a".into(), "b".into(), "c".into(), "a".into(), "b".into()],
            vec!["x".into(), "a".into(), "b".into(), "c".into()],
            vec!["a".into(), "b".into(), "d".into()],
        ]
    }
    #[test]
    fn manifest_validates() {
        assert!(organelle_manifest::validate_manifest_json(
            &serde_json::to_value(manifest()).unwrap()
        )
        .is_ok());
    }
    #[test]
    fn support_and_occurrences() {
        let o = mine(&seqs(), 2, 3).unwrap();
        let p = o["patterns"].as_array().unwrap();
        let ab = p
            .iter()
            .find(|r| r["pattern"] == serde_json::json!(["a", "b"]))
            .unwrap();
        assert_eq!(ab["support"], 3);
        assert_eq!(ab["occurrences"], 4);
        assert_eq!(ab["maximal"], true);
        let abc = p
            .iter()
            .find(|r| r["pattern"] == serde_json::json!(["a", "b", "c"]))
            .unwrap();
        assert_eq!(abc["support"], 2);
        assert_eq!(abc["maximal"], true);
        let bc = p
            .iter()
            .find(|r| r["pattern"] == serde_json::json!(["b", "c"]))
            .unwrap();
        assert_eq!(bc["maximal"], false);
    }
    #[test]
    fn below_support_excluded() {
        let o = mine(&seqs(), 3, 4).unwrap();
        assert!(o["patterns"]
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["support"].as_u64().unwrap() >= 3));
    }
    #[test]
    fn deterministic_order() {
        assert_eq!(mine(&seqs(), 2, 3).unwrap(), mine(&seqs(), 2, 3).unwrap());
    }
    #[test]
    fn fail_closed() {
        assert!(mine(&[], 1, 2).is_err());
        assert!(mine(&seqs(), 0, 2).is_err());
        assert!(mine(&seqs(), 9, 2).is_err());
        assert!(mine(&seqs(), 1, 1).is_err());
    }
}
