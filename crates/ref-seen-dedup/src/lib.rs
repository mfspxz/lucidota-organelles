//! ref-seen-dedup (codon `dx`) — port of krampus-express/krx-dedup + krx-core item (A47), ingest-etl/etl-epic dedup (A48)
//! (batch9 lane AA). ReadOnly, Proven.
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

/// Wave150: extended invisible set (variation selectors incl.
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
/// Wave150: name the actual JSON shape; missing vs null vs mistyped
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
#[allow(dead_code)]
fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

const B2_IV: [u64; 8] = [
    0x6a09e667f3bcc908,
    0xbb67ae8584caa73b,
    0x3c6ef372fe94f82b,
    0xa54ff53a5f1d36f1,
    0x510e527fade682d1,
    0x9b05688c2b3e6c1f,
    0x1f83d9abfb41bd6b,
    0x5be0cd19137e2179,
];
const B2_SIGMA: [[usize; 16]; 12] = [
    [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15],
    [14, 10, 4, 8, 9, 15, 13, 6, 1, 12, 0, 2, 11, 7, 5, 3],
    [11, 8, 12, 0, 5, 2, 15, 13, 10, 14, 3, 6, 7, 1, 9, 4],
    [7, 9, 3, 1, 13, 12, 11, 14, 2, 6, 5, 10, 4, 0, 15, 8],
    [9, 0, 5, 7, 2, 4, 10, 15, 14, 1, 11, 12, 6, 8, 3, 13],
    [2, 12, 6, 10, 0, 11, 8, 3, 4, 13, 7, 5, 15, 14, 1, 9],
    [12, 5, 1, 15, 14, 13, 4, 10, 0, 7, 6, 3, 9, 2, 8, 11],
    [13, 11, 7, 14, 12, 1, 3, 9, 5, 0, 15, 4, 8, 6, 2, 10],
    [6, 15, 14, 9, 11, 3, 0, 8, 12, 2, 13, 7, 1, 4, 10, 5],
    [10, 2, 8, 4, 7, 6, 1, 5, 15, 11, 9, 14, 3, 12, 13, 0],
    [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15],
    [14, 10, 4, 8, 9, 15, 13, 6, 1, 12, 0, 2, 11, 7, 5, 3],
];
fn blake2b(outlen: usize, data: &[u8]) -> Vec<u8> {
    let mut h = B2_IV;
    h[0] ^= 0x0101_0000 ^ (outlen as u64); // keylen 0, fanout 1, depth 1
    let compress = |h: &mut [u64; 8], block: &[u8], t: u128, last: bool| {
        let mut m = [0u64; 16];
        for i in 0..16 {
            m[i] = u64::from_le_bytes(block[i * 8..i * 8 + 8].try_into().unwrap());
        }
        let mut v = [0u64; 16];
        v[..8].copy_from_slice(h);
        v[8..].copy_from_slice(&B2_IV);
        v[12] ^= t as u64;
        v[13] ^= (t >> 64) as u64;
        if last {
            v[14] = !v[14];
        }
        fn g(v: &mut [u64; 16], a: usize, b: usize, c: usize, d: usize, x: u64, y: u64) {
            v[a] = v[a].wrapping_add(v[b]).wrapping_add(x);
            v[d] = (v[d] ^ v[a]).rotate_right(32);
            v[c] = v[c].wrapping_add(v[d]);
            v[b] = (v[b] ^ v[c]).rotate_right(24);
            v[a] = v[a].wrapping_add(v[b]).wrapping_add(y);
            v[d] = (v[d] ^ v[a]).rotate_right(16);
            v[c] = v[c].wrapping_add(v[d]);
            v[b] = (v[b] ^ v[c]).rotate_right(63);
        }
        for s in &B2_SIGMA {
            g(&mut v, 0, 4, 8, 12, m[s[0]], m[s[1]]);
            g(&mut v, 1, 5, 9, 13, m[s[2]], m[s[3]]);
            g(&mut v, 2, 6, 10, 14, m[s[4]], m[s[5]]);
            g(&mut v, 3, 7, 11, 15, m[s[6]], m[s[7]]);
            g(&mut v, 0, 5, 10, 15, m[s[8]], m[s[9]]);
            g(&mut v, 1, 6, 11, 12, m[s[10]], m[s[11]]);
            g(&mut v, 2, 7, 8, 13, m[s[12]], m[s[13]]);
            g(&mut v, 3, 4, 9, 14, m[s[14]], m[s[15]]);
        }
        for i in 0..8 {
            h[i] ^= v[i] ^ v[i + 8];
        }
    };
    let mut offset = 0usize;
    while data.len() - offset > 128 {
        compress(
            &mut h,
            &data[offset..offset + 128],
            (offset + 128) as u128,
            false,
        );
        offset += 128;
    }
    let mut block = [0u8; 128];
    let rem = &data[offset..];
    block[..rem.len()].copy_from_slice(rem);
    compress(&mut h, &block, data.len() as u128, true);
    let mut out = Vec::with_capacity(64);
    for word in h {
        out.extend_from_slice(&word.to_le_bytes());
    }
    out.truncate(outlen);
    out
}

