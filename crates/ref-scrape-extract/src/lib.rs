//! org-022 — Reference organelle: scrape-extract (codon `se`).
//!
//! Fetches an http:// page and extracts title, visible text, and links.
//! ExternalEffect, requires `net.fetch`. Outbound egress is approved by the
//! host against its allowlist (P1 lane 3): default-deny.

use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
use organelle_manifest::{
    Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
    MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
};
use serde_json::Value;
use std::sync::Arc;

fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "scrape-extract".to_string(),
        codon: "se".to_string(),
        version: "1.0.0".to_string(),
        description: "reference scrape-and-extract organelle; strict invisible/missing-null-mistyped handling".to_string(),
        contracts: vec![Contract {
            op: "extract".to_string(),
            description: "fetch page, extract title/text/links; strict invisible/missing-null-mistyped handling".to_string(),
            input_schema: serde_json::json!({
                "type": "object", "required": ["url"], "additionalProperties": false,
                "properties": {
                    "url": {"type": "string", "minLength": 8, "maxLength": 8192},
                    "timeout_ms": {"type": "integer", "minimum": 1, "maximum": 30000},
                    "max_bytes": {"type": "integer", "minimum": 1, "maximum": 10000000}
                }
            }),
            mutation_class: Some(MutationClass::ExternalEffect),
            required_capability: Some("net.fetch".to_string()),
        }],
        authority: Authority {
            mutation_class: MutationClass::ExternalEffect,
            declared_valence: Valence::Candidate,
            required_capability: Some("net.fetch".to_string()),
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

/// Wave161: full extended invisible set (U+17B4/B5, U+2028/2029,
/// U+2060-206F, U+2800, U+E0100-E01EF completed).
fn is_invisible(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{ad}' | '\u{034f}' | '\u{061c}' | '\u{115f}' | '\u{1160}'
            | '\u{17b4}' | '\u{17b5}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
            | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{2800}'
            | '\u{3164}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}'
            | '\u{e0001}' | '\u{e0020}'..='\u{e007f}' | '\u{e0100}'..='\u{e01ef}')
}
fn bounded(s: &str) -> String {
    let mut out: String = s
        .chars()
        .take(64)
        .map(|c| if is_invisible(c) { '?' } else { c })
        .collect();
    if s.chars().nth(64).is_some() {
        out.push('\u{2026}');
    }
    out
}

fn is_format_char(c: char) -> bool {
    is_invisible(c) && !c.is_control()
}

/// Wave161: JSON shape name for missing/null/mistyped distinction.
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

pub struct ScrapeExtract {
    manifest: OrganelleManifest,
}

pub fn organelle() -> Arc<dyn Organelle> {
    Arc::new(ScrapeExtract {
        manifest: manifest(),
    })
}

impl Organelle for ScrapeExtract {
    fn manifest(&self) -> OrganelleManifest {
        self.manifest.clone()
    }

