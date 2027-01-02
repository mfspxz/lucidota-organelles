//! Shared helpers for reference organelles: a minimal dependency-free
//! HTTP/1.1 client (http:// only — https is honestly refused) and a small
//! HTML text extractor. Pure std; deterministic.
//!
//! [`callkit`] is the exception that proves the rule: the time,
//! receipt-sink, and async-transport machinery for HTTPS-calling
//! organelles, implemented once (it carries this crate's only
//! non-std dependencies, target-gated exactly as its consumers
//! gated them before consolidation).

use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct HttpResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    pub truncated: bool,
}

#[derive(Debug, Clone)]
pub struct HttpError(pub String);

impl std::fmt::Display for HttpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "http: {}", self.0)
    }
}

/// Wave157: extended invisible set (variation selectors incl.
/// supplement, tag chars, Hangul fillers, grapheme joiner, braille
/// blank, ...) leaked through error echoes / identity checks;
/// truncation is marked with U+2026.
pub(crate) fn invisible(c: char) -> bool {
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

fn parse_url(url: &str) -> Result<(String, u16, String, String), HttpError> {
    // Wave56: whitespace/control bytes (CRLF request smuggling), userinfo,
    // empty hosts and port 0 were accepted; fragments were sent to the
    // server. All refused/stripped here.
    if url.chars().any(|c| c.is_control() || c == ' ' || c == '\\') {
        return Err(HttpError(
            "URL contains whitespace/control/backslash".into(),
        ));
    }
    let url = url.split('#').next().unwrap_or("");
    // Wave157: scheme is case-insensitive, and a query with no path
    // (http://host?q=1) is canonical — the authority previously
    // swallowed the query and the host check refused the URL.
    let rest = match url.get(..7) {
        Some(prefix) if prefix.eq_ignore_ascii_case("http://") => &url[7..],
        _ => {
            return Err(HttpError(
                "only http:// URLs supported in reference build".to_string(),
            ))
        }
    };
    let (authority, path) = match rest.find(['/', '?']) {
        Some(i) if rest.as_bytes()[i] == b'/' => (&rest[..i], rest[i..].to_string()),
        Some(i) => (&rest[..i], format!("/{}", &rest[i..])),
        None => (rest, "/".to_string()),
    };
    if authority.is_empty() || authority.contains('@') {
        return Err(HttpError(
            "empty host or userinfo not supported".to_string(),
        ));
    }
    let parse_port = |s: &str| -> Result<u16, HttpError> {
        // Wave88: leading-zero ports are non-canonical (octal ambiguity
        // in some resolvers/clients).
        if s.len() > 1 && s.starts_with('0') {
            return Err(HttpError("bad port".to_string()));
        }
        let port: u16 = s.parse().map_err(|_| HttpError("bad port".to_string()))?;
        if port == 0 {
            return Err(HttpError("port 0 is not a destination".to_string()));
        }
        Ok(port)
    };
    let (host, port) = if let Some(rest6) = authority.strip_prefix('[') {
        let close = rest6
            .find(']')
            .ok_or_else(|| HttpError("unterminated IPv6 host".to_string()))?;
        let host = &rest6[..close];
        if host.is_empty()
            || !host
                .chars()
                .all(|c| c.is_ascii_hexdigit() || c == ':' || c == '.')
        {
            return Err(HttpError("bad IPv6 host".to_string()));
        }
        let tail = &rest6[close + 1..];
        let port = if tail.is_empty() {
            80
        } else if let Some(p) = tail.strip_prefix(':') {
            parse_port(p)?
        } else {
            return Err(HttpError("bad authority".to_string()));
        };
        (host.to_string(), port)
    } else {
        let (host, port) = match authority.rfind(':') {
            Some(i) => (authority[..i].to_string(), parse_port(&authority[i + 1..])?),
            None => (authority.to_string(), 80),
        };
        // Wave88: empty labels, underscore labels, hyphen-edge labels,
        // and leading-zero IPv4 octets were accepted.
        let labels: Vec<&str> = host.split('.').collect();
        let bad_label = labels.iter().any(|l| {
            l.is_empty()
                || l.len() > 63
                || l.starts_with('-')
                || l.ends_with('-')
                || !l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        });
        let ipv4ish = labels.iter().all(|l| l.chars().all(|c| c.is_ascii_digit()));
        let bad_ipv4 = ipv4ish
            && (labels.len() != 4
                || labels.iter().any(|l| {
                    (l.len() > 1 && l.starts_with('0'))
                        || l.parse::<u32>().map_or(true, |n| n > 255)
                }));
        if host.is_empty() || host.len() > 253 || bad_label || bad_ipv4 {
            return Err(HttpError("bad host".to_string()));
        }
        (host, port)
    };
    Ok((host, port, path, authority.to_string()))
}

fn do_request(
    method: &str,
    url: &str,
    body: Option<&[u8]>,
    timeout_ms: u64,
    max_bytes: usize,
) -> Result<HttpResponse, HttpError> {
    let (host, port, path, host_header) = parse_url(url)?;
    let timeout = Duration::from_millis(timeout_ms.clamp(1, 30_000));
    let addr = format!("{host}:{port}")
        .to_socket_addrs()
        .map_err(|e| HttpError(format!("dns: {e}")))?
        .next()
        .ok_or_else(|| HttpError("no address".to_string()))?;
    let mut stream = TcpStream::connect_timeout(&addr, timeout)
        .map_err(|e| HttpError(format!("connect: {e}")))?;
    stream
        .set_read_timeout(Some(timeout))
        .map_err(|e| HttpError(format!("timeout: {e}")))?;
    stream
        .set_write_timeout(Some(timeout))
        .map_err(|e| HttpError(format!("timeout: {e}")))?;

    let mut req =
        format!("{method} {path} HTTP/1.1\r\nHost: {host_header}\r\nConnection: close\r\n");
    if let Some(b) = body {
        req.push_str(&format!(
            "Content-Type: application/json\r\nContent-Length: {}\r\n",
            b.len()
        ));
    }
    req.push_str("\r\n");
    stream
        .write_all(req.as_bytes())
        .map_err(|e| HttpError(format!("write: {e}")))?;
    if let Some(b) = body {
        stream
            .write_all(b)
            .map_err(|e| HttpError(format!("write body: {e}")))?;
    }

    // Read headers first (bounded), then body up to max_bytes.
    // Wave88: interim 1xx heads (100 Continue etc.) are skipped, not
    // returned as the final response.
    let mut interim = 0usize;
    let (status, headers, content_length, chunked) = loop {
        let mut head = Vec::with_capacity(8192);
        let mut one = [0u8; 1];
        loop {
            if head.len() > 65536 {
                return Err(HttpError("header too large".to_string()));
            }
            match stream.read(&mut one) {
                Ok(0) => break,
                Ok(_) => {
                    head.push(one[0]);
                    if head.len() >= 4 && &head[head.len() - 4..] == b"\r\n\r\n" {
                        break;
                    }
                }
                Err(e) => return Err(HttpError(format!("read head: {e}"))),
            }
        }
        if head.len() < 4 || &head[head.len() - 4..] != b"\r\n\r\n" {
            return Err(HttpError("incomplete response head".to_string()));
        }
        let head_str = String::from_utf8_lossy(&head);
        let mut lines = head_str.lines();
        let status_line = lines
            .next()
            .ok_or_else(|| HttpError("empty response".to_string()))?;
        // Wave56: any protocol token and any numeric status were accepted.
        let mut parts = status_line.split_whitespace();
        let proto = parts.next().unwrap_or("");
        if proto != "HTTP/1.0" && proto != "HTTP/1.1" {
            return Err(HttpError(format!("bad status line: {}", echo(status_line))));
        }
        let status_str = parts.next().unwrap_or("");
        let status: u16 = status_str
            .parse()
            .ok()
            .filter(|_| status_str.len() == 3)
            .filter(|s| (100..=599).contains(s))
            .ok_or_else(|| HttpError(format!("bad status line: {}", echo(status_line))))?;
        let mut headers = Vec::new();
        let mut content_length: Option<usize> = None;
        let mut chunked = false;
        for line in lines {
            if line.is_empty() {
                continue;
            }
            if headers.len() >= 512 {
                return Err(HttpError("too many headers".to_string()));
            }
            // Wave56: malformed header lines were silently dropped;
            // conflicting/invalid Content-Length was last-wins/ignored.
            let (k, v) = line
                .split_once(':')
                .ok_or_else(|| HttpError(format!("malformed header line: {}", echo(line))))?;
            let k = k.trim().to_string();
            let v = v.trim().to_string();
            if k.is_empty()
                || !k
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "!#$%&'*+-.^_`|~".contains(c))
            {
                return Err(HttpError(format!("malformed header name: {}", echo(&k))));
            }
            // Wave122: header values carried C0/DEL controls
            // (ESC terminal sequences) through to callers; HTAB
            // is the only permitted control.
            if v.bytes().any(|b| (b < 0x20 && b != b'\t') || b == 0x7f) {
                return Err(HttpError(format!(
                    "malformed header value for: {}",
                    echo(&k)
                )));
            }
            if k.eq_ignore_ascii_case("content-length") {
                let n: usize = v
                    .parse()
                    .map_err(|_| HttpError("bad content-length".to_string()))?;
                match content_length {
                    Some(prev) if prev != n => {
                        return Err(HttpError("conflicting content-length".to_string()))
                    }
                    _ => content_length = Some(n),
                }
            }
            if k.eq_ignore_ascii_case("transfer-encoding") {
                if v.eq_ignore_ascii_case("chunked") {
                    chunked = true;
                } else {
                    return Err(HttpError(format!(
                        "unsupported transfer-encoding: {}",
                        echo(&v)
                    )));
                }
            }
            headers.push((k, v));
        }
        if (100..200).contains(&status) && status != 101 {
            interim += 1;
            if interim > 8 {
                return Err(HttpError("too many interim responses".to_string()));
            }
            continue;
        }
        if chunked && content_length.is_some() {
            return Err(HttpError(
                "both transfer-encoding and content-length".to_string(),
            ));
        }
        break (status, headers, content_length, chunked);
    };

    // Wave94: 101/204/304 carry no body regardless of Content-Length;
    // counting the declared length flagged truncation (and waited for
    // bytes that never come on a kept-alive connection).
    if matches!(status, 101 | 204 | 304) {
        return Ok(HttpResponse {
            status,
            headers,
            body: Vec::new(),
            truncated: false,
        });
    }

    // Wave56: body reads overshot Content-Length (one read could
    // deliver more), short bodies were not flagged truncated,
    // chunked bodies returned framing garbage, and max_bytes =
    // usize::MAX overflowed max_bytes + 1.
    let cap = max_bytes.saturating_add(1);
    let mut body_out: Vec<u8> = Vec::new();
    let mut truncated = false;
    if chunked {
        let read_line = |stream: &mut TcpStream| -> Option<Vec<u8>> {
            let mut line = Vec::new();
            let mut b = [0u8; 1];
            loop {
                if line.len() > 8192 {
                    return None;
                }
                match stream.read(&mut b) {
                    Ok(0) => return None,
                    Ok(_) => {
                        if b[0] == b'\n' {
                            if line.last() == Some(&b'\r') {
                                line.pop();
                            }
                            return Some(line);
                        }
                        line.push(b[0]);
                    }
                    Err(_) => return None,
                }
            }
        };
        loop {
            let Some(size_line) = read_line(&mut stream) else {
                truncated = true;
                break;
            };
            let size_str = String::from_utf8_lossy(&size_line);
            let size_hex = size_str.split(';').next().unwrap_or("").trim();
            let Ok(size) = usize::from_str_radix(size_hex, 16) else {
                return Err(HttpError("bad chunk size".to_string()));
            };
            if size == 0 {
                // Trailers until an empty line (count-capped: a
                // server streaming trailer lines forever must not
                // hold the client past its inactivity timeout).
                let mut trailers = 0usize;
                while let Some(t) = read_line(&mut stream) {
                    if t.is_empty() {
                        break;
                    }
                    trailers += 1;
                    if trailers > 512 {
                        truncated = true;
                        break;
                    }
                    // Wave157: trailer lines were swallowed
                    // unvalidated (control bytes, malformed lines).
                    let line = String::from_utf8_lossy(&t);
                    let valid = line.split_once(':').is_some_and(|(k, v)| {
                        let k = k.trim();
                        !k.is_empty()
                            && k.chars()
                                .all(|c| c.is_ascii_alphanumeric() || "!#$%&'*+-.^_`|~".contains(c))
                            && !v.bytes().any(|b| (b < 0x20 && b != b'\t') || b == 0x7f)
                            && !v.chars().any(invisible)
                    });
                    if !valid {
                        return Err(HttpError(format!(
                            "malformed trailer line: {}",
                            echo(&line)
                        )));
                    }
                }
                break;
            }
            let mut remaining = size;
            let mut buf = [0u8; 8192];
            while remaining > 0 {
                let want = remaining.min(buf.len());
                match stream.read(&mut buf[..want]) {
                    Ok(0) => {
                        truncated = true;
                        break;
                    }
                    Ok(n) => {
                        remaining -= n;
                        if body_out.len() < cap {
                            let take = n.min(cap - body_out.len());
                            body_out.extend_from_slice(&buf[..take]);
                        }
                        // Wave122: cap reached (body already past
                        // max_bytes) — stop reading the rest of a
                        // potentially huge declared chunk; the
                        // outer check reports truncation.
                        if body_out.len() >= cap {
                            break;
                        }
                    }
                    Err(_) => {
                        truncated = true;
                        break;
                    }
                }
            }
            if body_out.len() >= cap {
                truncated = true;
                break;
            }
            // Chunk-terminating CRLF.
            let mut crlf = [0u8; 2];
            let mut got = 0;
            while got < 2 {
                match stream.read(&mut crlf[got..]) {
                    Ok(0) => break,
                    Ok(n) => got += n,
                    Err(_) => break,
                }
            }
            if crlf != *b"\r\n" {
                truncated = true;
                break;
            }
        }
    } else {
        let want = content_length.map_or(cap, |cl| cl.min(cap));
        let mut buf = [0u8; 8192];
        while body_out.len() < want {
            let slice = (want - body_out.len()).min(buf.len());
            match stream.read(&mut buf[..slice]) {
                Ok(0) => break,
                Ok(n) => body_out.extend_from_slice(&buf[..n]),
                Err(_) => break, // timeout mid-body: truncated below
            }
        }
        truncated = match content_length {
            Some(cl) => cl > max_bytes || body_out.len() < cl.min(cap),
            None => body_out.len() > max_bytes,
        };
    }
    if body_out.len() > max_bytes {
        truncated = true;
        body_out.truncate(max_bytes);
    }
    Ok(HttpResponse {
        status,
        headers,
        body: body_out,
        truncated,
    })
}

