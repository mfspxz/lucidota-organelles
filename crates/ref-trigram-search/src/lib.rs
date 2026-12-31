//! ref-trigram-search (codon `tg`) — arbitrary mid-string substring search
//! via a trigram inverted index + exact verification. Acquired wave3 laneA
//! cap301 from unmapped `algo:substring-search-arbitrary-mid-string`
//! ("Trigram index"). Candidates = intersection of query-trigram postings;
//! every candidate is verified by exact case-insensitive substring scan, so
//! results are exact (no false positives/negatives for queries >= 3 chars;
//! shorter queries fall back to full scan and say so). Fail-closed.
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

/// Wave100: bounded/masked error echo.
fn echo(s: &str) -> String {
    s.chars().take(64).map(|c| {
        if c.is_control() || matches!(c, '\u{00ad}' | '\u{061c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2064}' | '\u{feff}') { '?' } else { c }
    }).collect()
}

fn check_keys(input: &Value, allowed: &[&str]) -> Result<(), OrganelleError> {
    let obj = input
        .as_object()
        .ok_or_else(|| err("object input required"))?;
    if let Some(k) = obj.keys().find(|k| !allowed.contains(&k.as_str())) {
        return Err(err(format!("unknown field {}", echo(k))));
    }
    Ok(())
}

