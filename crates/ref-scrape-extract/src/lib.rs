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
        description: "reference scrape-and-extract organelle".to_string(),
        contracts: vec![Contract {
            op: "extract".to_string(),
            description: "fetch page, extract title/text/links".to_string(),
            input_schema: serde_json::json!({
                "type": "object", "required": ["url"], "additionalProperties": false,
                "properties": {
                    "url": {"type": "string", "minLength": 8},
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

/// Wave91: error echoes of caller-controlled op/field names are
/// bounded and masked (control/format/bidi chars become '?').
fn bounded(s: &str) -> String {
    s.chars()
        .take(64)
        .map(|c| {
            if c.is_control()
                || matches!(c, '\u{ad}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
                    | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2064}'
                    | '\u{2066}'..='\u{2069}' | '\u{feff}')
            {
                '?'
            } else {
                c
            }
        })
        .collect()
}

fn is_format_char(c: char) -> bool {
    matches!(c, '\u{ad}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
        | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2064}'
        | '\u{2066}'..='\u{2069}' | '\u{feff}')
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
            for k in obj.keys() {
                if !["url", "timeout_ms", "max_bytes"].contains(&k.as_str()) {
                    return Err(OrganelleError::failed(format!(
                        "unknown field \"{}\"",
                        bounded(k)
                    )));
                }
            }
        } else {
            return Err(OrganelleError::failed("input must be an object"));
        }
        let url = input
            .get("url")
            .and_then(|v| v.as_str())
            .ok_or_else(|| OrganelleError::failed("missing string field \"url\""))?;
        if url.len() > 8192 || !url.starts_with("http://") || url.len() < 8 {
            return Err(OrganelleError::failed(
                "url must be an http:// URL of at most 8192 chars",
            ));
        }
        if url
            .chars()
            .any(|c| c.is_control() || c == ' ' || c == '\\' || c == '#' || is_format_char(c))
        {
            return Err(OrganelleError::failed(
                "url host must not contain whitespace, control, format, backslash or fragment",
            ));
        }
        // Wave91: authority ends at '?' as well as '/' — a query-only
        // URL (http://host?x=1) put the query inside the host.
        let rest = &url[7..];
        let auth_end = rest.find(['/', '?']).unwrap_or(rest.len());
        let authority = &rest[..auth_end];
        let fetch_url;
        let fetch = if rest[auth_end..].starts_with('?') {
            fetch_url = format!("http://{authority}/{}", &rest[auth_end..]);
            &fetch_url
        } else {
            url
        };
        if authority.contains('@') {
            return Err(OrganelleError::failed("url must not contain userinfo"));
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
            return Err(OrganelleError::failed("url host must be non-empty"));
        }
        if authority.starts_with('[') && !authority.contains(']') {
            return Err(OrganelleError::failed(
                "url host IPv6 literal must be closed",
            ));
        }
        // Wave91: canonical host validation before egress (the egress
        // gate and transport each parsed a different host shape):
        // IPv6 literals must parse (no zone ids), hostname labels are
        // LDH, IPv4-lookalikes are canonical dotted quads.
        if authority.starts_with('[') {
            if url_host.parse::<std::net::Ipv6Addr>().is_err() {
                return Err(OrganelleError::failed(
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
                return Err(OrganelleError::failed(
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
                return Err(OrganelleError::failed(
                    "url host must be a canonical IPv4 address",
                ));
            }
        }
        if let Some(p) = port {
            // Leading-zero ports are non-canonical (octal ambiguity).
            if p.len() > 1 && p.starts_with('0') {
                return Err(OrganelleError::failed(
                    "url port must be canonical (no leading zeros)",
                ));
            }
            let ok = !p.is_empty()
                && p.bytes().all(|b| b.is_ascii_digit())
                && p.parse::<u32>().is_ok_and(|n| (1..=65535).contains(&n));
            if !ok {
                return Err(OrganelleError::failed("url port must be in 1..=65535"));
            }
        } else if authority.contains(':') && !authority.starts_with('[') {
            return Err(OrganelleError::failed("url port must be in 1..=65535"));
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
                    OrganelleError::failed("timeout_ms must be an integer in 1..=30000")
                })?,
        };
        let max_bytes = match input.get("max_bytes") {
            None => 1_048_576usize,
            Some(v) => int_field(v)
                .filter(|t| (1..=10_000_000).contains(t))
                .ok_or_else(|| {
                    OrganelleError::failed("max_bytes must be an integer in 1..=10000000")
                })? as usize,
        };
        // P1 lane 3: host egress policy gates the fetch (default deny).
        host.approve_egress(fetch)?;
        let r = ref_common::http_get(fetch, timeout_ms, max_bytes)
            .map_err(|e| OrganelleError::failed(e.to_string()))?;
        let html = String::from_utf8_lossy(&r.body);
        let ex = ref_common::extract_text(&html);
        Ok(serde_json::json!({
            "url": url,
            "status": r.status,
            "title": ex.title,
            "text": ex.text,
            "links": ex.links,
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