fn invisible(c: char) -> bool {
    is_invisible(c)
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

fn url_text(input: &Value, key: &str) -> Result<String, OrganelleError> {
    let t = capped_text(input, key)?;
    // Pinned trim-normalization: outer padding is trimmed by
    // normalize_url; internal spaces/controls are rejected.
    if t.trim()
        .chars()
        .any(|c| (c as u32) < 32 || (c as u32) == 127 || c == ' ' || is_invisible(c))
    {
        return Err(err(format!(
            "{key} must not contain spaces or invisible/control characters"
        )));
    }
    Ok(t)
}
fn capped_text(input: &Value, key: &str) -> Result<String, OrganelleError> {
    let t = text_of(input, key)?;
    if t.chars().count() > 1_000_000 {
        return Err(err(format!("{key} exceeds 1000000 chars")));
    }
    Ok(t)
}
fn clean_id(id: &str) -> Result<String, OrganelleError> {
    // Arbitrary string ids are pre-existing check semantics; blank/
    // padded identities are rejected and 64-hex ids case-canonicalized.
    // Identities are bounded (4096/no-control) like every other crate.
    if id.trim().is_empty()
        || id.trim() != id
        || id.chars().count() > 4096
        || id.chars().any(invisible)
    {
        return Err(err(
            "id must be non-blank unpadded, <= 4096 chars, no invisible/control characters",
        ));
    }
    if is_valid_id(id) {
        Ok(id.to_lowercase())
    } else {
        Ok(id.to_string())
    }
}
fn is_valid_id(id: &str) -> bool {
    id.len() == 64 && id.bytes().all(|b| b.is_ascii_hexdigit())
}
fn pct_key(k: &str) -> String {
    // Wave150: percent-encoded tracking names (utm_%73ource) evaded
    // the drop list; decode %XX escapes before comparing.
    let b = k.as_bytes();
    let mut out = String::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && i + 2 < b.len()
            && (b[i + 1] as char).is_ascii_hexdigit()
            && (b[i + 2] as char).is_ascii_hexdigit()
        {
            let v = u8::from_str_radix(&k[i + 1..i + 3], 16).unwrap_or(b'%');
            out.push((v as char).to_ascii_lowercase());
            i += 3;
        } else {
            out.push((b[i] as char).to_ascii_lowercase());
            i += 1;
        }
    }
    out
}
fn normalize_url(raw: &str) -> String {
    // krx-core item::normalize_url (url crate semantics for http/https):
    // fragment dropped, default port dropped, tracking params dropped,
    // remaining query pairs sorted. Unparseable input returned trimmed.
    let s = raw.trim();
    let Some((scheme, rest)) = s.split_once("://") else {
        return s.to_string();
    };
    let scheme = scheme.to_lowercase();
    if scheme != "http" && scheme != "https" {
        return s.to_string();
    }
    let (authority_path, _frag) = match rest.split_once('#') {
        Some((a, f)) => (a, Some(f)),
        None => (rest, None),
    };
    let (authority_path, query) = match authority_path.split_once('?') {
        Some((a, q)) => (a, Some(q)),
        None => (authority_path, None),
    };
    let (authority, path) = match authority_path.find('/') {
        Some(i) => (&authority_path[..i], &authority_path[i..]),
        None => (authority_path, "/"),
    };
    if authority.is_empty() || authority.contains(char::is_whitespace) {
        return s.to_string();
    }
    // Wave114: userinfo is case-sensitive; lowercasing the whole
    // authority merged distinct credentials. Host lowercased only.
    // Ports normalized (leading zeros stripped, default dropped,
    // >65535 unparseable like the url crate).
    let (userinfo, hostport) = match authority.rsplit_once('@') {
        Some((u, h)) => (Some(u.to_string()), h),
        None => (None, authority),
    };
    let hostport = hostport.to_lowercase();
    let (host, port) = if hostport.starts_with('[') {
        match hostport.find(']') {
            Some(i) if hostport[i + 1..].starts_with(':') => (
                hostport[..=i].to_string(),
                Some(hostport[i + 2..].to_string()),
            ),
            _ => (hostport.clone(), None),
        }
    } else {
        match hostport.rsplit_once(':') {
            Some((h, p)) => (h.to_string(), Some(p.to_string())),
            None => (hostport.clone(), None),
        }
    };
    if host.is_empty() {
        // Wave150: empty host canonicalized to malformed scheme:///
        return s.to_string();
    }
    let authority = match port {
        None => host,
        Some(p) => {
            if p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()) {
                return s.to_string();
            }
            match p.parse::<u64>() {
                Ok(n) if n <= 65535 => {
                    if (scheme == "http" && n == 80) || (scheme == "https" && n == 443) {
                        host
                    } else {
                        format!("{host}:{n}")
                    }
                }
                _ => return s.to_string(),
            }
        }
    };
    let authority = match userinfo {
        Some(u) => format!("{u}@{authority}"),
        None => authority,
    };
    // Wave114: dot segments resolve (url crate semantics).
    let path = {
        let mut segs: Vec<&str> = Vec::new();
        let mut trailing = false;
        for seg in path.split('/').skip(1) {
            // Wave150: percent-encoded dot segments (%2e, .%2e,
            // %2e%2e) resolve like the url crate.
            let decoded = seg.to_lowercase().replace("%2e", ".");
            match decoded.as_str() {
                "." => trailing = true,
                ".." => {
                    segs.pop();
                    trailing = true;
                }
                _ => {
                    segs.push(seg);
                    trailing = seg.is_empty();
                }
            }
        }
        let mut p = format!("/{}", segs.join("/"));
        if trailing && !p.ends_with('/') {
            p.push('/');
        }
        p
    };
    const DROP: [&str; 10] = [
        "utm_source",
        "utm_medium",
        "utm_campaign",
        "utm_term",
        "utm_content",
        "fbclid",
        "gclid",
        "msclkid",
        "mc_cid",
        "mc_eid",
    ];
    let mut kept: Vec<(String, String)> = Vec::new();
    if let Some(q) = query {
        for pair in q.split('&').filter(|p| !p.is_empty()) {
            let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
            if !DROP.contains(&pct_key(k).as_str()) {
                kept.push((k.to_string(), v.to_string()));
            }
        }
    }
    kept.sort();
    let mut out = format!("{scheme}://{authority}{path}");
    if !kept.is_empty() {
        out.push('?');
        out.push_str(
            &kept
                .iter()
                .map(|(k, v)| format!("{k}={v}"))
                .collect::<Vec<_>>()
                .join("&"),
        );
    }
    out
}
fn json_escape(s: &str) -> String {
    // serde_json string escaping (canonical payloads below).
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            // Wave114: serde emits \b/\f; \u0008/\u000c changed the id.
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "normalize_url" => {
            check_fields(input, &["url"])?;
            Ok(serde_json::json!({"url": normalize_url(&url_text(input, "url")?)}))
        }
        "item_id" => {
            check_fields(input, &["title", "url", "summary"])?;
            // Item::new canonical: {"url":..,"title":trim,"summary":trim}
            // serde_json Map sorts keys (BTree): summary,title,url.
            let canon = format!(
                "{{\"summary\":{},\"title\":{},\"url\":{}}}",
                json_escape(capped_text(input, "summary")?.trim()),
                json_escape(capped_text(input, "title")?.trim()),
                json_escape(&normalize_url(&url_text(input, "url")?))
            );
            // content_hash: first 32 bytes of blake2b-512 hex.
            let digest = blake2b(64, canon.as_bytes());
            let id: String = digest[..32].iter().map(|b| format!("{b:02x}")).collect();
            Ok(serde_json::json!({"id": id, "canonical": canon,
                "url": normalize_url(&url_text(input, "url")?)}))
        }
        "triple_id" => {
            check_fields(
                input,
                &["subject", "verb", "object", "valid_from", "valid_to"],
            )?;
            // Optionals first: mistyped validity window was masked by
            // malformed identity fields.
            let valid_from = match input.get("valid_from") {
                None => 0,
                Some(v) => v.as_i64().ok_or_else(|| {
                    err(format!("valid_from must be an integer, got {}", shape(v)))
                })?,
            };
            let valid_to = match input.get("valid_to") {
                None => i64::MAX,
                Some(v) => v
                    .as_i64()
                    .ok_or_else(|| err(format!("valid_to must be an integer, got {}", shape(v))))?,
            };
            let ident = |key: &str| -> Result<String, OrganelleError> {
                let t = capped_text(input, key)?;
                if t.trim().is_empty()
                    || t.trim() != t
                    || t.chars().count() > 4096
                    || t.chars().any(invisible)
                {
                    return Err(err(format!(
                        "{key} must be non-blank unpadded, <= 4096 chars, no invisible/control characters"
                    )));
                }
                Ok(t)
            };
            if valid_from > valid_to {
                return Err(err("valid_from must be <= valid_to"));
            }
            // DedupKey serde struct order: subject,verb,object,valid_from,valid_to.
            let canon = format!(
                "{{\"subject\":{},\"verb\":{},\"object\":{},\"valid_from\":{},\"valid_to\":{}}}",
                json_escape(&ident("subject")?),
                json_escape(&ident("verb")?),
                json_escape(&ident("object")?),
                valid_from,
                valid_to
            );
            Ok(serde_json::json!({"id": sha256_hex(canon.as_bytes()), "canonical": canon}))
        }
        "load" => {
            check_fields(input, &["text", "mode"])?;
            let mode = match input.get("mode") {
                None => "krx",
                Some(v) => match v.as_str() {
                    Some(m @ ("krx" | "triple")) => m,
                    _ => return Err(err(format!("mode must be krx or triple, got {}", shape(v)))),
                },
            };
            let text = text_of(input, "text")?;
            // Line cap existed but total size was unbounded (100k lines
            // of arbitrary length). 100k 64-hex ids need ~6.5M chars.
            if text.chars().count() > 10_000_000 {
                return Err(err("seen-set text exceeds 10000000 chars"));
            }
            if text.lines().count() > 100_000 {
                return Err(err("seen-set text exceeds 100000 lines"));
            }
            let mut seen: Vec<String> = Vec::new();
            let mut seen_set = std::collections::HashSet::new();
            let mut rejected = 0u32;
            for line in text.lines() {
                let id = line.trim();
                if id.is_empty() {
                    continue;
                }
                if is_valid_id(id) {
                    let id = id.to_lowercase();
                    if seen_set.insert(id.clone()) {
                        seen.push(id);
                    }
                } else {
                    rejected += 1;
                }
            }
            if mode == "triple" && rejected > 0 {
                return Ok(serde_json::json!({"ok": false, "rejected": rejected,
                    "error": format!("{rejected} malformed seen-set line(s) (not 64-hex) — refusing to load a corrupt dedup store")}));
            }
            Ok(
                serde_json::json!({"ok": true, "seen": seen, "rejected": rejected,
                "len": seen.len()}),
            )
        }
        "check" => {
            check_fields(input, &["seen", "ids"])?;
            // ids shape first (mistyped ids were masked by malformed
            // seen), then a borrowed total-identity budget before any
            // string is cloned.
            let ids_v = field(input, "ids")?;
            let ids_arr = ids_v
                .as_array()
                .ok_or_else(|| err(format!("ids must be a string array, got {}", shape(ids_v))))?;
            let seen_arr = match input.get("seen") {
                None => None,
                Some(v) => Some(v.as_array().ok_or_else(|| {
                    err(format!("seen must be a string array, got {}", shape(v)))
                })?),
            };
            if ids_arr.len() > 100_000 || seen_arr.map_or(0, |a| a.len()) > 100_000 {
                return Err(err("seen/ids exceed 100000 entries"));
            }
            let mut total_chars = 0usize;
            for (which, arr) in [("seen", seen_arr), ("ids", Some(ids_arr))] {
                for (i, v) in arr.iter().flat_map(|a| a.iter()).enumerate() {
                    let s = v.as_str().ok_or_else(|| {
                        err(format!("{which}[{i}] must be a string, got {}", shape(v)))
                    })?;
                    total_chars += s.chars().count();
                    if total_chars > 1_000_000 {
                        return Err(err("seen/ids identity chars exceed 1000000 total"));
                    }
                }
            }
            let seen_raw: Vec<String> = seen_arr
                .map(|a| a.iter().map(|v| v.as_str().unwrap().to_string()).collect())
                .unwrap_or_default();
            let ids_raw: Vec<String> = ids_arr
                .iter()
                .map(|v| v.as_str().unwrap().to_string())
                .collect();
            let mut seen: Vec<String> = Vec::new();
            let mut seen_set = std::collections::HashSet::new();
            for id in &seen_raw {
                let id = clean_id(id)?;
                if seen_set.insert(id.clone()) {
                    seen.push(id);
                }
            }
            let mut results = Vec::new();
            let mut appended = Vec::new();
            for raw in &ids_raw {
                let id = clean_id(raw)?;
                if seen_set.contains(&id) {
                    results.push(serde_json::json!({"id": id, "new": false}));
                } else {
                    seen_set.insert(id.clone());
                    seen.push(id.clone());
                    appended.push(id.clone());
                    results.push(serde_json::json!({"id": id, "new": true}));
                }
            }
            Ok(serde_json::json!({"results": results, "appended": appended,
                "len": seen.len()}))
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
        name: "seen-dedup".to_string(),
        codon: "dx".to_string(),
        version: "1.0.0".to_string(),
        description:
            "Reference content-addressed seen-set dedup (krx-dedup A47 + TripleDedupStore A48)"
                .to_string(),
        contracts: vec![
            Contract {
                op: "item_id".to_string(),
                description: "blake2b-512[:32] id over canonical item JSON; title url summary capped 1000000 chars; url no spaces or invisible/control characters".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["title","url","summary"],"properties":{"title":{"type":"string","maxLength":1000000},"url":{"type":"string","maxLength":1000000},"summary":{"type":"string","maxLength":1000000}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "normalize_url".to_string(),
                description: "Canonical URL form; url capped 1000000 chars; tracking params incl percent-encoded names dropped; percent-encoded dot segments resolve; empty host unparseable returned trimmed".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["url"],"properties":{"url":{"type":"string","maxLength":1000000}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "triple_id".to_string(),
                description: "sha256 id over canonical DedupKey JSON; subject verb object non-blank unpadded <=4096 no invisible/control; valid_from default 0 valid_to default i64::MAX; valid_from <= valid_to".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["subject","verb","object"],"properties":{"subject":{"type":"string","maxLength":4096},"verb":{"type":"string","maxLength":4096},"object":{"type":"string","maxLength":4096},"valid_from":{"type":"integer"},"valid_to":{"type":"integer"}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "load".to_string(),
                description: "Parse persisted seen-set text (krx tolerate / triple fail-closed); text capped 10000000 chars 100000 lines; mode krx or triple default krx"
                    .to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["text"],"properties":{"text":{"type":"string","maxLength":10000000},"mode":{"type":"string","enum":["krx","triple"],"default":"krx"}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "check".to_string(),
                description: "Check ids against seen-set, in order; seen ids capped 100000 entries 1000000 identity chars total; ids non-blank unpadded <=4096 no invisible/control".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["ids"],"properties":{"seen":{"type":"array","maxItems":100000,"items":{"type":"string","maxLength":4096}},"ids":{"type":"array","maxItems":100000,"items":{"type":"string","maxLength":4096}}}}),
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
