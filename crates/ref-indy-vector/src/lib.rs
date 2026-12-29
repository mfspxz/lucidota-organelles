//! ref-indy-vector (codon `iv`) — exact port of
//! remote-migrations/diogenes/ALGOS/indy_learning_vector.py
//! (batch6 lane S). ReadOnly, Proven.
use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
use organelle_manifest::{
    Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
    MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
};
use serde_json::Value;
use std::sync::Arc;

#[allow(dead_code)]
fn err(msg: impl Into<String>) -> OrganelleError {
    OrganelleError::new("rejected", msg)
}
#[allow(dead_code)]
fn f64_list(v: &Value) -> Result<Vec<f64>, OrganelleError> {
    v.as_array()
        .ok_or_else(|| err("number array required"))?
        .iter()
        .map(|x| {
            x.as_f64()
                .filter(|f| f.is_finite())
                .ok_or_else(|| err("finite numbers required"))
        })
        .collect()
}
#[allow(dead_code)]
fn num(input: &Value, key: &str) -> Result<f64, OrganelleError> {
    input[key]
        .as_f64()
        .filter(|f| f.is_finite())
        .ok_or_else(|| err(format!("{key} required (finite number)")))
}
#[allow(dead_code)]
fn num_or(input: &Value, key: &str, default: f64) -> Result<f64, OrganelleError> {
    if input.get(key).is_none() {
        Ok(default)
    } else {
        num(input, key)
    }
}
#[allow(dead_code)]
fn point(v: &Value) -> Result<(f64, f64), OrganelleError> {
    let a = f64_list(v)?;
    if a.len() != 2 {
        return Err(err("point must be [x, y]"));
    }
    Ok((a[0], a[1]))
}

#[allow(dead_code)]
fn matrix(v: &Value) -> Result<Vec<Vec<f64>>, OrganelleError> {
    v.as_array()
        .ok_or_else(|| err("matrix (array of number arrays) required"))?
        .iter()
        .map(f64_list)
        .collect()
}
#[allow(dead_code)]
fn str_list(v: &Value) -> Result<Vec<String>, OrganelleError> {
    v.as_array()
        .ok_or_else(|| err("string array required"))?
        .iter()
        .map(|x| {
            x.as_str()
                .map(String::from)
                .ok_or_else(|| err("string array required"))
        })
        .collect()
}
#[allow(dead_code)]
fn text_of(input: &Value, key: &str) -> Result<String, OrganelleError> {
    input[key]
        .as_str()
        .map(String::from)
        .ok_or_else(|| err(format!("{key} required (string)")))
}