/// Minimal HTTP GET. `max_bytes` caps the body; excess sets `truncated`.
pub fn http_get(url: &str, timeout_ms: u64, max_bytes: usize) -> Result<HttpResponse, HttpError> {
    do_request("GET", url, None, timeout_ms, max_bytes)
}

/// Minimal HTTP POST with a JSON body; parses a JSON response body.
pub fn http_post_json(
    url: &str,
    body: &serde_json::Value,
    timeout_ms: u64,
    max_bytes: usize,
) -> Result<(u16, serde_json::Value), HttpError> {
    let bytes = serde_json::to_vec(body).map_err(|e| HttpError(format!("encode: {e}")))?;
    let r = do_request("POST", url, Some(&bytes), timeout_ms, max_bytes)?;
    // Wave157: a truncated body that still parsed (complete JSON
    // plus padding inside the cap) was returned as a whole response.
    if r.truncated {
        return Err(HttpError(format!(
            "response body truncated at {} bytes; refusing to parse as complete",
            r.body.len()
        )));
    }
    let v: serde_json::Value =
        serde_json::from_slice(&r.body).map_err(|e| HttpError(format!("decode: {e}")))?;
    Ok((r.status, v))
}

// ---------------------------------------------------------------------------
// HTML extraction
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct Extracted {
    pub title: Option<String>,
    pub text: String,
    pub links: Vec<String>,
}

