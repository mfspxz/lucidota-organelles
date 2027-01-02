//! ref-hard-truth (codon `hu`) — exact port of
//! remote-migrations/diogenes/ALGOS/hard_truth_math.py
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
    f64_list_named(v, "scores")
}
fn f64_list_named(v: &Value, key: &str) -> Result<Vec<f64>, OrganelleError> {
    let arr = v
        .as_array()
        .ok_or_else(|| err(format!("{key} must be an array, got {}", shape(v))))?;
    if arr.len() > 100_000 {
        return Err(err(format!("{key} too long (max 100000)")));
    }
    // Wave156: name the element index + actual shape.
    arr.iter()
        .enumerate()
        .map(|(i, x)| {
            x.as_f64().filter(|f| f.is_finite()).ok_or_else(|| {
                err(format!(
                    "{key}[{i}] must be a finite number, got {}",
                    shape(x)
                ))
            })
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
    let t = v
        .as_str()
        .ok_or_else(|| err(format!("{key} must be a string, got {}", shape(v))))?;
    if t.chars().count() > 100_000 {
        return Err(err(format!("{key} too long (max 100000 chars)")));
    }
    Ok(String::from(t))
}

/// Wave156: extended invisible set (variation selectors incl.
/// supplement, tag chars, Hangul fillers, grapheme joiner, braille
/// blank, ...) leaked through error echoes / identity checks;
/// truncation is marked with U+2026.
fn invisible(c: char) -> bool {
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
        .map(|c| if invisible(c) { '?' } else { c })
        .collect();
    if s.chars().count() > 64 {
        out.push('\u{2026}');
    }
    out
}
/// Wave156: name the actual JSON shape; missing vs null vs mistyped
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
fn check_fields(input: &Value, allowed: &[&str]) -> Result<(), OrganelleError> {
    let obj = input
        .as_object()
        .ok_or_else(|| err(format!("input must be an object, got {}", shape(input))))?;
    for k in obj.keys() {
        if !allowed.contains(&k.as_str()) {
            return Err(err(format!("unknown field {}", echo(k))));
        }
    }
    Ok(())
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

fn py_round(x: f64, ndigits: i32) -> f64 {
    // CPython round(): round-half-even on the exact binary value.
    let p = 10f64.powi(ndigits);
    (x * p).round_ties_even() / p
}

const CATS: [(&str, &str); 8] = [
    ("pronoun", "i me my mine myself you your yours yourself he him his she her hers they them their theirs we us our ours"),
    ("article", "a an the"),
    ("preposition", "about above after against around as at before behind below between by during for from in into of off on onto over through to under with without"),
    ("auxiliary", "am are be been being can could did do does had has have is may might must shall should was were will would"),
    ("conjunction", "and but or nor so yet because although while if when where whereas unless until"),
    ("negation", "no not never none neither cannot can't won't don't didn't isn't aren't wasn't weren't"),
    ("quantifier", "all any both each few many more most much none several some such"),
    ("adverb_common", "very really just still already also even only then there here now often always sometimes"),
];
fn words(text: &str) -> Vec<String> {
    // [a-z]+(?:'[a-z]+)? on lowercased text
    let chars: Vec<char> = text.to_lowercase().chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if !chars[i].is_ascii_lowercase() {
            i += 1;
            continue;
        }
        let start = i;
        while i < chars.len() && chars[i].is_ascii_lowercase() {
            i += 1;
        }
        if i + 1 < chars.len() && chars[i] == '\'' && chars[i + 1].is_ascii_lowercase() {
            i += 1;
            while i < chars.len() && chars[i].is_ascii_lowercase() {
                i += 1;
            }
        }
        out.push(chars[start..i].iter().collect());
    }
    out
}
fn lsm_vector(text: &str) -> Vec<(String, f64)> {
    let ws = words(text);
    let total = ws.len().max(1) as f64;
    CATS.iter()
        .map(|(cat, vocab)| {
            let n: usize = vocab
                .split(' ')
                .map(|w| ws.iter().filter(|x| x.as_str() == w).count())
                .sum();
            (cat.to_string(), n as f64 / total)
        })
        .collect()
}
fn stable_hash(text: &str) -> i64 {
    i64::from_str_radix(&sha256_hex(text.as_bytes())[..12], 16).unwrap()
}
fn stylometry(text: &str, dim: usize) -> Result<Vec<f64>, OrganelleError> {
    let ws = words(text);
    let total_words = ws.len().max(1) as f64;
    let total_chars = text.chars().count().max(1) as f64;
    let count_sub = |needle: &str| text.matches(needle).count() as f64;
    let mut vals = vec![
        total_words / 500.0,
        ws.iter().map(|w| w.len()).sum::<usize>() as f64 / total_words / 12.0,
        (count_sub("\n") + 1.0) / 200.0,
        (count_sub("!") + count_sub("?")) / total_chars,
        (count_sub(";") + count_sub(":")) / total_chars,
        (count_sub("-") + count_sub("\u{2014}")) / total_chars,
        text.chars().filter(|c| c.is_uppercase()).count() as f64 / total_chars,
        // \b[A-Z]{2,}\b
        {
            let chars: Vec<char> = text.chars().collect();
            let is_word = |c: char| c.is_alphanumeric() || c == '_';
            let (mut n, mut i) = (0usize, 0usize);
            while i < chars.len() {
                if chars[i].is_ascii_uppercase() && (i == 0 || !is_word(chars[i - 1])) {
                    let start = i;
                    while i < chars.len() && chars[i].is_ascii_uppercase() {
                        i += 1;
                    }
                    if i - start >= 2 && (i == chars.len() || !is_word(chars[i])) {
                        n += 1;
                    }
                } else {
                    i += 1;
                }
            }
            n as f64 / total_words
        },
    ];
    let lv = lsm_vector(text);
    let mut sorted_cats: Vec<&str> = CATS.iter().map(|(c, _)| *c).collect();
    sorted_cats.sort();
    for cat in sorted_cats {
        vals.push(lv.iter().find(|(c, _)| c == cat).unwrap().1);
    }
    let mut vec = vec![0.0; dim];
    for (i, v) in vals.iter().take(dim).enumerate() {
        vec[i] = *v;
    }
    let cleaned: Vec<char> = ws.join(" ").chars().collect();
    if dim <= 20 && cleaned.len() > 2 {
        return Err(err(
            "dim must exceed 20 when trigrams present (source index error)",
        ));
    }
    for i in 0..cleaned.len().saturating_sub(2) {
        let gram: String = cleaned[i..i + 3].iter().collect();
        let idx = 20 + (stable_hash(&gram) as usize % (dim - 20).max(1));
        vec[idx] += 1.0;
    }
    if dim > 20 {
        let norm = vec[20..].iter().map(|x| x * x).sum::<f64>().sqrt();
        if norm > 0.0 {
            for v in vec[20..].iter_mut() {
                *v /= norm;
            }
        }
    }
    Ok(vec)
}
fn persona_count(text: &str, alts: &[&str]) -> i64 {
    // \b(?:alt|...)\b re.I; alt syntax: literal, x? optional, [..]? class
    let t: Vec<char> = text.chars().collect();
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    // Backtracking matcher (wave87): '.' is any-char (source regex
    // northern.?strike), and optional elements must not greedily eat
    // the next literal (northernstrike). Returns all possible ends.
    fn match_alt(pat: &[char], t: &[char], pi: usize, ti: usize, out: &mut Vec<usize>) {
        if pi >= pat.len() {
            out.push(ti);
            return;
        }
        if pat[pi] == '[' {
            if let Some(rel) = pat[pi..].iter().position(|&c| c == ']') {
                let close = pi + rel;
                if ti < t.len() && pat[pi + 1..close].contains(&t[ti]) {
                    match_alt(pat, t, close + 2, ti + 1, out);
                }
                match_alt(pat, t, close + 2, ti, out);
            }
            return;
        }
        if pi + 1 < pat.len() && pat[pi + 1] == '?' {
            if ti < t.len() && (pat[pi] == '.' || t[ti].eq_ignore_ascii_case(&pat[pi])) {
                match_alt(pat, t, pi + 2, ti + 1, out);
            }
            match_alt(pat, t, pi + 2, ti, out);
            return;
        }
        if ti < t.len() && (pat[pi] == '.' || t[ti].eq_ignore_ascii_case(&pat[pi])) {
            match_alt(pat, t, pi + 1, ti + 1, out);
        }
    }
    let pats: Vec<Vec<char>> = alts.iter().map(|a| a.chars().collect()).collect();
    let (mut i, mut n) = (0usize, 0i64);
    while i < t.len() {
        let mut matched = None;
        if i == 0 || !is_word(t[i - 1]) {
            for p in &pats {
                let mut ends = Vec::new();
                match_alt(p, &t, 0, i, &mut ends);
                if let Some(end) = ends.into_iter().find(|&e| e == t.len() || !is_word(t[e])) {
                    matched = Some(end);
                    break;
                }
            }
        }
        match matched {
            Some(end) => {
                n += 1;
                i = end.max(i + 1);
            }
            None => i += 1,
        }
    }
    n
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    check_fields(
        input,
        match op {
            "words" | "lsm_vector" | "stable_hash" | "persona_label" | "parse_vector"
            | "parse_iso" => &["text"],
            "lsm_score" => &["a", "b"],
            "stylometry" => &["text", "dim"],
            "train_hinge" => &["samples", "epochs"],
            "softmax" => &["scores"],
            _ => {
                return Err(OrganelleError::not_found(format!(
                    "unknown op {}",
                    echo(op)
                )))
            }
        },
    )?;
    match op {
        "words" => Ok(serde_json::json!({"words": words(&text_of(input, "text")?)})),
        "lsm_vector" => {
            let mut map = serde_json::Map::new();
            for (c, v) in lsm_vector(&text_of(input, "text")?) {
                map.insert(c, serde_json::json!(v));
            }
            Ok(serde_json::json!({"vector": Value::Object(map)}))
        }
        "lsm_score" => {
            let a_v = field(input, "a")?;
            let a = a_v
                .as_object()
                .ok_or_else(|| err(format!("a must be a category object, got {}", shape(a_v))))?;
            let b_v = field(input, "b")?;
            let b = b_v
                .as_object()
                .ok_or_else(|| err(format!("b must be a category object, got {}", shape(b_v))))?;
            let cats: Vec<&str> = CATS.iter().map(|(c, _)| *c).collect();
            if a.is_empty()
                || a.len() != b.len()
                || a.keys()
                    .any(|k| !cats.contains(&k.as_str()) || !b.contains_key(k))
            {
                return Err(err(
                    "a and b must carry the same non-empty set of known categories",
                ));
            }
            let mut detail = serde_json::Map::new();
            let mut vals = Vec::new();
            for (cat, _) in CATS {
                let (Some(av), Some(bv)) = (a.get(cat), b.get(cat)) else {
                    continue;
                };
                let av = av
                    .as_f64()
                    .filter(|v| v.is_finite() && (0.0..=1.0).contains(v) && !v.is_sign_negative())
                    .ok_or_else(|| err("category values must be numbers in [0,1]"))?;
                let bv = bv
                    .as_f64()
                    .filter(|v| v.is_finite() && (0.0..=1.0).contains(v) && !v.is_sign_negative())
                    .ok_or_else(|| err("category values must be numbers in [0,1]"))?;
                // No absolute epsilon (wave87: 1e-6 scored 0 vs 1e-9 as ~1).
                let s = if av == bv {
                    1.0
                } else {
                    (1.0 - (av - bv).abs() / (av + bv)).clamp(0.0, 1.0)
                };
                detail.insert(cat.into(), serde_json::json!(py_round(s, 6)));
                vals.push(s);
            }
            Ok(
                serde_json::json!({"score": vals.iter().sum::<f64>() / vals.len() as f64,
                                  "detail": Value::Object(detail) }),
            )
        }
        "stable_hash" => Ok(serde_json::json!({"hash":
            stable_hash(&text_of(input, "text")?)})),
        "stylometry" => {
            let dim = match input.get("dim") {
                None => 96usize,
                Some(v) => v
                    .as_u64()
                    .filter(|d| (1..=100_000).contains(d))
                    .map(|d| d as usize)
                    .ok_or_else(|| {
                        err(format!(
                            "dim must be an integer in 1..=100000, got {}",
                            shape(v)
                        ))
                    })?,
            };
            Ok(serde_json::json!({"features": stylometry(
                &text_of(input, "text")?, dim)?}))
        }
        "persona_label" => {
            let text = text_of(input, "text")?;
            let patterns: [(&str, &[&str]); 6] = [
                ("ponyboy", &["ponyboy"]),
                ("northern_strike", &["northern.?strike"]),
                ("lucidota", &["lucidota", "luci"]),
                ("indy_reads", &["indy[_ -]?reads", "indy"]),
                ("zachary", &["zachary", "zach"]),
                ("operator", &["operator"]),
            ];
            let mut hits: Vec<(&str, i64)> = patterns
                .iter()
                .map(|(l, alts)| (*l, persona_count(&text, alts)))
                .filter(|(_, c)| *c > 0)
                .collect();
            hits.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
            Ok(
                serde_json::json!({"label": hits.first().map(|h| h.0).unwrap_or(""),
                "hits": hits.iter().map(|(l, c)|
                    serde_json::json!({"label": l, "count": c}))
                    .collect::<Vec<_>>() }),
            )
        }
        "train_hinge" => {
            let samples_v = field(input, "samples")?;
            let samples = samples_v.as_array().ok_or_else(|| {
                err(format!(
                    "samples must be an array, got {}",
                    shape(samples_v)
                ))
            })?;
            if samples.is_empty() || samples.len() > 10_000 {
                return Err(err("samples must contain 1..=10000 entries"));
            }
            let epochs = match input.get("epochs") {
                None => 5usize,
                Some(v) => v
                    .as_u64()
                    .filter(|e| *e <= 100_000)
                    .map(|e| e as usize)
                    .ok_or_else(|| {
                        err(format!(
                            "epochs must be an integer in 0..=100000, got {}",
                            shape(v)
                        ))
                    })?,
            };
            if epochs.saturating_mul(samples.len()) > 2_000_000 {
                return Err(err("epochs*samples work cap exceeded (max 2000000)"));
            }
            for s in samples {
                check_fields(s, &["text", "label"])?;
                text_of(s, "text")?;
                let label_v = field(s, "label")?;
                let label = label_v.as_str().ok_or_else(|| {
                    err(format!("label must be a string, got {}", shape(label_v)))
                })?;
                if label.is_empty()
                    || label.trim() != label
                    || label.chars().count() > 4096
                    || label.chars().any(invisible)
                {
                    return Err(err("label must be non-empty, unpadded, and without invisible/control characters"));
                }
            }
            let mut labels: Vec<String> = samples
                .iter()
                .filter_map(|s| s["label"].as_str().map(String::from))
                .collect();
            labels.sort();
            labels.dedup();
            // Wave87 work budgets: inner loop is epochs x samples x
            // labels x dim (the old cap ignored labels), and total
            // sample text was unbounded at 10000 x 100000 chars.
            let total_text: usize = samples
                .iter()
                .map(|s| s["text"].as_str().map_or(0, |t| t.chars().count()))
                .sum();
            if total_text > 1_000_000 {
                return Err(err("samples total text exceeds 1000000 chars"));
            }
            if epochs
                .saturating_mul(samples.len())
                .saturating_mul(labels.len())
                > 2_000_000
            {
                return Err(err("epochs*samples*labels work cap exceeded (max 2000000)"));
            }
            let x: Vec<Vec<f64>> = samples
                .iter()
                .map(|s| stylometry(s["text"].as_str().unwrap_or(""), 96))
                .collect::<Result<_, _>>()?;
            let dim = 96;
            let mu: Vec<f64> = (0..dim)
                .map(|j| x.iter().map(|r| r[j]).sum::<f64>() / x.len() as f64)
                .collect();
            let sigma: Vec<f64> = (0..dim)
                .map(|j| {
                    let var = x
                        .iter()
                        .map(|r| (r[j] - mu[j]) * (r[j] - mu[j]))
                        .sum::<f64>()
                        / x.len() as f64;
                    var.sqrt() + 1e-6
                })
                .collect();
            let xs: Vec<Vec<f64>> = x
                .iter()
                .map(|r| (0..dim).map(|j| (r[j] - mu[j]) / sigma[j]).collect())
                .collect();
            let mut w = vec![vec![0.0; dim]; labels.len()];
            for _ in 0..epochs {
                for (row, s) in xs.iter().zip(samples) {
                    let Some(label) = s["label"].as_str() else {
                        continue;
                    };
                    let yi = labels.iter().position(|l| l == label).unwrap();
                    for (ci, wci) in w.iter_mut().enumerate() {
                        let y = if ci == yi { 1.0 } else { -1.0 };
                        let margin = y * wci.iter().zip(row).map(|(a, b)| a * b).sum::<f64>();
                        if margin < 1.0 {
                            for (wj, rj) in wci.iter_mut().zip(row) {
                                *wj += 0.03 * y * rj;
                            }
                        }
                    }
                }
            }
            Ok(serde_json::json!({"labels": labels, "weights": w,
                "mu_sigma": ([mu, sigma].concat()) }))
        }
        "softmax" => {
            let scores = f64_list_named(field(input, "scores")?, "scores")?;
            if scores.is_empty() {
                return Ok(serde_json::json!({"probabilities": []}));
            }
            // Exact-integer path (wave87): 2^53+1 vs 2^53 collapsed to
            // equal f64 scores and 0.5/0.5 probabilities.
            let raw = input["scores"].as_array().unwrap();
            let ints: Option<Vec<i128>> = raw
                .iter()
                .map(|v| {
                    v.as_i64()
                        .map(i128::from)
                        .or_else(|| v.as_u64().map(i128::from))
                })
                .collect();
            let exps: Vec<f64> = match ints {
                Some(ints) if !ints.is_empty() => {
                    let mx = *ints.iter().max().unwrap();
                    ints.iter().map(|s| ((s - mx) as f64).exp()).collect()
                }
                _ => {
                    let mx = scores.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
                    scores.iter().map(|s| (s - mx).exp()).collect()
                }
            };
            let denom = exps.iter().sum::<f64>().max(1e-9);
            Ok(serde_json::json!({"probabilities":
                exps.iter().map(|e| e / denom).collect::<Vec<_>>()}))
        }
        "parse_vector" => {
            let text = text_of(input, "text")?;
            if text.is_empty() {
                return Ok(serde_json::json!({"vector": Value::Null}));
            }
            let s = text.trim();
            let s = if s.starts_with('[') && s.ends_with(']') {
                &s[1..s.len() - 1]
            } else {
                s
            };
            // Wave156: the empty list literal is a vector, not garbage.
            if s.trim().is_empty() && text.trim().starts_with('[') {
                return Ok(serde_json::json!({"vector": []}));
            }
            // Wave121: Python float() accepts digit-group underscores
            // (between digits only); Rust parse rejects them whole.
            let parse_py_float = |p: &str| -> Option<f64> {
                let p = p.trim();
                let bytes = p.as_bytes();
                for (i, &b) in bytes.iter().enumerate() {
                    if b == b'_'
                        && (i == 0
                            || i + 1 == bytes.len()
                            || !bytes[i - 1].is_ascii_digit()
                            || !bytes[i + 1].is_ascii_digit())
                    {
                        return None;
                    }
                }
                p.replace('_', "").parse::<f64>().ok()
            };
            let parsed: Option<Vec<f64>> = s.split(',').map(parse_py_float).collect();
            Ok(serde_json::json!({"vector": match parsed {
                Some(v) if v.iter().all(|x| x.is_finite()) => serde_json::json!(v),
                _ => Value::Null }}))
        }
        "parse_iso" => {
            // datetime.fromisoformat subset -> epoch seconds (UTC default)
            let raw = text_of(input, "text")?;
            if raw.is_empty() {
                return Ok(serde_json::json!({"epoch": Value::Null}));
            }
            let s = raw.replace('Z', "+00:00");
            let parse = |s: &str| -> Option<f64> {
                let (date, rest) = match s.find(['T', ' ']) {
                    Some(i) => (&s[..i], &s[i + 1..]),
                    None => (s, "00:00:00+00:00"),
                };
                let d: Vec<i64> = date
                    .split('-')
                    .map(|p| p.parse().ok())
                    .collect::<Option<_>>()?;
                // Wave121: fromisoformat requires 4/2/2-digit date parts;
                // f64 parsing below also accepted exponent/signed/
                // trailing-dot time and offset components.
                let date_widths = [4usize, 2, 2];
                if d.len() != 3
                    || date.split('-').enumerate().any(|(i, p)| {
                        p.len() != date_widths[i] || !p.bytes().all(|b| b.is_ascii_digit())
                    })
                    || !(1..=9999).contains(&d[0])
                    || !(1..=12).contains(&d[1])
                {
                    return None;
                }
                let leap = (d[0] % 4 == 0 && d[0] % 100 != 0) || d[0] % 400 == 0;
                let dim = [
                    31,
                    if leap { 29 } else { 28 },
                    31,
                    30,
                    31,
                    30,
                    31,
                    31,
                    30,
                    31,
                    30,
                    31,
                ][(d[1] - 1) as usize];
                if d[2] < 1 || d[2] > dim {
                    return None;
                }
                let (time, offset) = match rest.rfind(['+', '-']) {
                    Some(i) if i > 0 => (&rest[..i], &rest[i..]),
                    _ => (rest, "+00:00"),
                };
                let time_parts: Vec<&str> = time.split(':').collect();
                if time_parts.len() < 2
                    || time_parts.len() > 3
                    || time_parts[..2]
                        .iter()
                        .any(|p| p.len() != 2 || !p.bytes().all(|b| b.is_ascii_digit()))
                    || time_parts.get(2).is_some_and(|sec| {
                        let (whole, frac) = match sec.split_once('.') {
                            Some((w, f)) => (w, Some(f)),
                            None => (*sec, None),
                        };
                        whole.len() != 2
                            || !whole.bytes().all(|b| b.is_ascii_digit())
                            || frac.is_some_and(|f| {
                                f.is_empty() || !f.bytes().all(|b| b.is_ascii_digit())
                            })
                    })
                {
                    return None;
                }
                let t: Vec<f64> = time_parts
                    .iter()
                    .map(|p| p.parse().ok())
                    .collect::<Option<_>>()?;
                if t.len() < 2 || t.len() > 3 {
                    return None;
                }
                if t[0].fract() != 0.0
                    || t[1].fract() != 0.0
                    || !(0.0..24.0).contains(&t[0])
                    || !(0.0..60.0).contains(&t[1])
                    || t.get(2).is_some_and(|s| !(0.0..60.0).contains(s))
                {
                    return None;
                }
                let sign = if offset.starts_with('-') { -1.0 } else { 1.0 };
                if offset[1..]
                    .split(':')
                    .any(|p| p.len() != 2 || !p.bytes().all(|b| b.is_ascii_digit()))
                {
                    return None;
                }
                let off: Vec<f64> = offset[1..]
                    .split(':')
                    .map(|p| p.parse().ok())
                    .collect::<Option<_>>()?;
                if off.is_empty()
                    || off.len() > 3
                    || off.iter().any(|v| v.fract() != 0.0 || *v < 0.0)
                    || off[0] > 23.0
                    || off.get(1).is_some_and(|v| *v > 59.0)
                    || off.get(2).is_some_and(|v| *v > 59.0)
                {
                    return None;
                }
                let offset_secs = sign
                    * (off[0] * 3600.0
                        + off.get(1).copied().unwrap_or(0.0) * 60.0
                        + off.get(2).copied().unwrap_or(0.0));
                if offset_secs.abs() >= 86400.0 {
                    return None;
                }
                // days from civil (Howard Hinnant)
                let (mut y, m, dd) = (d[0], d[1], d[2]);
                if m <= 2 {
                    y -= 1;
                }
                let era = if y >= 0 { y } else { y - 399 } / 400;
                let yoe = y - era * 400;
                let mp = (m + 9) % 12;
                let doy = (153 * mp + 2) / 5 + dd - 1;
                let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
                let days = era * 146097 + doe - 719468;
                Some(
                    days as f64 * 86400.0
                        + t[0] * 3600.0
                        + t[1] * 60.0
                        + t.get(2).copied().unwrap_or(0.0)
                        - offset_secs,
                )
            };
            Ok(serde_json::json!({"epoch": parse(&s)}))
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
        name: "hard-truth".to_string(),
        codon: "hu".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference hard-truth math organelle (ALGOS hard_truth_math.py port); parse_vector empty list literal is []; error echoes no invisible/control; missing/null/mistyped fields distinct".to_string(),
        contracts: vec![
            Contract {
                op: "words".to_string(),
                description: "Word tokens".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["text"],"properties":{"text":{"type":"string","maxLength":100000}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "lsm_vector".to_string(),
                description: "LSM function-word vector".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["text"],"properties":{"text":{"type":"string","maxLength":100000}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "lsm_score".to_string(),
                description: "LSM score between vectors".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["a", "b"],"properties":{"a":{"type":"object","additionalProperties":{"type":"number","minimum":0,"maximum":1}},"b":{"type":"object","additionalProperties":{"type":"number","minimum":0,"maximum":1}}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "stable_hash".to_string(),
                description: "SHA256 prefix hash".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["text"],"properties":{"text":{"type":"string","maxLength":100000}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "stylometry".to_string(),
                description: "Stylometry feature vector".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["text"],"properties":{"text":{"type":"string","maxLength":100000},"dim":{"type":"integer","minimum":1,"maximum":100000}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "persona_label".to_string(),
                description: "Persona pattern label".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["text"],"properties":{"text":{"type":"string","maxLength":100000}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "train_hinge".to_string(),
                description: "Hinge classifier training".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["samples"],"properties":{"samples":{"type":"array","minItems":1,"maxItems":10000,"items":{"type":"object","additionalProperties":false,"required":["text","label"],"properties":{"text":{"type":"string","maxLength":100000},"label":{"type":"string","minLength":1,"maxLength":4096}}}},"epochs":{"type":"integer","minimum":0,"maximum":100000}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "softmax".to_string(),
                description: "Softmax".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["scores"],"properties":{"scores":{"type":"array","maxItems":100000,"items":{"type":"number"}}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "parse_vector".to_string(),
                description: "Parse vector text".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["text"],"properties":{"text":{"type":"string","maxLength":100000}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "parse_iso".to_string(),
                description: "Parse ISO datetime to epoch".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["text"],"properties":{"text":{"type":"string","maxLength":100000}}}),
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
