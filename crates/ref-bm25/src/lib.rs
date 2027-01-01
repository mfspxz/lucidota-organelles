//! ref-bm25 (codon `bm`) — BM25 ranking (Robertson & Zaragoza):
//! score(D,Q)=sum_t IDF(t)*f(t,D)*(k1+1)/(f(t,D)+k1*(1-b+b*|D|/avgdl)),
//! IDF(t)=ln(1+(N-n(t)+0.5)/(n(t)+0.5)) (non-negative Robertson form).
//! Acquired wave4 cap304 from unmapped
//! `algo:5c-bm25-the-actual-formula-robertson-zaragoza`.
//! Exact deterministic; fail-closed on empty corpus/query, duplicate ids,
//! invalid k1/b. Tokens: lowercase alphanumeric runs.
use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
use organelle_manifest::{
    Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
    MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
pub const MAX_DOCS: usize = 5_000;
pub const MAX_ID_CHARS: usize = 256;
pub const MAX_TEXT_BYTES: usize = 100_000;
pub const MAX_QUERY_TERMS: usize = 1_000;
pub const MAX_K1: f64 = 1_000.0;
pub const MAX_TOP_K: usize = 10_000;
pub const MAX_QUERY_BYTES: usize = 100_000;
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
fn integral_u64(v: &Value, what: &str) -> Result<u64, OrganelleError> {
    // Wave62: integral floats (2.0) from JSON producers were refused;
    // non-integral/negative/beyond-exact-range still rejected.
    if let Some(u) = v.as_u64() {
        return Ok(u);
    }
    match v.as_f64() {
        Some(x) if x >= 0.0 && x.fract() == 0.0 && x <= 9_007_199_254_740_992.0 => Ok(x as u64),
        _ => Err(err(format!(
            "{what}: integer required, got {}",
            type_name(v)
        ))),
    }
}

pub fn tokenize(text: &str) -> Vec<String> {
    // Wave130: invisible/format chars split one word into two
    // tokens ("hel<ZWSP>lo" never matched "hello"); strip them.
    // Final sigma folds to sigma so case variants coincide.
    let cleaned: String = text
        .to_lowercase()
        .chars()
        .filter(|c| !is_invisible(*c))
        .map(|c| if c == '\u{03c2}' { '\u{03c3}' } else { c })
        .collect();
    cleaned
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .collect()
}
pub fn idf(n_docs: usize, doc_freq: usize) -> Result<f64, OrganelleError> {
    if n_docs == 0 {
        return Err(err("idf: doc_count must be >= 1"));
    }
    if doc_freq > n_docs {
        return Err(err("idf: doc_freq exceeds doc_count"));
    }
    let (n, d) = (n_docs as f64, doc_freq as f64);
    Ok((1.0 + (n - d + 0.5) / (d + 0.5)).ln())
}
pub fn rank(
    docs: &[(String, String)],
    query: &str,
    k1: f64,
    b: f64,
    top_k: usize,
) -> Result<Value, OrganelleError> {
    if docs.is_empty() {
        return Err(err("rank: documents required"));
    }
    if docs.len() > MAX_DOCS {
        return Err(err("rank: at most 5000 documents"));
    }
    if !k1.is_finite() || k1 <= 0.0 || k1 > MAX_K1 {
        return Err(err("rank: k1 must be finite in (0, 1000]"));
    }
    if !b.is_finite() || !(0.0..=1.0).contains(&b) {
        return Err(err("rank: b must be in [0,1]"));
    }
    if top_k == 0 || top_k > MAX_TOP_K {
        return Err(err("rank: top_k must be in 1..=10000"));
    }
    // Wave62: query byte length was unbounded (tokenized fully first).
    if query.len() > MAX_QUERY_BYTES {
        return Err(err("rank: query at most 100000 bytes"));
    }
    // Wave95: per-doc caps admitted 500MB of corpus text
    // (5000 x 100KB); bound the total before tokenizing.
    let total_text: usize = docs.iter().map(|(_, t)| t.len()).sum();
    if total_text > 8 * 1024 * 1024 {
        return Err(err("rank: total corpus text at most 8MiB"));
    }
    let qterms: Vec<String> = {
        let mut seen = BTreeSet::new();
        tokenize(query)
            .into_iter()
            .filter(|t| seen.insert(t.clone()))
            .collect()
    };
    if qterms.is_empty() {
        return Err(err("rank: query has no tokens"));
    }
    if qterms.len() > MAX_QUERY_TERMS {
        return Err(err("rank: at most 1000 query terms"));
    }
    let mut ids = BTreeSet::new();
    let mut tf: Vec<BTreeMap<String, usize>> = Vec::new();
    let mut lens: Vec<usize> = Vec::new();
    for (id, text) in docs {
        if id.chars().count() > MAX_ID_CHARS || text.len() > MAX_TEXT_BYTES {
            return Err(err("rank: id at most 256 chars, text at most 100000 bytes"));
        }
        // Wave62: padded/blank/control ids were distinct identities
        // bypassing the duplicate-id guard.
        if id.trim() != id.as_str()
            || id.is_empty()
            || id
                .chars()
                .any(|c| c.is_control() || is_invisible(c) || (c.is_whitespace() && c != ' '))
            || !ids.insert(id.clone())
        {
            return Err(err(format!(
                "rank: empty/duplicate/non-canonical id {}",
                echo(id)
            )));
        }
        let toks = tokenize(text);
        lens.push(toks.len());
        let mut m = BTreeMap::new();
        for t in toks {
            *m.entry(t).or_insert(0usize) += 1;
        }
        tf.push(m);
    }
    let avgdl = lens.iter().sum::<usize>() as f64 / docs.len() as f64;
    if avgdl == 0.0 {
        return Err(err("rank: corpus has no tokens"));
    }
    let mut df_map: BTreeMap<&str, usize> = BTreeMap::new();
    for t in &qterms {
        df_map.insert(t.as_str(), tf.iter().filter(|m| m.contains_key(t)).count());
    }
    // Wave95: per-term rows were built for every document before
    // truncating to top_k (5000 docs x 1000 terms of JSON for top_k=1);
    // score first, build term rows only for retained results.
    let contrib = |i: usize, t: &str| -> Result<(f64, usize, f64, f64), OrganelleError> {
        let df = df_map[t];
        let f = *tf[i].get(t).unwrap_or(&0) as f64;
        let w = idf(docs.len(), df)?;
        let c = if f == 0.0 {
            0.0
        } else {
            w * f * (k1 + 1.0) / (f + k1 * (1.0 - b + b * lens[i] as f64 / avgdl))
        };
        if !c.is_finite() {
            return Err(err("rank: non-finite contribution"));
        }
        Ok((f, df, w, c))
    };
    let mut scored: Vec<(usize, f64)> = Vec::with_capacity(docs.len());
    for i in 0..docs.len() {
        let mut score = 0.0f64;
        for t in &qterms {
            score += contrib(i, t)?.3;
        }
        if !score.is_finite() {
            return Err(err("rank: non-finite score"));
        }
        scored.push((i, score));
    }
    scored.sort_by(|a, c| {
        c.1.partial_cmp(&a.1)
            .unwrap()
            .then_with(|| docs[a.0].0.cmp(&docs[c.0].0))
    });
    scored.truncate(top_k);
    let mut results = Vec::with_capacity(scored.len());
    for (i, score) in scored {
        let mut terms = Vec::with_capacity(qterms.len());
        for t in &qterms {
            let (f, df, w, c) = contrib(i, t)?;
            terms.push(serde_json::json!({"term":t,"tf":f,"df":df,"idf":w,"contribution":c}));
        }
        results.push(
            serde_json::json!({"id":docs[i].0,"score":score,"doc_len":lens[i],"terms":terms}),
        );
    }
    Ok(
        serde_json::json!({"query_terms":qterms,"doc_count":docs.len(),"avg_doc_len":avgdl,
        "k1":k1,"b":b,"results":results}),
    )
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    // Wave62: unknown op masked by shape check; unknown fields ignored;
    // document cap fired only after cloning every document.
    match op {
        "rank" => {
            check_fields(input, &["documents", "query", "k1", "b", "top_k"], "input")?;
            let docs_v = field(input, "documents", "documents")?;
            let arr = docs_v.as_array().ok_or_else(|| {
                err(format!(
                    "documents: array required, got {}",
                    type_name(docs_v)
                ))
            })?;
            if arr.len() > MAX_DOCS {
                return Err(err("documents: at most 5000 documents"));
            }
            let mut docs = Vec::new();
            for (i, d) in arr.iter().enumerate() {
                check_fields(d, &["id", "text"], "documents[]")?;
                let id_v = field(d, "id", &format!("documents[{i}].id"))?;
                let text_v = field(d, "text", &format!("documents[{i}].text"))?;
                docs.push((
                    id_v.as_str()
                        .ok_or_else(|| {
                            err(format!(
                                "documents[{i}].id: string required, got {}",
                                type_name(id_v)
                            ))
                        })?
                        .to_string(),
                    text_v
                        .as_str()
                        .ok_or_else(|| {
                            err(format!(
                                "documents[{i}].text: string required, got {}",
                                type_name(text_v)
                            ))
                        })?
                        .to_string(),
                ));
            }
            let opt_f64 = |key: &str, default: f64| -> Result<f64, OrganelleError> {
                match input.get(key) {
                    None => Ok(default),
                    Some(Value::Null) => Err(err(format!("{key}: null not allowed"))),
                    Some(v) => v.as_f64().ok_or_else(|| {
                        err(format!("{key}: numeric required, got {}", type_name(v)))
                    }),
                }
            };
            let top_k = match input.get("top_k") {
                None => 10usize,
                Some(Value::Null) => return Err(err("top_k: null not allowed")),
                Some(v) => integral_u64(v, "top_k")? as usize,
            };
            let query_v = field(input, "query", "query")?;
            rank(
                &docs,
                query_v.as_str().ok_or_else(|| {
                    err(format!(
                        "query: string required, got {}",
                        type_name(query_v)
                    ))
                })?,
                opt_f64("k1", 1.2)?,
                opt_f64("b", 0.75)?,
                top_k,
            )
        }
        "idf" => {
            check_fields(input, &["doc_count", "doc_freq"], "input")?;
            let n = integral_u64(field(input, "doc_count", "doc_count")?, "doc_count")? as usize;
            let d = integral_u64(field(input, "doc_freq", "doc_freq")?, "doc_freq")? as usize;
            Ok(serde_json::json!({"doc_count":n,"doc_freq":d,"idf":idf(n,d)?}))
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
        name: "bm25".to_string(),
        codon: "bm".to_string(),
        version: "1.0.0".to_string(),
        description: "BM25 ranking + Robertson IDF (Robertson & Zaragoza)".to_string(),
        contracts: vec![
            Contract {
                op: "rank".to_string(),
                description: "Rank documents against a query by exact BM25".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["documents","query"],"properties":{"documents":{"type":"array","minItems":1,"maxItems":5000,"items":{"type":"object","additionalProperties":false,"required":["id","text"],"properties":{"id":{"type":"string","minLength":1,"maxLength":256},"text":{"type":"string","maxLength":100000,"description":"at most 100000 bytes (handler-enforced; maxLength counts chars)"}}}},"query":{"type":"string","maxLength":100000,"description":"at most 100000 bytes (handler-enforced; maxLength counts chars)"},"k1":{"type":"number","minimum":0,"maximum":1000,"description":"(0,1000] (handler-enforced; validator subset refuses exclusiveMinimum)"},"b":{"type":"number","minimum":0,"maximum":1},"top_k":{"type":"integer","minimum":1,"maximum":10000}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "idf".to_string(),
                description: "Non-negative Robertson IDF for doc_count/doc_freq".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["doc_count","doc_freq"],"properties":{"doc_count":{"type":"integer","minimum":1},"doc_freq":{"type":"integer","minimum":0}}}),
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
    fn docs() -> Vec<(String, String)> {
        vec![
            ("d1".into(), "the quick brown fox".into()),
            ("d2".into(), "the lazy dog sleeps".into()),
            ("d3".into(), "quick quick hare runs quick".into()),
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
    fn relevant_doc_wins() {
        let o = rank(&docs(), "quick fox", 1.2, 0.75, 10).unwrap();
        assert_eq!(o["results"][0]["id"], "d1");
        assert_eq!(o["results"][2]["id"], "d2");
        assert_eq!(o["results"][2]["score"], 0.0);
    }
    #[test]
    fn tf_saturation_sublinear() {
        // tripling tf less than triples contribution
        let o = rank(&docs(), "quick", 1.2, 0.75, 10).unwrap();
        let c = |id: &str| {
            o["results"]
                .as_array()
                .unwrap()
                .iter()
                .find(|r| r["id"] == id)
                .unwrap()["terms"][0]["contribution"]
                .as_f64()
                .unwrap()
        };
        assert!(c("d3") > c("d1") && c("d3") < 3.0 * c("d1"));
    }
    #[test]
    fn idf_rare_beats_common() {
        assert!(idf(100, 1).unwrap() > idf(100, 50).unwrap());
        assert!(idf(100, 100).unwrap() > 0.0);
    } // Robertson form never negative
    #[test]
    fn length_normalization() {
        let d = vec![
            ("short".into(), "alpha".into()),
            (
                "long".into(),
                "alpha beta gamma delta epsilon zeta eta theta".into(),
            ),
        ];
        let o = rank(&d, "alpha", 1.2, 0.75, 10).unwrap();
        assert_eq!(o["results"][0]["id"], "short");
        let o0 = rank(&d, "alpha", 1.2, 0.0, 10).unwrap(); // b=0: equal scores, id tie-break
        assert_eq!(o0["results"][0]["score"], o0["results"][1]["score"]);
    }
    #[test]
    fn fail_closed() {
        assert!(rank(&[], "x", 1.2, 0.75, 10).is_err());
        assert!(rank(&docs(), "!!!", 1.2, 0.75, 10).is_err());
        assert!(rank(&docs(), "quick", 0.0, 0.75, 10).is_err());
        assert!(rank(&docs(), "quick", 1.2, 1.5, 10).is_err());
        assert!(rank(
            &[("a".into(), "x".into()), ("a".into(), "y".into())],
            "x",
            1.2,
            0.75,
            10
        )
        .is_err());
        assert!(idf(10, 11).is_err());
        assert!(handle_op("x", &serde_json::json!({})).is_err());
    }
}