fn decode_entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        // Wave88: the 12-byte window could split a multibyte char and
        // panic; ';' is ASCII so its byte index is always a boundary.
        let Some(semi) = tail.find(';').filter(|i| *i <= 11) else {
            out.push('&');
            rest = &tail[1..];
            continue;
        };
        let entity = &tail[1..semi];
        let decoded: Option<String> = match entity {
            "amp" | "AMP" => Some("&".into()),
            "lt" | "LT" => Some("<".into()),
            "gt" | "GT" => Some(">".into()),
            "quot" | "QUOT" => Some("\"".into()),
            "Tab" => Some("\t".into()),
            "NewLine" => Some("\n".into()),
            "apos" => Some("'".into()),
            "nbsp" => Some(" ".into()),
            "copy" => Some("\u{a9}".into()),
            "reg" => Some("\u{ae}".into()),
            "hellip" => Some("\u{2026}".into()),
            "mdash" => Some("\u{2014}".into()),
            "ndash" => Some("\u{2013}".into()),
            "eacute" => Some("\u{e9}".into()),
            "Eacute" => Some("\u{c9}".into()),
            "agrave" => Some("\u{e0}".into()),
            "ccedil" => Some("\u{e7}".into()),
            "uuml" => Some("\u{fc}".into()),
            "ouml" => Some("\u{f6}".into()),
            "auml" => Some("\u{e4}".into()),
            "szlig" => Some("\u{df}".into()),
            _ => {
                let num = entity
                    .strip_prefix("#x")
                    .or_else(|| entity.strip_prefix("#X"))
                    .and_then(|h| u32::from_str_radix(h, 16).ok())
                    .or_else(|| entity.strip_prefix('#').and_then(|d| d.parse::<u32>().ok()));
                // NUL/control/invisible numeric entities are not
                // decoded into text (Wave122: bidi overrides,
                // isolates, C1 controls and BOM were decoded).
                num.and_then(char::from_u32)
                    .filter(|c| !invisible(*c))
                    .map(|c| c.to_string())
            }
        };
        match decoded {
            Some(d) => {
                out.push_str(&d);
                rest = &tail[semi + 1..];
            }
            None => {
                out.push('&');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn strip_tags(html: &str) -> (String, Option<String>, Vec<String>) {
    // Wave56: bytes were cast to char (non-ASCII mojibake), the whole
    // tag was lowercased (href values mangled), data-href and href=
    // inside other attribute values counted as links, self-closing
    // script/style swallowed the document, and comment content with
    // '>' leaked into text.
    let mut text = String::new();
    let mut title: Option<String> = None;
    let mut links = Vec::new();
    // Wave122: skip state is a stack of the elements that opened
    // it; a mismatched close (</style> inside <script>) must not
    // end the skip and leak script/style content into text.
    let mut skip_stack: Vec<&'static str> = Vec::new();
    let mut in_title = false;
    let mut title_buf = String::new();
    let bytes = html.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'<' {
            if html[i..].starts_with("<!--") {
                match html[i + 4..].find("-->") {
                    Some(end) => {
                        i += 4 + end + 3;
                        if skip_stack.is_empty() && !in_title {
                            text.push(' ');
                        }
                        continue;
                    }
                    None => break,
                }
            }
            // Find '>' respecting quoted attribute values.
            let mut j = i + 1;
            let mut quote: Option<u8> = None;
            while j < bytes.len() {
                match quote {
                    Some(q) if bytes[j] == q => quote = None,
                    Some(_) => {}
                    None if bytes[j] == b'"' || bytes[j] == b'\'' => quote = Some(bytes[j]),
                    None if bytes[j] == b'>' => break,
                    None => {}
                }
                j += 1;
            }
            if j < bytes.len() {
                let raw_tag = &html[i + 1..j];
                let tag = raw_tag.trim();
                let closing = tag.starts_with('/');
                let self_closing = tag.ends_with('/');
                let name_src = tag.trim_start_matches('/');
                let tag_name: String = name_src
                    .split(|c: char| c.is_whitespace() || c == '/')
                    .next()
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if tag_name == "script" || tag_name == "style" || tag_name == "template" {
                    // Wave157: <template> content is inert, not
                    // rendered text/links.
                    let name: &'static str = match tag_name.as_str() {
                        "script" => "script",
                        "style" => "style",
                        _ => "template",
                    };
                    if closing {
                        if skip_stack.last() == Some(&name) {
                            skip_stack.pop();
                        }
                    } else if !self_closing {
                        skip_stack.push(name);
                    }
                } else if tag_name == "title" && skip_stack.is_empty() {
                    if closing {
                        in_title = false;
                        if title.is_none() {
                            title = Some(decode_entities(title_buf.trim()));
                        }
                    } else if !self_closing {
                        in_title = true;
                        title_buf.clear();
                    }
                } else if tag_name == "a" && !closing && skip_stack.is_empty() {
                    if let Some(href) = extract_attr(tag, "href") {
                        links.push(decode_entities(&href));
                    }
                }
                if skip_stack.is_empty() && !in_title {
                    text.push(' ');
                }
                i = j + 1;
                continue;
            }
        }
        // Consume one full UTF-8 char.
        let ch_len = html[i..].chars().next().map_or(1, |c| c.len_utf8());
        if skip_stack.is_empty() {
            if in_title {
                title_buf.push_str(&html[i..i + ch_len]);
            } else {
                text.push_str(&html[i..i + ch_len]);
            }
        }
        i += ch_len;
    }
    if title.is_none() && in_title && !title_buf.trim().is_empty() {
        title = Some(decode_entities(title_buf.trim()));
    }
    let collapsed = decode_entities(&text)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    (collapsed, title, links)
}

