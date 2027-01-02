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

/// Wave152: extended invisible set (variation selectors incl.
/// supplement, tag chars, Hangul fillers, grapheme joiner, braille
/// blank, ...) leaked through error echoes / identity checks;
/// truncation is marked with U+2026.
fn is_invisible(c: char) -> bool {
    c.is_control()
        || matches!(c,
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
        .map(|c| if is_invisible(c) { '?' } else { c })
        .collect();
    if s.chars().count() > 64 {
        out.push('\u{2026}');
    }
    out
}
/// Wave152: name the actual JSON shape; missing vs null vs mistyped
/// were masked behind a generic "required".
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
fn field<'a>(input: &'a Value, key: &str) -> Result<&'a Value, OrganelleError> {
    input
        .get(key)
        .ok_or_else(|| err(format!("{key}: missing required field")))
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
    let v = field(input, key)?;
    v.as_str()
        .map(String::from)
        .ok_or_else(|| err(format!("{key} must be a string, got {}", shape(v))))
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
fn check_identity(s: &str, what: &str) -> Result<(), OrganelleError> {
    if s.chars().count() > 4096 || s.chars().any(is_invisible) {
        return Err(err(format!(
            "{what} exceeds 4096 chars or contains controls"
        )));
    }
    Ok(())
}
fn check_passthrough(v: &Value, what: &str) -> Result<(), OrganelleError> {
    // Borrowed iterative walk: total key+string chars, depth, node count.
    let mut stack = vec![(v, 0usize)];
    let (mut chars, mut nodes) = (0usize, 0usize);
    while let Some((x, d)) = stack.pop() {
        if d > 100 {
            return Err(err(format!("{what} nesting exceeds 100")));
        }
        nodes += 1;
        if nodes > 100_000 {
            return Err(err(format!("{what} exceeds 100000 nodes")));
        }
        match x {
            Value::String(s) => chars += s.chars().count(),
            Value::Array(a) => stack.extend(a.iter().map(|y| (y, d + 1))),
            Value::Object(o) => {
                for (k, y) in o {
                    chars += k.chars().count();
                    stack.push((y, d + 1));
                }
            }
            _ => {}
        }
        if chars > 1_000_000 {
            return Err(err(format!("{what} exceeds 1000000 total chars")));
        }
    }
    Ok(())
}
fn terms_of(input: &Value) -> Result<Vec<String>, OrganelleError> {
    if input.get("terms").is_none() {
        return Ok(DEFAULT_TERMS.iter().map(|s| s.to_string()).collect());
    }
    let arr = input["terms"].as_array().ok_or_else(|| {
        err(format!(
            "terms must be an array (string array), got {}",
            shape(&input["terms"])
        ))
    })?;
    if arr.len() > 10_000 {
        return Err(err("terms capped at 10000"));
    }
    // Borrowed identity/total budget before cloning any term.
    let mut total_chars = 0usize;
    for (i, x) in arr.iter().enumerate() {
        let s = x.as_str().ok_or_else(|| {
            err(format!(
                "terms[{i}] must be a string (string array), got {}",
                shape(x)
            ))
        })?;
        check_identity(s, "term")?;
        total_chars += s.chars().count();
        if total_chars > 1_000_000 {
            return Err(err("terms exceed 1000000 total chars"));
        }
    }
    let terms = str_list(&input["terms"])?;
    let mut seen = std::collections::HashSet::new();
    for t in &terms {
        if t.trim().is_empty() || t.trim() != t {
            return Err(err("terms must be non-blank unpadded strings"));
        }
        if !seen.insert(t.to_uppercase()) {
            return Err(err("terms must be unique (case-insensitive)"));
        }
    }
    Ok(terms)
}
fn text_capped(input: &Value) -> Result<String, OrganelleError> {
    let t = text_of(input, "text")?;
    if t.chars().count() > 1_000_000 {
        return Err(err("text capped at 1000000 chars"));
    }
    Ok(t)
}
fn int_or(input: &Value, key: &str, default: i64, lo: i64, hi: i64) -> Result<i64, OrganelleError> {
    match input.get(key) {
        None => Ok(default),
        Some(v) => v.as_i64().filter(|n| (lo..=hi).contains(n)).ok_or_else(|| {
            err(format!(
                "{key} must be an integer in [{lo},{hi}], got {}",
                shape(v)
            ))
        }),
    }
}
fn source_ref_of(input: &Value) -> Result<Value, OrganelleError> {
    match input.get("source_ref") {
        // null / absent / {} are one empty source; canonicalize so
        // source/event ids do not differ by spelling.
        None | Some(Value::Null) => Ok(serde_json::json!({})),
        Some(v) if v.is_object() => {
            check_passthrough(v, "source_ref")?;
            Ok(v.clone())
        }
        Some(v) => Err(err(format!(
            "source_ref must be an object, got {}",
            shape(v)
        ))),
    }
}
struct ChunkIn {
    id: String,
    text: String,
    index: i64,
}
fn chunks_of(input: &Value) -> Result<Vec<ChunkIn>, OrganelleError> {
    let arr = field(input, "chunks")?.as_array().ok_or_else(|| {
        err(format!(
            "chunks must be an array, got {}",
            shape(&input["chunks"])
        ))
    })?;
    if arr.len() > 100_000 {
        return Err(err("chunks capped at 100000"));
    }
    // Borrowed totals before cloning chunk ids/texts.
    let (mut total_text, mut total_id) = (0usize, 0usize);
    for c in arr {
        if let Some(id) = c["chunk_id"].as_str() {
            check_identity(id, "chunk_id")?;
            total_id += id.chars().count();
        }
        if let Some(tx) = c["text"].as_str() {
            total_text += tx.chars().count();
        }
        if total_text > 10_000_000 || total_id > 1_000_000 {
            return Err(err("chunks exceed total text/id budget"));
        }
    }
    let mut seen = std::collections::HashSet::new();
    let mut seen_index = std::collections::HashSet::new();
    let mut out = Vec::with_capacity(arr.len());
    for (pos, c) in arr.iter().enumerate() {
        if !c.is_object() {
            return Err(err(format!(
                "chunks[{pos}] must be an object, got {}",
                shape(c)
            )));
        }
        check_fields_named(
            c,
            &["chunk_id", "text", "chunk_index"],
            &format!("chunks[{pos}]"),
        )?;
        let id_v = field(c, "chunk_id")?;
        let id = id_v
            .as_str()
            .filter(|x| !x.trim().is_empty() && x.trim() == *x)
            .ok_or_else(|| {
                err(format!(
                    "chunk_id must be a non-blank unpadded string, got {}",
                    shape(id_v)
                ))
            })?;
        if !seen.insert(id.to_string()) {
            return Err(err("chunk_id values must be unique"));
        }
        let text_v = field(c, "text")?;
        let text = text_v
            .as_str()
            .ok_or_else(|| err(format!("text must be a string, got {}", shape(text_v))))?;
        if text.chars().count() > 1_000_000 {
            return Err(err("chunk text capped at 1000000 chars"));
        }
        // Wave152: absent chunk_index defaulted every chunk to 0,
        // colliding despite explicit-index uniqueness. Default to
        // position; effective indices must be unique.
        let index = match c.get("chunk_index") {
            None => pos as i64,
            Some(v) => v.as_i64().filter(|n| *n >= 0).ok_or_else(|| {
                err(format!(
                    "chunk_index must be a non-negative integer, got {}",
                    shape(v)
                ))
            })?,
        };
        if !seen_index.insert(index) {
            return Err(err("chunk_index values must be duplicate-free (unique)"));
        }
        out.push(ChunkIn {
            id: id.to_string(),
            text: text.to_string(),
            index,
        });
    }
    Ok(out)
}
fn ontology_work(terms: &[String], chars: usize) -> Result<(), OrganelleError> {
    if terms.len().saturating_mul(chars) > 10_000_000 {
        return Err(err("ontology scan work capped"));
    }
    Ok(())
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
    let upper_terms: Vec<Vec<char>> = terms
        .iter()
        .map(|t| t.to_uppercase().chars().collect())
        .collect();
    ontology_hits_upper(text, terms, &upper_terms)
}
fn ontology_hits_upper(text: &str, terms: &[String], upper_terms: &[Vec<char>]) -> Vec<Value> {
    let upper: Vec<char> = text.to_uppercase().chars().collect();
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    let mut hits = Vec::new();
    for (term, t) in terms.iter().zip(upper_terms) {
        let t: &[char] = t;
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

fn check_fields(input: &Value, allowed: &[&str]) -> Result<(), OrganelleError> {
    check_fields_named(input, allowed, "input")
}
fn check_fields_named(input: &Value, allowed: &[&str], ctx: &str) -> Result<(), OrganelleError> {
    let obj = input
        .as_object()
        .ok_or_else(|| err(format!("{ctx} must be an object, got {}", shape(input))))?;
    for k in obj.keys() {
        if !allowed.contains(&k.as_str()) {
            return Err(err(format!("unknown field {}", echo(k))));
        }
    }
    Ok(())
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "tokenize" => {
            check_fields(input, &["text"])?;
            Ok(serde_json::json!({"tokens":
            tokenize(&text_capped(input)?).iter()
            .map(|(t, s, e)| serde_json::json!({"token": t, "start": s, "end": e}))
            .collect::<Vec<_>>()}))
        }
        "chunk" => {
            check_fields(
                input,
                &["text", "max_tokens", "overlap_tokens", "source_ref"],
            )?;
            // Optionals first: mistyped options must not be masked by text.
            let max_tokens = int_or(input, "max_tokens", 500, 1, 1_000_000)?;
            let overlap = int_or(input, "overlap_tokens", 0, 0, 1_000_000)?;
            if overlap >= max_tokens {
                return Err(err("overlap_tokens must be >=0 and < max_tokens"));
            }
            let source_ref = source_ref_of(input)?;
            let text = text_capped(input)?;
            let toks = tokenize(&text);
            if toks.len() > max_tokens as usize {
                let step = (max_tokens - overlap) as usize;
                let n_chunks = 1 + (toks.len() - max_tokens as usize).div_ceil(step);
                if n_chunks > 100_000 {
                    return Err(err("chunk output capped at 100000 chunks"));
                }
            }
            // Emitted-chars budget: overlap can multiply output far
            // beyond the input size.
            if toks.len() > max_tokens as usize {
                let step = (max_tokens - overlap) as usize;
                let (mut start, mut emitted) = (0usize, 0usize);
                loop {
                    let end = (start + max_tokens as usize).min(toks.len());
                    emitted += toks[end - 1].2 - toks[start].1;
                    if emitted > 10_000_000 {
                        return Err(err("chunk output exceeds 10000000 emitted chars"));
                    }
                    if end == toks.len() {
                        break;
                    }
                    start = end - overlap as usize;
                    let _ = step;
                }
            }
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
        "ontology_hits" => {
            check_fields(input, &["text", "terms"])?;
            let terms = terms_of(input)?;
            let text = text_capped(input)?;
            ontology_work(&terms, text.chars().count())?;
            Ok(serde_json::json!({"hits": ontology_hits(&text, &terms)}))
        }
        "learning_vector" => {
            check_fields(input, &["chunks", "source_ref", "terms"])?;
            let source_ref_owned = source_ref_of(input)?;
            let source_ref = &source_ref_owned;
            let terms = terms_of(input)?;
            let chunks = chunks_of(input)?;
            ontology_work(&terms, chunks.iter().map(|c| c.text.chars().count()).sum())?;
            let mut counter: std::collections::BTreeMap<String, i64> = Default::default();
            let upper_terms: Vec<Vec<char>> = terms
                .iter()
                .map(|t| t.to_uppercase().chars().collect())
                .collect();
            for c in &chunks {
                for hit in ontology_hits_upper(&c.text, &terms, &upper_terms) {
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
                    chunks.iter().map(|c| Value::String(c.id.clone()))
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
                    "to": c.id, "type": "HAS_CHUNK",
                    "chunk_index": c.index}));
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
            check_fields(input, &["chunks", "source_ref", "limit", "terms"])?;
            let limit = int_or(input, "limit", 256, 0, 100_000)? as usize;
            let source_ref_owned = source_ref_of(input)?;
            let source_ref = &source_ref_owned;
            // Present-but-mistyped title/custody_id must not be shadowed.
            for k in ["title", "custody_id"] {
                if let Some(v) = source_ref.get(k) {
                    let s = v
                        .as_str()
                        .filter(|s| !s.trim().is_empty() && s.trim() == *s)
                        .ok_or_else(|| err(format!("{k} must be a non-blank unpadded string")))?;
                    check_identity(s, k)?;
                }
            }
            let title = source_ref["title"]
                .as_str()
                .or_else(|| source_ref["custody_id"].as_str())
                .unwrap_or("book");
            // source build_lora_rows uses load_go_terms(); caller may
            // supply its output as terms, else DEFAULT_TERMS fallback
            let terms = terms_of(input)?;
            let chunks = chunks_of(input)?;
            // Row output budget before cloning chunk texts into rows.
            let row_chars: usize = chunks
                .iter()
                .take(limit)
                .map(|c| c.text.chars().count() + c.id.chars().count() + title.chars().count())
                .sum();
            if row_chars > 10_000_000 {
                return Err(err("lora rows exceed 10000000 output chars"));
            }
            let upper_terms: Vec<Vec<char>> = terms
                .iter()
                .map(|t| t.to_uppercase().chars().collect())
                .collect();
            ontology_work(
                &terms,
                chunks
                    .iter()
                    .take(limit)
                    .map(|c| c.text.chars().count())
                    .sum(),
            )?;
            let rows: Vec<Value> = chunks.iter().take(limit).map(|c| {
                let hits = ontology_hits_upper(&c.text, &terms, &upper_terms);
                let names: Vec<&str> = hits.iter().take(12)
                    .map(|h| h["term"].as_str().unwrap()).collect();
                let cid = &c.id;
                serde_json::json!({
                    "instruction": "Extract GO ontology signals from this INDY_READs chunk and cite the chunk id.",
                    "input": format!("title={title}\nchunk_id={cid}\ntext={}",
                        c.text),
                    "output": format!("chunk_id={cid} ontology_terms={}",
                        if names.is_empty() { "NONE".into() }
                        else { names.join(", ") }) })
            }).collect();
            Ok(serde_json::json!({"rows": rows}))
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
        name: "indy-vector".to_string(),
        codon: "iv".to_string(),
        version: "1.0.0".to_string(),
        description:
            "Reference INDY learning vector organelle (ALGOS indy_learning_vector.py port)"
                .to_string(),
        contracts: vec![
            Contract {
                op: "tokenize".to_string(),
                description: "Whitespace tokens with char spans; text <=1000000 chars; terms/chunk_id non-blank unpadded <=4096 no invisible/control; chunk_index defaults to position and is unique; max_tokens integer in [1, 1000000]".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["text"],"properties":{"text":{"type":"string","maxLength":1000000}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "chunk".to_string(),
                description: "Chunk text by tokens with sha256 ids".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["text"],"properties":{"text":{"type":"string","maxLength":1000000},"max_tokens":{"type":"integer","minimum":1,"maximum":1000000,"default":500},"overlap_tokens":{"type":"integer","minimum":0,"maximum":1000000,"default":0},"source_ref":{}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "ontology_hits".to_string(),
                description: "GO term hits in text".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["text"],"properties":{"text":{"type":"string","maxLength":1000000},"terms":{"type":"array","items":{"type":"string","minLength":1,"maxLength":4096},"maxItems":10000}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "learning_vector".to_string(),
                description: "Build learning vector from chunks".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["chunks"],"properties":{"chunks":{"type":"array","items":{"type":"object","additionalProperties":false,"required":["chunk_id","text"],"properties":{"chunk_id":{"type":"string","minLength":1,"maxLength":4096},"text":{"type":"string","maxLength":1000000},"chunk_index":{"type":"integer","minimum":0}}},"maxItems":100000},"source_ref":{},"terms":{"type":"array","items":{"type":"string","minLength":1,"maxLength":4096},"maxItems":10000}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "lora_rows".to_string(),
                description: "LoRA rows from chunks".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["chunks"],"properties":{"chunks":{"type":"array","items":{"type":"object","additionalProperties":false,"required":["chunk_id","text"],"properties":{"chunk_id":{"type":"string","minLength":1,"maxLength":4096},"text":{"type":"string","maxLength":1000000},"chunk_index":{"type":"integer","minimum":0}}},"maxItems":100000},"source_ref":{},"limit":{"type":"integer","minimum":0,"maximum":100000,"default":256},"terms":{"type":"array","items":{"type":"string","minLength":1,"maxLength":4096},"maxItems":10000}}}),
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
