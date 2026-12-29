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
                "type": "object", "required": ["url"],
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
            return Err(OrganelleError::not_found(format!("unknown op {op}")));
        }
        // Wave29: missing/mistyped url became "" and unbounded
        // timeout_ms/max_bytes were passed through (schema bounds were
        // only enforced if the host validated). Validate here, before
        // egress approval; absent fields keep their defaults.
        let url = input["url"].as_str().filter(|u| {
            (8..=4096).contains(&u.len())
                && u.starts_with("http://")
                && !u.chars().any(|c| c.is_whitespace() || c.is_control())
        });
        let Some(url) = url else {
            return Err(OrganelleError::failed(
                "url required: http:// string 8..=4096 chars, no whitespace/controls",
            ));
        };
        let bounded = |k: &str, default: u64, max: u64| -> Result<u64, OrganelleError> {
            match input.get(k) {
                None => Ok(default),
                Some(v) => v.as_u64().filter(|n| (1..=max).contains(n)).ok_or_else(|| {
                    OrganelleError::failed(format!("{k} must be integer 1..={max}"))
                }),
            }
        };
        let timeout_ms = bounded("timeout_ms", 5000, 30_000)?;
        let max_bytes = bounded("max_bytes", 262_144, 10_000_000)? as usize;
        // P1 lane 3: the host's egress allowlist is the policy. No policy
        // (default deny) or a non-allowlisted host -> denied, no socket.
        host.approve_egress(url)?;
        match ref_common::http_get(url, timeout_ms, max_bytes) {
            Ok(r) => Ok(serde_json::json!({
                "status": r.status,
                "headers": r.headers.iter().map(|(k, v)| serde_json::json!({"name": k, "value": v})).collect::<Vec<_>>(),
                "body": String::from_utf8_lossy(&r.body).into_owned(),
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