use sha2::{Digest, Sha256};
#[allow(dead_code)]
fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
#[allow(dead_code)]
fn py_json_str(s: &str) -> String {
    // CPython json.dumps ensure_ascii=True string escaping.
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c if (c as u32) < 0x7f => out.push(c),
            c if (c as u32) <= 0xffff => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => {
                let v = c as u32 - 0x10000;
                out.push_str(&format!(
                    "\\u{:04x}\\u{:04x}",
                    0xd800 + (v >> 10),
                    0xdc00 + (v & 0x3ff)
                ));
            }
        }
    }
    out.push('"');
    out
}
#[allow(dead_code)]
fn py_json(v: &Value, compact: bool) -> String {
    // CPython json.dumps(sort_keys=True): compact=separators=(",", ":"),
    // else default separators (", ", ": "). Float repr: serde_json shortest
    // (matches CPython for the finite values hashed here).
    match v {
        Value::Null => "null".into(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => py_json_str(s),
        Value::Array(a) => format!(
            "[{}]",
            a.iter()
                .map(|x| py_json(x, compact))
                .collect::<Vec<_>>()
                .join(if compact { "," } else { ", " })
        ),
        Value::Object(o) => {
            let mut keys: Vec<&String> = o.keys().collect();
            keys.sort();
            format!(
                "{{{}}}",
                keys.iter()
                    .map(|k| format!(
                        "{}{}{}",
                        py_json_str(k),
                        if compact { ":" } else { ": " },
                        py_json(&o[*k], compact)
                    ))
                    .collect::<Vec<_>>()
                    .join(if compact { "," } else { ", " })
            )
        }
    }
}

const DEFAULT_TERMS: [&str; 19] = [
    "ENTITY",
    "ATTRIBUTE",
    "RELATIONSHIP",
    "ACTION",
    "EVENT",
    "TIME",
    "EVIDENCE",
    "CLAIM",
    "HYPOTHESIS",
    "SIGNAL",
    "PATTERN",
    "TOOL",
    "ALGORITHM",
    "BOOK",
    "SOURCE",
    "LEAD",
    "LOCATION",
    "LAW",
    "RULE",
];
fn sha256_json(v: &Value) -> String {
    sha256_hex(py_json(v, true).as_bytes())
}
fn terms_of(input: &Value) -> Vec<String> {
    if input.get("terms").is_some() {
        str_list(&input["terms"]).unwrap_or_default()
    } else {
        DEFAULT_TERMS.iter().map(|s| s.to_string()).collect()
    }
}
fn tokenize(text: &str) -> Vec<(String, usize, usize)> {
    // \S+ with Python char indices
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_whitespace() {
            i += 1;
            continue;
        }
        let start = i;
        while i < chars.len() && !chars[i].is_whitespace() {
            i += 1;
        }
        out.push((chars[start..i].iter().collect(), start, i));
    }
    out
}
fn ontology_hits(text: &str, terms: &[String]) -> Vec<Value> {
    let upper: Vec<char> = text.to_uppercase().chars().collect();
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    let mut hits = Vec::new();
    for term in terms {
        let t: Vec<char> = term.to_uppercase().chars().collect();
        if t.is_empty() || t.len() > upper.len() {
            continue;
        }
        let (mut count, mut i) = (0i64, 0usize);
        while i + t.len() <= upper.len() {
            let boundary = (i == 0 || !is_word(upper[i - 1]))
                && (i + t.len() == upper.len() || !is_word(upper[i + t.len()]));
            if boundary && upper[i..i + t.len()] == t[..] {
                count += 1;
                i += t.len();
            } else {
                i += 1;
            }
        }
        if count > 0 {
            hits.push(serde_json::json!({"term": term.to_uppercase(),
                                         "count": count}));
        }
    }
    hits
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "tokenize" => Ok(serde_json::json!({"tokens":
            tokenize(&text_of(input, "text")?).iter()
            .map(|(t, s, e)| serde_json::json!({"token": t, "start": s, "end": e}))
            .collect::<Vec<_>>()})),
        "chunk" => {
            let text = text_of(input, "text")?;
            let max_tokens = input["max_tokens"].as_i64().unwrap_or(500);
            let overlap = input["overlap_tokens"].as_i64().unwrap_or(0);
            if max_tokens <= 0 {
                return Err(err("max_tokens must be positive"));
            }
            if overlap < 0 || overlap >= max_tokens {
                return Err(err("overlap_tokens must be >=0 and < max_tokens"));
            }
            let source_ref = if input["source_ref"].is_null() {
                serde_json::json!({})
            } else {
                input["source_ref"].clone()
            };
            let toks = tokenize(&text);
            let chars: Vec<char> = text.chars().collect();
            if toks.is_empty() {
                let cid = format!(
                    "chunk:{}",
                    &sha256_json(&serde_json::json!(
                    {"source_ref": source_ref, "empty": true}))[..24]
                );
                return Ok(serde_json::json!({"chunks": [{
                    "chunk_id": cid, "chunk_index": 0, "token_start": 0,
                    "token_end": 0, "char_start": 0, "char_end": 0,
                    "token_count": 0, "text": "", "source_ref": source_ref }]}));
            }
            let (mut chunks, mut token_start, mut idx) = (Vec::new(), 0usize, 0i64);
            loop {
                let token_end = (token_start + max_tokens as usize).min(toks.len());
                let (cs, ce) = (toks[token_start].1, toks[token_end - 1].2);
                let chunk_text: String = chars[cs..ce].iter().collect();
                let cid = format!(
                    "chunk:{}",
                    &sha256_json(&serde_json::json!({
                    "source_ref": source_ref, "token_start": token_start,
                    "token_end": token_end, "text": chunk_text }))[..24]
                );
                chunks.push(serde_json::json!({"chunk_id": cid,
                    "chunk_index": idx, "token_start": token_start,
                    "token_end": token_end, "char_start": cs, "char_end": ce,
                    "token_count": token_end - token_start,
                    "text": chunk_text, "source_ref": source_ref }));
                if token_end == toks.len() {
                    break;
                }
                token_start = token_end - overlap as usize;
                idx += 1;
            }
            Ok(serde_json::json!({"chunks": chunks}))
        }
        "ontology_hits" => Ok(serde_json::json!({"hits":
            ontology_hits(&text_of(input, "text")?, &terms_of(input))})),
        "learning_vector" => {
            let chunks = input["chunks"]
                .as_array()
                .ok_or_else(|| err("chunks required"))?;
            let source_ref = &input["source_ref"];
            let terms = terms_of(input);
            let mut counter: std::collections::BTreeMap<String, i64> = Default::default();
            for c in chunks {
                for hit in ontology_hits(c["text"].as_str().unwrap_or(""), &terms) {
                    *counter
                        .entry(hit["term"].as_str().unwrap().into())
                        .or_insert(0) += hit["count"].as_i64().unwrap();
                }
            }
            let hits: Vec<Value> = counter
                .iter()
                .map(|(t, n)| serde_json::json!({"term": t, "count": n}))
                .collect();
            let source_id = format!("book:{}", &sha256_json(source_ref)[..24]);
            let event_id = format!(
                "book_event:{}",
                &sha256_json(&serde_json::json!({"source_ref": source_ref, "chunks":
                    chunks.iter().map(|c| c["chunk_id"].clone())
                        .collect::<Vec<_>>()}))[..24]
            );
            let mut jz = vec![
                serde_json::json!({"kind": "OBJECT", "id": source_id,
                    "type": "BOOK_SOURCE", "source_ref": source_ref,
                    "chunk_count": chunks.len()}),
                serde_json::json!({"kind": "EVENT", "id": event_id,
                    "type": "BOOK_CHUNKED", "source": source_id,
                    "chunk_count": chunks.len(),
                    "ontology_hit_count": counter.values().sum::<i64>()}),
            ];
            for hit in &hits {
                jz.push(serde_json::json!({"kind": "EDGE", "from": source_id,
                    "to": format!("go_term:{}", hit["term"].as_str().unwrap()),
                    "type": "HAS_ONTOLOGY_SIGNAL", "weight": hit["count"]}));
            }
            for c in chunks.iter().take(64) {
                jz.push(serde_json::json!({"kind": "EDGE", "from": source_id,
                    "to": c["chunk_id"], "type": "HAS_CHUNK",
                    "chunk_index": c["chunk_index"].as_i64().unwrap_or(0)}));
            }
            Ok(serde_json::json!({
                "schema": "lucidota.indy_reads.learning_vector.v1",
                "source_id": source_id, "event_id": event_id,
                "source_ref": source_ref, "chunk_count": chunks.len(),
                "ontology_hits": hits, "jzloads": jz,
                "canonical_graph_writes_performed": false,
                "model_calls_performed": false }))
        }
        "lora_rows" => {
            let chunks = input["chunks"]
                .as_array()
                .ok_or_else(|| err("chunks required"))?;
            let source_ref = &input["source_ref"];
            let limit = input["limit"].as_i64().unwrap_or(256) as usize;
            let title = source_ref["title"]
                .as_str()
                .or_else(|| source_ref["custody_id"].as_str())
                .unwrap_or("book");
            // source build_lora_rows uses load_go_terms(); caller may
            // supply its output as terms, else DEFAULT_TERMS fallback
            let terms = terms_of(input);
            let rows: Vec<Value> = chunks.iter().take(limit).map(|c| {
                let hits = ontology_hits(c["text"].as_str().unwrap_or(""), &terms);
                let names: Vec<&str> = hits.iter().take(12)
                    .map(|h| h["term"].as_str().unwrap()).collect();
                let cid = c["chunk_id"].as_str().unwrap_or("");
                serde_json::json!({
                    "instruction": "Extract GO ontology signals from this INDY_READs chunk and cite the chunk id.",
                    "input": format!("title={title}\nchunk_id={cid}\ntext={}",
                        c["text"].as_str().unwrap_or("")),
                    "output": format!("chunk_id={cid} ontology_terms={}",
                        if names.is_empty() { "NONE".into() }
                        else { names.join(", ") }) })
            }).collect();
            Ok(serde_json::json!({"rows": rows}))
        }
        _ => Err(err(format!("unknown op {op}"))),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        index: 0,
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "indy-vector".to_string(),
        codon: "iv".to_string(),
        version: "1.0.0".to_string(),
        description:
            "Reference INDY learning vector organelle (ALGOS indy_learning_vector.py port)"
                .to_string(),
        contracts: vec![
            Contract {
                op: "tokenize".to_string(),
                description: "Whitespace tokens with char spans".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["text"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "chunk".to_string(),
                description: "Chunk text by tokens with sha256 ids".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["text"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "ontology_hits".to_string(),
                description: "GO term hits in text".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["text"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "learning_vector".to_string(),
                description: "Build learning vector from chunks".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["chunks", "source_ref"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "lora_rows".to_string(),
                description: "LoRA rows from chunks".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["chunks", "source_ref"]}),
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
        _ctx: &CallContext,
        _host: &dyn HostRef,
        op: &str,
        input: Value,
    ) -> Result<Value, OrganelleError> {
        handle_op(op, &input)
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn manifest_validates() {
        let m = serde_json::to_value(super::manifest()).unwrap();
        assert!(organelle_manifest::validate_manifest_json(&m).is_ok());
    }
}
