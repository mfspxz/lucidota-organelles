//! org-014 — Reference organelle: http-fetch (codon `hf`).
//!
//! Fetches an http:// URL (https honestly refused by the reference client).
//! ExternalEffect, requires `net.fetch`. Body capped; truncation flagged.
//! Outbound egress is approved by the host against its allowlist (P1 lane 3):
//! default-deny, so a host with no egress policy refuses every fetch.

use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
use organelle_manifest::{
    Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
    MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
};
use serde_json::Value;
use std::sync::Arc;

/// Wave94: error echoes were unbounded with control/bidi verbatim.
fn echo(s: &str) -> String {
    s.chars()
        .take(64)
        .map(|c| {
            if c.is_control()
                || matches!(c, '\u{00ad}' | '\u{061c}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
                    | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2064}' | '\u{feff}')
            {
                '?'
            } else {
                c
            }
        })
        .collect()
}

fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "http-fetch".to_string(),
        codon: "hf".to_string(),
        version: "1.0.0".to_string(),
        description: "reference HTTP fetch organelle".to_string(),
        contracts: vec![Contract {
            op: "fetch".to_string(),
            description: "GET an http:// URL".to_string(),
            input_schema: serde_json::json!({
                "type": "object", "required": ["url"], "additionalProperties": false,
                "properties": {
                    "url": {"type": "string", "minLength": 8, "maxLength": 4096},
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

/// Validate + normalize a fetch URL (wave61): scheme case-insensitive,
/// authority must be a real host[:port] (no userinfo, port 1..=65535),
/// empty path becomes "/" so query/fragment-only URLs fetch correctly.
fn normalize_url(u: &str) -> Option<String> {
    if !(8..=4096).contains(&u.len())
        || u.chars()
            .any(|c| c.is_whitespace() || c.is_control() || c == '\\')
    {
        return None;
    }
    let rest = u.get(7..)?;
    if !u[..7].eq_ignore_ascii_case("http://") {
        return None;
    }
    let auth_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, tail) = rest.split_at(auth_end);
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    // Wave94: authority validation aligned with the transport
    // (ref-common) and egress layers, which disagreed: leading-zero
    // IPv4/port, underscore/hyphen-edge/overlong labels and malformed
    // IPv6 passed here and egress, then died in the transport; a
    // trailing-dot FQDN (same host egress approves) died there too.
    // Canonical form: lowercase host, single trailing dot stripped,
    // IPv6 compressed.
    let valid_port = |s: &str| {
        !s.is_empty()
            && !(s.len() > 1 && s.starts_with('0'))
            && s.chars().all(|c| c.is_ascii_digit())
            && s.parse::<u32>().is_ok_and(|p| (1..=65535).contains(&p))
    };
    let canonical_authority = if let Some(inner) = authority.strip_prefix('[') {
        let close = inner.find(']')?;
        let addr: std::net::Ipv6Addr = inner[..close].parse().ok()?;
        let after = &inner[close + 1..];
        if after.is_empty() {
            format!("[{addr}]")
        } else {
            let port = after.strip_prefix(':').filter(|p| valid_port(p))?;
            format!("[{addr}]:{port}")
        }
    } else {
        let (host, port) = match authority.rfind(':') {
            Some(i) => {
                if !valid_port(&authority[i + 1..]) {
                    return None;
                }
                (&authority[..i], Some(&authority[i + 1..]))
            }
            None => (authority, None),
        };
        let host = host.strip_suffix('.').unwrap_or(host);
        if host.is_empty() || host.len() > 253 {
            return None;
        }
        let labels: Vec<&str> = host.split('.').collect();
        let bad_label = labels.iter().any(|l| {
            l.is_empty()
                || l.len() > 63
                || l.starts_with('-')
                || l.ends_with('-')
                || !l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        });
        let ipv4ish = labels
            .iter()
            .all(|l| !l.is_empty() && l.chars().all(|c| c.is_ascii_digit()));
        let bad_ipv4 = ipv4ish
            && (labels.len() != 4
                || labels.iter().any(|l| {
                    (l.len() > 1 && l.starts_with('0'))
                        || l.parse::<u32>().map_or(true, |n| n > 255)
                }));
        if bad_label || bad_ipv4 {
            return None;
        }
        match port {
            Some(port) => format!("{}:{port}", host.to_ascii_lowercase()),
            None => host.to_ascii_lowercase(),
        }
    };
    let tail = if tail.is_empty() {
        "/".to_string()
    } else if tail.starts_with(['?', '#']) {
        format!("/{tail}")
    } else {
        tail.to_string()
    };
    Some(format!("http://{canonical_authority}{tail}"))
}

pub struct HttpFetch {
    manifest: OrganelleManifest,
}

pub fn organelle() -> Arc<dyn Organelle> {
    Arc::new(HttpFetch {
        manifest: manifest(),
    })
}

impl Organelle for HttpFetch {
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
        if op != "fetch" {
            return Err(OrganelleError::not_found(format!(
                "unknown op {}",
                echo(op)
            )));
        }
        // Wave29: missing/mistyped url became "" and unbounded
        // timeout_ms/max_bytes were passed through (schema bounds were
        // only enforced if the host validated). Validate here, before
        // egress approval; absent fields keep their defaults.
        // Wave61: unknown/typo'd fields were silently ignored, malformed
        // authorities (empty host, userinfo, port 0/>65535/non-numeric)
        // reached egress approval or the transport, uppercase schemes
        // and query/fragment-only URLs were refused, integral-float
        // bounds were refused though the schema admits them, and lossy
        // UTF-8 body conversion was silent.
        // Wave94: non-object input was reported as a url error.
        let Some(obj) = input.as_object() else {
            return Err(OrganelleError::failed("input: object required"));
        };
        if let Some(k) = obj
            .keys()
            .find(|k| !["url", "timeout_ms", "max_bytes"].contains(&k.as_str()))
        {
            return Err(OrganelleError::failed(format!("unknown field {}", echo(k))));
        }
        // Wave94: mistyped scalars were masked by url errors; validate
        // the bounded scalars before the url.
        let bounded = |k: &str, default: u64, max: u64| -> Result<u64, OrganelleError> {
            match input.get(k) {
                None => Ok(default),
                Some(v) => {
                    let n = v.as_u64().or_else(|| {
                        v.as_f64()
                            .filter(|f| f.is_finite() && f.fract() == 0.0 && *f >= 0.0)
                            .map(|f| f as u64)
                    });
                    n.filter(|n| (1..=max).contains(n)).ok_or_else(|| {
                        OrganelleError::failed(format!("{k} must be integer 1..={max}"))
                    })
                }
            }
        };
        let timeout_ms = bounded("timeout_ms", 5000, 30_000)?;
        let max_bytes = bounded("max_bytes", 262_144, 10_000_000)? as usize;
        let url = input["url"].as_str().and_then(normalize_url);
        let Some(url) = url else {
            return Err(OrganelleError::failed(
                "url required: http:// string 8..=4096 chars, valid authority, no whitespace/controls/backslash",
            ));
        };
        let url = url.as_str();
        // P1 lane 3: the host's egress allowlist is the policy. No policy
        // (default deny) or a non-allowlisted host -> denied, no socket.
        host.approve_egress(url)?;
        match ref_common::http_get(url, timeout_ms, max_bytes) {
            Ok(r) => Ok(serde_json::json!({
                "status": r.status,
                "headers": r.headers.iter().map(|(k, v)| serde_json::json!({"name": k, "value": v})).collect::<Vec<_>>(),
                "body": String::from_utf8_lossy(&r.body).into_owned(),
                "body_lossy": std::str::from_utf8(&r.body).is_err(),
                "bytes": r.body.len(),
                "truncated": r.truncated,
            })),
            Err(e) => Err(OrganelleError::failed(e.to_string())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use organelle_host::Host;
    use std::io::{Read, Write};

    fn serve_once(body: &'static [u8]) -> u16 {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut buf = [0u8; 4096];
            let _ = s.read(&mut buf);
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = s.write_all(resp.as_bytes());
            let _ = s.write_all(body);
        });
        port
    }

    /// Host with an egress allowlist for the given hosts (P1 lane 3).
    fn egress_host(allow: &[&str]) -> std::sync::Arc<Host> {
        let h = Host::new();
        h.set_egress_policy(
            organelle_host::EgressPolicy::allowlist(allow).expect("test allowlist parses"),
        );
        h
    }

    fn fetch_on(h: &std::sync::Arc<Host>, url: &str) -> Result<Value, organelle_host::CallError> {
        h.register(organelle()).unwrap();
        let ctx = CallContext::new("test", vec!["net.fetch".to_string()]);
        h.call(&ctx, "hf", "fetch", serde_json::json!({"url": url}))
            .map(|ok| ok.output)
    }

    #[test]
    fn fetch_local_page() {
        let port = serve_once(b"<html><body>deterministic-fixture</body></html>");
        let h = egress_host(&["127.0.0.1"]);
        let out = fetch_on(&h, &format!("http://127.0.0.1:{port}/")).unwrap();
        assert_eq!(out["status"], serde_json::json!(200));
        assert!(out["body"]
            .as_str()
            .unwrap()
            .contains("deterministic-fixture"));
        assert_eq!(out["truncated"], serde_json::json!(false));
    }

    #[test]
    fn disallowed_host_denied_before_socket() {
        // Policy allows only example.com; 127.0.0.1 is denied by policy —
        // the denial names the host, and no request is attempted.
        let port = serve_once(b"unreachable");
        let h = egress_host(&["example.com"]);
        let e = fetch_on(&h, &format!("http://127.0.0.1:{port}/")).unwrap_err();
        assert_eq!(e.verdict, organelle_host::CallVerdict::Failed);
        assert!(e.reason.contains("egress denied"), "{}", e.reason);
        assert!(e.reason.contains("127.0.0.1"), "{}", e.reason);
        assert!(!e.receipt_id.is_empty());
    }

    #[test]
    fn no_policy_default_deny() {
        // No egress policy installed: every fetch is denied (default deny).
        let port = serve_once(b"unreachable");
        let h = Host::new();
        let e = fetch_on(&h, &format!("http://127.0.0.1:{port}/")).unwrap_err();
        assert_eq!(e.verdict, organelle_host::CallVerdict::Failed);
        assert!(e.reason.contains("egress denied"), "{}", e.reason);
    }

    #[test]
    fn https_refused_honestly() {
        // example.com passes the egress policy; the reference client still
        // honestly refuses https (scheme enforcement is the transport's job).
        let h = egress_host(&["example.com"]);
        let e = fetch_on(&h, "https://example.com/").unwrap_err();
        assert_eq!(e.verdict, organelle_host::CallVerdict::Failed);
        assert!(e.reason.contains("http://"), "{}", e.reason);
    }

    #[test]
    fn without_capability_denied() {
        let h = Host::new();
        h.register(organelle()).unwrap();
        let ctx = CallContext::new("test", vec![]);
        let e = h
            .call(
                &ctx,
                "hf",
                "fetch",
                serde_json::json!({"url": "http://127.0.0.1:1/"}),
            )
            .unwrap_err();
        assert_eq!(e.verdict, organelle_host::CallVerdict::Denied);
    }

    #[test]
    fn manifest_validates() {
        let m = serde_json::to_value(manifest()).unwrap();
        assert!(organelle_manifest::validate_manifest_json(&m).is_ok());
    }
}