    fn handle(
        &self,
        _ctx: &CallContext,
        host: &dyn HostRef,
        op: &str,
        input: Value,
    ) -> Result<Value, OrganelleError> {
        if op != "extract" {
            return Err(OrganelleError::not_found(format!(
                "unknown op {}",
                bounded(op)
            )));
        }
        // Wave27: validate before egress; absent optional fields keep
        // defaults (5000ms / 1MiB), present mistyped/out-of-range values
        // (schema bounds) are errors, never silent defaults. Direct
        // handle bypasses the host schema gate.
        // Wave57: unknown fields refused; URL authority validated
        // before egress (userinfo/fragment/backslash/control/empty
        // host/bad port must not reach the egress gate or the wire).
        if let Some(obj) = input.as_object() {
            for (k, v) in obj {
                if !["url", "timeout_ms", "max_bytes"].contains(&k.as_str()) {
                    return Err(OrganelleError::new(
                        "rejected",
                        format!("unknown field \"{}\" (value: {})", bounded(k), shape(v)),
                    ));
                }
            }
        } else {
            return Err(OrganelleError::new(
                "rejected",
                format!("input must be an object, got {}", shape(&input)),
            ));
        }
        // Wave125: missing vs mistyped url distinct; scheme/host are
        // case-insensitive and canonicalized to lowercase for fetch/output.
        let url = match input.get("url") {
            None => return Err(OrganelleError::new("rejected", "missing field \"url\"")),
            Some(v) => v.as_str().ok_or_else(|| {
                OrganelleError::new(
                    "rejected",
                    format!("url must be a string, got {}", shape(v)),
                )
            })?,
        };
        // Wave161: url[..7] panicked when a multibyte char crossed
        // byte 7 (e.g. "http:/éx"); get() refuses instead. Length is
        // schema chars, not bytes.
        if !(8..=8192).contains(&url.chars().count())
            || !url
                .get(..7)
                .is_some_and(|p| p.eq_ignore_ascii_case("http://"))
        {
            return Err(OrganelleError::new(
                "rejected",
                "url must be an http:// URL of at most 8192 chars",
            ));
        }
        // Wave125: raw non-ASCII / DEL / invalid percent-encoding must
        // not reach the wire (canonical URLs percent-encode).
        let bad_percent = {
            let b = url.as_bytes();
            (0..b.len()).any(|i| {
                b[i] == b'%'
                    && (i + 2 >= b.len()
                        || !b[i + 1].is_ascii_hexdigit()
                        || !b[i + 2].is_ascii_hexdigit())
            })
        };
        if url
            .chars()
            .any(|c| c.is_control() || c == ' ' || c == '\\' || c == '#' || is_format_char(c))
        {
            return Err(OrganelleError::new(
                "rejected",
                "url host/path must not contain whitespace, control, invisible/format, backslash or fragment",
            ));
        }
        if !url.is_ascii() || bad_percent {
            return Err(OrganelleError::new(
                "rejected",
                "url must be ASCII percent-encoded",
            ));
        }
        // Wave91: authority ends at '?' as well as '/' — a query-only
        // URL (http://host?x=1) put the query inside the host.
        let rest = &url[7..];
        let auth_end = rest.find(['/', '?']).unwrap_or(rest.len());
        let authority = &rest[..auth_end];
        let tail = &rest[auth_end..];
        let path_query = if tail.starts_with('?') {
            format!("/{tail}")
        } else if tail.is_empty() {
            "/".to_string()
        } else {
            tail.to_string()
        };
        // Canonical fetch URL: lowercase scheme + authority.
        let fetch_url = format!("http://{}{path_query}", authority.to_ascii_lowercase());
        let fetch = &fetch_url;
        // Wave125: output URL never echoes the query (may carry secrets).
        let output_url = format!(
            "http://{}{}",
            authority.to_ascii_lowercase(),
            path_query.split('?').next().unwrap_or("/")
        );
        // Wave161: trailing junk after an IPv6 literal ("[::1]junk")
        // was accepted as authority and reached the egress gate.
        if let Some(rest) = authority.strip_prefix('[') {
            if let Some((_, after)) = rest.split_once(']') {
                if !after.is_empty() && !after.starts_with(':') {
                    return Err(OrganelleError::new(
                        "rejected",
                        "url authority after IPv6 literal must be :port",
                    ));
                }
            }
        }
        if authority.contains('@') {
            return Err(OrganelleError::new(
                "rejected",
                "url must not contain userinfo",
            ));
        }
        let (url_host, port) = if let Some(rest) = authority.strip_prefix('[') {
            match rest.split_once(']') {
                Some((h, "")) => (h, None),
                Some((h, p)) => (h, p.strip_prefix(':')),
                None => ("", None),
            }
        } else {
            match authority.split_once(':') {
                Some((h, p)) => (h, Some(p)),
                None => (authority, None),
            }
        };
        if url_host.is_empty() {
            return Err(OrganelleError::new(
                "rejected",
                "url host must be non-empty",
            ));
        }
        if authority.starts_with('[') && !authority.contains(']') {
            return Err(OrganelleError::new(
                "rejected",
                "url host IPv6 literal must be closed",
            ));
        }
        // Wave91: canonical host validation before egress (the egress
        // gate and transport each parsed a different host shape):
        // IPv6 literals must parse (no zone ids), hostname labels are
        // LDH, IPv4-lookalikes are canonical dotted quads.
        if authority.starts_with('[') {
            if url_host.parse::<std::net::Ipv6Addr>().is_err() {
                return Err(OrganelleError::new(
                    "rejected",
                    "url host must be a valid IPv6 literal",
                ));
            }
        } else {
            let labels: Vec<&str> = url_host.split('.').collect();
            let bad_label = url_host.len() > 253
                || labels.iter().any(|l| {
                    l.is_empty()
                        || l.len() > 63
                        || l.starts_with('-')
                        || l.ends_with('-')
                        || !l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
                });
            if bad_label {
                return Err(OrganelleError::new(
                    "rejected",
                    "url host must be a canonical hostname",
                ));
            }
            let ipv4ish = labels
                .iter()
                .all(|l| !l.is_empty() && l.chars().all(|c| c.is_ascii_digit()));
            if ipv4ish
                && (labels.len() != 4
                    || labels.iter().any(|l| {
                        (l.len() > 1 && l.starts_with('0'))
                            || l.parse::<u32>().map_or(true, |n| n > 255)
                    }))
            {
                return Err(OrganelleError::new(
                    "rejected",
                    "url host must be a canonical IPv4 address",
                ));
            }
        }
        if let Some(p) = port {
            // Leading-zero ports are non-canonical (octal ambiguity).
            if p.len() > 1 && p.starts_with('0') {
                return Err(OrganelleError::new(
                    "rejected",
                    "url port must be canonical (no leading zeros)",
                ));
            }
            let ok = !p.is_empty()
                && p.bytes().all(|b| b.is_ascii_digit())
                && p.parse::<u32>().is_ok_and(|n| (1..=65535).contains(&n));
            if !ok {
                return Err(OrganelleError::new(
                    "rejected",
                    "url port must be in 1..=65535",
                ));
            }
        } else if authority.contains(':') && !authority.starts_with('[') {
            return Err(OrganelleError::new(
                "rejected",
                "url port must be in 1..=65535",
            ));
        }
        // JSON Schema "integer" admits integral floats (5000.0); the
        // host gate accepts them, so direct handle must agree.
        fn int_field(v: &Value) -> Option<u64> {
            v.as_u64().or_else(|| {
                v.as_f64()
                    .filter(|f| f.is_finite() && f.fract() == 0.0 && *f >= 0.0)
                    .map(|f| f as u64)
            })
        }
        let timeout_ms = match input.get("timeout_ms") {
            None => 5000,
            Some(v) => int_field(v)
                .filter(|t| (1..=30_000).contains(t))
                .ok_or_else(|| {
                    OrganelleError::new(
                        "rejected",
                        format!(
                            "timeout_ms must be an integer in 1..=30000, got {}",
                            shape(v)
                        ),
                    )
                })?,
        };
        let max_bytes = match input.get("max_bytes") {
            None => 1_048_576usize,
            Some(v) => int_field(v)
                .filter(|t| (1..=10_000_000).contains(t))
                .ok_or_else(|| {
                    OrganelleError::new(
                        "rejected",
                        format!(
                            "max_bytes must be an integer in 1..=10000000, got {}",
                            shape(v)
                        ),
                    )
                })? as usize,
        };
        // P1 lane 3: host egress policy gates the fetch (default deny).
        host.approve_egress(fetch)?;
        let r = ref_common::http_get(fetch, timeout_ms, max_bytes)
            .map_err(|e| OrganelleError::failed(e.to_string()))?;
        let html = String::from_utf8_lossy(&r.body);
        let ex = ref_common::extract_text(&html);
        // Wave125: dangerous-scheme links (javascript:/data:/...) dropped
        // and count/length capped. Relative links stay raw — resolving
        // them broke pinned equivalence-matrix semantics (attempt2 log),
        // so resolution is withdrawn, filtering kept.
        let mut links: Vec<String> = Vec::new();
        for raw in &ex.links {
            if links.len() >= 4096 {
                break;
            }
            let l = raw.trim();
            if l.is_empty() || l.len() > 8192 {
                continue;
            }
            if let Some(colon) = l.find(':') {
                let scheme = &l[..colon];
                let scheme_like = !scheme.is_empty()
                    && scheme
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
                    && scheme
                        .chars()
                        .next()
                        .is_some_and(|c| c.is_ascii_alphabetic());
                if scheme_like
                    && !scheme.eq_ignore_ascii_case("http")
                    && !scheme.eq_ignore_ascii_case("https")
                {
                    continue;
                }
            }
            // Wave161: invisible-carrying links (incl. scheme-smuggling
            // "java<U+200B>script:") were kept verbatim.
            if !l
                .chars()
                .any(|c| c.is_control() || c == ' ' || is_format_char(c))
            {
                links.push(l.to_string());
            }
        }
        Ok(serde_json::json!({
            "url": output_url,
            "status": r.status,
            "title": ex.title,
            "text": ex.text,
            "links": links,
            "bytes": r.body.len(),
            "truncated": r.truncated,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use organelle_host::Host;
    use std::io::{Read, Write};

    const PAGE: &[u8] = b"<html><head><title>Fixture</title></head><body><p>Hello <a href=\"/x\">there</a></p><script>bad()</script></body></html>";

    fn serve_once() -> u16 {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut buf = [0u8; 4096];
            let _ = s.read(&mut buf);
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                PAGE.len()
            );
            let _ = s.write_all(resp.as_bytes());
            let _ = s.write_all(PAGE);
        });
        port
    }

    fn extract_on(h: &std::sync::Arc<Host>, url: &str) -> Result<Value, organelle_host::CallError> {
        h.register(organelle()).unwrap();
        let ctx = CallContext::new("test", vec!["net.fetch".to_string()]);
        h.call(&ctx, "se", "extract", serde_json::json!({"url": url}))
            .map(|ok| ok.output)
    }

    #[test]
    fn extract_local_page() {
        let port = serve_once();
        let h = Host::new();
        h.set_egress_policy(organelle_host::EgressPolicy::allowlist(&["127.0.0.1"]).unwrap());
        let out = extract_on(&h, &format!("http://127.0.0.1:{port}/")).unwrap();
        assert_eq!(out["title"], serde_json::json!("Fixture"));
        assert!(
            out["text"].as_str().unwrap().contains("Hello"),
            "{}",
            out["text"]
        );
        assert!(!out["text"].as_str().unwrap().contains("bad()"));
        assert_eq!(out["links"], serde_json::json!(["/x"]));
    }

    #[test]
    fn disallowed_host_denied() {
        let port = serve_once();
        let h = Host::new();
        h.set_egress_policy(organelle_host::EgressPolicy::allowlist(&["example.com"]).unwrap());
        let e = extract_on(&h, &format!("http://127.0.0.1:{port}/")).unwrap_err();
        assert_eq!(e.verdict, organelle_host::CallVerdict::Failed);
        assert!(e.reason.contains("egress denied"), "{}", e.reason);
        assert!(!e.receipt_id.is_empty());
    }

    #[test]
    fn no_policy_default_deny() {
        let port = serve_once();
        let h = Host::new();
        let e = extract_on(&h, &format!("http://127.0.0.1:{port}/")).unwrap_err();
        assert_eq!(e.verdict, organelle_host::CallVerdict::Failed);
        assert!(e.reason.contains("egress denied"), "{}", e.reason);
    }

    #[test]
    fn manifest_validates() {
        let m = serde_json::to_value(manifest()).unwrap();
        assert!(organelle_manifest::validate_manifest_json(&m).is_ok());
    }
}