fn extract_attr(tag: &str, name: &str) -> Option<String> {
    // Parse attributes properly: name matching is case-insensitive and
    // exact (data-href is not href), values keep their original case,
    // and href= inside a quoted value is not an attribute.
    let mut rest = tag.trim_start_matches('/');
    // Skip the tag name.
    rest = rest
        .split_once(|c: char| c.is_whitespace() || c == '/')
        .map(|(_, r)| r)
        .unwrap_or("");
    loop {
        rest = rest.trim_start();
        if rest.is_empty() || rest == "/" {
            return None;
        }
        let name_end = rest
            .find(|c: char| c.is_whitespace() || c == '=' || c == '/')
            .unwrap_or(rest.len());
        let attr_name = &rest[..name_end];
        rest = rest[name_end..].trim_start();
        let mut value: Option<String> = None;
        if let Some(after_eq) = rest.strip_prefix('=') {
            let after_eq = after_eq.trim_start();
            if let Some(q) = after_eq.chars().next().filter(|c| *c == '"' || *c == '\'') {
                let inner = &after_eq[q.len_utf8()..];
                let end = inner.find(q)?;
                value = Some(inner[..end].to_string());
                rest = &inner[end + q.len_utf8()..];
            } else {
                // Wave122: an unquoted value ends at whitespace
                // (or the tag's '>'), not at '/': href=/a/b is
                // one value, previously truncated to "".
                let end = after_eq
                    .find(|c: char| c.is_whitespace())
                    .unwrap_or(after_eq.len());
                value = Some(after_eq[..end].to_string());
                rest = &after_eq[end..];
            }
        }
        if attr_name.eq_ignore_ascii_case(name) {
            return value;
        }
        if name_end == 0 && value.is_none() {
            // Stray character (e.g. '/'): skip it to guarantee progress.
            rest = &rest[rest.chars().next().map_or(0, |c| c.len_utf8())..];
        }
    }
}