use std::collections::{BTreeMap, BTreeSet};
fn norm(s: &str) -> Vec<char> {
    s.to_lowercase().chars().collect()
}
fn trigrams(chars: &[char]) -> BTreeSet<String> {
    if chars.len() < 3 {
        return BTreeSet::new();
    }
    chars.windows(3).map(|w| w.iter().collect()).collect()
}
fn kmp_positions(hay: &[char], q: &[char]) -> Vec<usize> {
    if q.is_empty() || hay.len() < q.len() {
        return Vec::new();
    }
    let mut lps = vec![0usize; q.len()];
    let mut len = 0usize;
    for i in 1..q.len() {
        while len > 0 && q[i] != q[len] {
            len = lps[len - 1];
        }
        if q[i] == q[len] {
            len += 1;
        }
        lps[i] = len;
    }
    let mut out = Vec::new();
    let mut j = 0usize;
    for (i, &c) in hay.iter().enumerate() {
        while j > 0 && c != q[j] {
            j = lps[j - 1];
        }
        if c == q[j] {
            j += 1;
        }
        if j == q.len() {
            out.push(i + 1 - q.len());
            j = lps[j - 1];
        }
    }
    out
}
pub fn trigrams_op(text: &str) -> Result<Value, OrganelleError> {
    if text.is_empty() {
        return Err(err("trigrams: text required"));
    }
    if text.chars().count() > 1_000_000 {
        return Err(err("trigrams: text capped at 1000000 chars"));
    }
    let t = trigrams(&norm(text));
    Ok(serde_json::json!({"count":t.len(),"trigrams":t.into_iter().collect::<Vec<_>>()}))
}
pub fn search(docs: &[(String, String)], query: &str) -> Result<Value, OrganelleError> {
    if docs.is_empty() {
        return Err(err("search: documents required"));
    }
    if query.is_empty() {
        return Err(err("search: query required"));
    }
    if docs.len() > 100_000 {
        return Err(err("search: documents capped at 100000"));
    }
    if query.chars().count() > 100_000 {
        return Err(err("search: query capped at 100000 chars"));
    }
    if docs.iter().map(|(_, t)| t.len()).sum::<usize>() > 10_000_000 {
        return Err(err("search: total text capped at 10000000 bytes"));
    }
    let mut ids = BTreeSet::new();
    for (id, _) in docs {
        // Padded ids pose as distinct docs beside the unpadded id
        // (wave66, as bayes-claim); blank ids are not identities.
        if !canonical_id(id) || !ids.insert(id.clone()) {
            return Err(err(
                "search: document ids must be non-empty, unpadded and unique",
            ));
        }
    }
    let q = norm(query);
    let normed: Vec<Vec<char>> = docs.iter().map(|(_, t)| norm(t)).collect();
    let (candidates, method, index_size): (Vec<usize>, &str, usize) = if q.len() >= 3 {
        let mut index: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for (i, ch) in normed.iter().enumerate() {
            for t in trigrams(ch) {
                index.entry(t).or_default().push(i);
            }
        }
        let size = index.len();
        let mut cand: Option<BTreeSet<usize>> = None;
        for t in trigrams(&q) {
            let post: BTreeSet<usize> = index
                .get(&t)
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .collect();
            cand = Some(match cand {
                None => post,
                Some(c) => c.intersection(&post).cloned().collect(),
            });
        }
        (
            cand.unwrap_or_default().into_iter().collect(),
            "trigram-index",
            size,
        )
    } else {
        ((0..docs.len()).collect(), "full-scan-short-query", 0)
    };
    let mut matches = Vec::new();
    for &i in &candidates {
        let hay = &normed[i];
        // KMP scan (wave66): naive per-position compare is quadratic on
        // repetitive text (10k 'a' haystack, 5k 'a' query). Same exact
        // overlapping positions, linear time.
        let positions: Vec<usize> = kmp_positions(hay, &q);
        if !positions.is_empty() {
            matches.push(serde_json::json!({"id":docs[i].0,"positions":positions,"occurrences":positions.len()}));
        }
    }
    Ok(
        serde_json::json!({"query":query,"method":method,"total_docs":docs.len(),
      "candidates_examined":candidates.len(),"index_trigrams":index_size,
      "matched_docs":matches.len(),"matches":matches}),
    )
}
/// Wave100: canonical identity (non-blank, unpadded, <=4096 chars, no
/// control/invisible/bidi characters minting lookalikes).
fn canonical_id(s: &str) -> bool {
    !s.is_empty() && s.trim() == s && s.chars().count() <= 4096
        && !s.chars().any(|c| c.is_control() || matches!(c, '\u{00ad}' | '\u{061c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2064}' | '\u{feff}'))
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "search" => {
            check_keys(input, &["documents", "query"])?;
            // Wave100: query type-checked first (was masked by document
            // errors) and caps checked before cloning document strings.
            let query = input["query"]
                .as_str()
                .ok_or_else(|| err("query required"))?;
            let arr = input["documents"]
                .as_array()
                .ok_or_else(|| err("documents: array required"))?;
            if arr.len() > 100_000 {
                return Err(err("search: documents capped at 100000"));
            }
            let mut total_text = 0usize;
            for d in arr {
                if let Some(t) = d["text"].as_str() {
                    total_text = total_text.saturating_add(t.len());
                    if total_text > 10_000_000 {
                        return Err(err("search: total text capped at 10000000 bytes"));
                    }
                }
            }
            let mut docs = Vec::new();
            for d in arr {
                check_keys(d, &["id", "text"])?;
                docs.push((
                    d["id"]
                        .as_str()
                        .ok_or_else(|| err("documents[].id required"))?
                        .to_string(),
                    d["text"]
                        .as_str()
                        .ok_or_else(|| err("documents[].text required"))?
                        .to_string(),
                ));
            }
            search(&docs, query)
        }
        "trigrams" => {
            check_keys(input, &["text"])?;
            trigrams_op(input["text"].as_str().ok_or_else(|| err("text required"))?)
        }
        _ => Err(OrganelleError::not_found(format!(
            "unknown op {}",
            echo(op)
        ))),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(), name: "trigram-search".to_string(), codon: "tg".to_string(),
        version: "1.0.0".to_string(), description: "Substring search via trigram inverted index + exact verification (substring-search-arbitrary-mid-string)".to_string(),
        contracts: vec![Contract { op: "search".to_string(), description: "exact substring search over documents via trigram index".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["documents","query"],"properties":{"documents":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"object","additionalProperties":false,"required":["id","text"],"properties":{"id":{"type":"string","minLength":1,"maxLength":4096},"text":{"type":"string"}}}},"query":{"type":"string","minLength":1,"maxLength":100000}}}), mutation_class: None, required_capability: None },
            Contract { op: "trigrams".to_string(), description: "unique lowercase char trigrams of text".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["text"],"properties":{"text":{"type":"string","minLength":1,"maxLength":1000000}}}), mutation_class: None, required_capability: None }],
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
    fn docs() -> Vec<(String, String)> {
        vec![
            ("a".into(), "Capability gap detection".into()),
            ("b".into(), "periodicity detection organelle".into()),
            ("c".into(), "bounded capture".into()),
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
    fn mid_string_exact() {
        let o = search(&docs(), "etection").unwrap();
        assert_eq!(o["method"], "trigram-index");
        assert_eq!(o["matched_docs"], 2);
        assert_eq!(o["matches"][0]["id"], "a");
        assert_eq!(o["matches"][0]["positions"][0], 16);
    }
    #[test]
    fn candidates_pruned() {
        let o = search(&docs(), "bounded").unwrap();
        assert_eq!(o["candidates_examined"], 1);
        assert_eq!(o["matched_docs"], 1);
    }
    #[test]
    fn no_match() {
        let o = search(&docs(), "zzzz").unwrap();
        assert_eq!(o["matched_docs"], 0);
    }
    #[test]
    fn short_query_full_scan() {
        let o = search(&docs(), "ga").unwrap();
        assert_eq!(o["method"], "full-scan-short-query");
        assert_eq!(o["matched_docs"], 2);
    }
    #[test]
    fn trigrams_op_exact() {
        let o = trigrams_op("Abab").unwrap();
        assert_eq!(o["trigrams"], serde_json::json!(["aba", "bab"]));
    }
    #[test]
    fn fail_closed() {
        assert!(search(&[], "x").is_err());
        assert!(search(&docs(), "").is_err());
        assert!(search(&[("a".into(), "x".into()), ("a".into(), "y".into())], "x").is_err());
        assert!(handle_op("x", &serde_json::json!({})).is_err());
    }
}
