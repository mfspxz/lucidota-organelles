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
// Wave164: missing/null/mistyped distinct, naming the actual shape.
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

/// Wave93: unknown op/field echoes were unbounded and carried
/// control/bidi characters verbatim into error messages.
fn bounded_echo(s: &str) -> String {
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
        out.push('…');
    }
    out
}

/// Format/bidi/separator characters that mint lookalike identities
/// without being `char::is_control` (ZWSP, BOM, bidi controls,
/// U+2028/U+2029, word joiner, soft hyphen, Arabic letter mark).
fn is_invisible(c: char) -> bool {
    // Wave127: extended invisible set (variation selectors, tag
    // chars, Hangul fillers, grapheme joiner, braille blank, ...).
    matches!(c,
        '\u{00ad}' | '\u{034f}' | '\u{061c}' | '\u{115f}' | '\u{1160}'
        | '\u{17b4}' | '\u{17b5}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
        | '\u{2028}' | '\u{2029}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}'
        | '\u{2800}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}'
        | '\u{e0001}' | '\u{e0020}'..='\u{e007f}' | '\u{e0100}'..='\u{e01ef}')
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
            || t.chars().any(|c| c.is_control() || is_invisible(c))
    }) {
        return Err(err("mine: tokens must be canonical 1..=256 chars"));
    }
    // Wave93: total window work was unbounded — one 600k-token
    // sequence at max_len 16 cloned ~9.6M windows of Strings.
    // Budget the windows before counting, and intern tokens to
    // u32 ids so a window key is a small integer slice.
    let mut windows: u64 = 0;
    for seq in seqs {
        for len in 2..=max_len.min(seq.len()) {
            windows += (seq.len() - len + 1) as u64;
            if windows > 8_000_000 {
                return Err(err("mine: window work budget exceeded (cap 8000000)"));
            }
        }
    }
    let mut token_ids: BTreeMap<&str, u32> = BTreeMap::new();
    let mut id_tokens: Vec<&str> = Vec::new();
    let interned: Vec<Vec<u32>> = seqs
        .iter()
        .map(|seq| {
            seq.iter()
                .map(|t| {
                    *token_ids.entry(t.as_str()).or_insert_with(|| {
                        id_tokens.push(t.as_str());
                        (id_tokens.len() - 1) as u32
                    })
                })
                .collect()
        })
        .collect();
    // pattern -> (support set of seq idx, occurrences)
    let mut map: BTreeMap<Vec<u32>, (BTreeSet<usize>, usize)> = BTreeMap::new();
    for (i, seq) in interned.iter().enumerate() {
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
    // maximal: no longer frequent pattern with same support contains
    // it contiguously. Wave127: pairwise marking was O(F^2) (9000
    // frequent patterns took ~13s); enumerate each pattern's
    // subarrays (len <= 16, so <= 120) and mark same-support hits.
    let freq_support: std::collections::HashMap<&[u32], usize> = freq
        .iter()
        .map(|(p, v)| (p.as_slice(), v.0.len()))
        .collect();
    let mut non_maximal: std::collections::HashSet<&[u32]> = std::collections::HashSet::new();
    for (q, v) in &freq {
        for start in 0..q.len() {
            for end in start + 2..=q.len() {
                let sub = &q[start..end];
                if sub.len() < q.len() && freq_support.get(sub) == Some(&v.0.len()) {
                    non_maximal.insert(sub);
                }
            }
        }
    }
    let is_max = |p: &Vec<u32>, _sup: usize| !non_maximal.contains(p.as_slice());
    let mut rows: Vec<Value> = freq
        .iter()
        .map(|(p, v)| {
            serde_json::json!({
        "pattern":p.iter().map(|id| id_tokens[*id as usize]).collect::<Vec<_>>(),
        "support":v.0.len(),"occurrences":v.1,"maximal":is_max(p,v.0.len())})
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
            .then(
                a["pattern"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|v| v.as_str().unwrap())
                    .cmp(
                        b["pattern"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .map(|v| v.as_str().unwrap()),
                    ),
            )
    });
    Ok(serde_json::json!({"sequences":seqs.len(),"min_support":min_support,"patterns":rows}))
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "mine" => {
            // Wave59: unknown/typo'd fields were silently ignored.
            let obj = input
                .as_object()
                .ok_or_else(|| err(format!("mine: input must be object, got {}", shape(input))))?;
            for (k, v) in obj.iter() {
                if !["sequences", "min_support", "max_len"].contains(&k.as_str()) {
                    return Err(err(format!(
                        "mine: unknown field {} ({})",
                        bounded_echo(k),
                        shape(v)
                    )));
                }
            }
            let raw = match input.get("sequences") {
                None => return Err(err("missing field \"sequences\"")),
                Some(v) => v.as_array().ok_or_else(|| {
                    err(format!(
                        "mistyped field \"sequences\": want array of token arrays, got {}",
                        shape(v)
                    ))
                })?,
            };
            if raw.is_empty() {
                return Err(err("mine: empty sequences array"));
            }
            // Wave93: caps were checked in mine() only after every
            // token had been cloned; check shape/counts first.
            if raw.len() > 10_000 {
                return Err(err("mine: at most 10000 sequences"));
            }
            let mut total_tokens: usize = 0;
            for s in raw {
                let a = s.as_array().ok_or_else(|| {
                    err(format!("mistyped sequence: want array, got {}", shape(s)))
                })?;
                if a.is_empty() {
                    return Err(err("mine: empty sequence"));
                }
                total_tokens += a.len();
                if total_tokens > 1_000_000 {
                    return Err(err("mine: input too large"));
                }
                if a.iter()
                    .any(|t| t.as_str().is_some_and(|x| x.chars().count() > 256))
                {
                    return Err(err("mine: token exceeds 256 chars (oversize)"));
                }
            }
            let mut seqs = Vec::new();
            for s in raw {
                let a = s.as_array().ok_or_else(|| {
                    err(format!("mistyped sequence: want array, got {}", shape(s)))
                })?;
                if a.is_empty() {
                    return Err(err("mine: empty sequence"));
                }
                seqs.push(
                    a.iter()
                        .map(|t| match t.as_str() {
                            None => Err(err(format!(
                                "mistyped token: want string, got {}",
                                shape(t)
                            ))),
                            Some("") => Err(err("empty token: tokens must be non-empty")),
                            Some(x) => Ok(x.to_string()),
                        })
                        .collect::<Result<Vec<_>, _>>()?,
                );
            }
            // Wave29: present-but-mistyped max_len silently defaulted to 4;
            // absent keeps the default. Huge u64 values must not truncate.
            let bounded = |v: &Value, what: &str, max: u64| -> Result<usize, OrganelleError> {
                // Wave59: integral floats (2.0) are valid JSON Schema
                // integers the host gate accepts; accept them here.
                if let Some(n) = v.as_u64() {
                    if n > max {
                        return Err(err(format!(
                            "mistyped {what}: must be an exact integer <= {max}"
                        )));
                    }
                    return usize::try_from(n).map_err(|_| err(format!("{what} too large")));
                }
                match v.as_f64() {
                    // Wave164: only exact integers (<= 2^53, no -0.0);
                    // larger integral floats rounded/saturated in cast.
                    Some(f)
                        if f.is_finite()
                            && f.fract() == 0.0
                            && (0.0..=max as f64).contains(&f)
                            && !(f == 0.0 && f.is_sign_negative()) =>
                    {
                        Ok(f as usize)
                    }
                    _ => Err(err(format!(
                        "mistyped {what}: must be an exact non-negative integer, got {}",
                        shape(v)
                    ))),
                }
            };
            let max_len = match input.get("max_len") {
                None => 4,
                Some(v) => bounded(v, "max_len", 16)?,
            };
            mine(
                &seqs,
                bounded(
                    input
                        .get("min_support")
                        .ok_or_else(|| err("missing field \"min_support\""))?,
                    "min_support",
                    10_000,
                )?,
                max_len,
            )
        }
        _ => Err(OrganelleError::not_found(format!(
            "unknown op {}",
            bounded_echo(op)
        ))),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(), name: "subsequence-mining".to_string(), codon: "sm".to_string(),
        version: "1.0.0".to_string(), description: "Frequent contiguous subsequence mining for workflow discovery (open-sable.workflow-discovery); strict field handling: missing/null/mistyped distinct, unknown fields rejected".to_string(),
        contracts: vec![Contract { op: "mine".to_string(), description: "frequent contiguous patterns with support/occurrences/maximal; strict input validation".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["sequences","min_support"],"properties":{"sequences":{"type":"array","minItems":1,"maxItems":10000,"items":{"type":"array","minItems":1,"maxItems":1000000,"items":{"type":"string","minLength":1,"maxLength":256}}},"min_support":{"type":"integer","minimum":1,"maximum":10000},"max_len":{"type":"integer","minimum":2,"maximum":16,"default":4}}}), mutation_class: Some(MutationClass::ReadOnly), required_capability: None }],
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