/// Extract title, visible text, and links from HTML.
pub fn extract_text(html: &str) -> Extracted {
    let (text, title, links) = strip_tags(html);
    Extracted { title, text, links }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_https_honestly() {
        let e = http_get("https://example.com/", 1000, 1024).unwrap_err();
        assert!(e.0.contains("http://"), "{e}");
    }

    #[test]
    fn get_against_local_server() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut buf = [0u8; 4096];
            let _ = s.read(&mut buf);
            let body = b"hello test";
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = s.write_all(resp.as_bytes());
            let _ = s.write_all(body);
        });
        let r = http_get(&format!("http://127.0.0.1:{port}/x"), 3000, 1024).unwrap();
        assert_eq!(r.status, 200);
        assert_eq!(r.body, b"hello test");
        assert!(!r.truncated);
    }

    #[test]
    fn body_truncation_flagged() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut buf = [0u8; 4096];
            let _ = s.read(&mut buf);
            let body = vec![b'a'; 5000];
            let resp =
                "HTTP/1.1 200 OK\r\nContent-Length: 5000\r\nConnection: close\r\n\r\n".to_string();
            let _ = s.write_all(resp.as_bytes());
            let _ = s.write_all(&body);
        });
        let r = http_get(&format!("http://127.0.0.1:{port}/"), 3000, 100).unwrap();
        assert!(r.truncated);
        assert_eq!(r.body.len(), 100);
    }

    #[test]
    fn html_extraction() {
        let html = r#"<html><head><title>Hi</title><style>.x{}</style></head>
            <body><h1>Hello <a href="/p">world</a></h1><script>var x=1;</script></body></html>"#;
        let e = extract_text(html);
        assert_eq!(e.title.as_deref(), Some("Hi"));
        assert!(
            e.text.contains("Hello") && e.text.contains("world"),
            "{}",
            e.text
        );
        assert!(!e.text.contains("var x"), "script leaked: {}", e.text);
        assert_eq!(e.links, vec!["/p".to_string()]);
    }

    #[test]
    fn post_json_roundtrip() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut buf = [0u8; 4096];
            let n = s.read(&mut buf).unwrap_or(0);
            let got = String::from_utf8_lossy(&buf[..n]).to_string();
            assert!(got.starts_with("POST /chat"));
            let body = br#"{"reply":"hi"}"#;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = s.write_all(resp.as_bytes());
            let _ = s.write_all(body);
        });
        let (status, v) = http_post_json(
            &format!("http://127.0.0.1:{port}/chat"),
            &serde_json::json!({"m":1}),
            3000,
            4096,
        )
        .unwrap();
        assert_eq!(status, 200);
        assert_eq!(v["reply"], serde_json::json!("hi"));
    }
}

pub mod callkit;
