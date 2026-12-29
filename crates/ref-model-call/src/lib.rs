//! org-023 — Reference organelle: model-call (codon `mc`).
//!
//! Calls an OpenAI-compatible chat endpoint when `MODEL_API_URL` is set;
//! otherwise runs an honest deterministic stub (`stub: true` in the output,
//! Candidate valence, and the reply is an echo — never presented as model
//! output). ExternalEffect, requires `model.call`. The live path's egress
//! is approved by the host against its allowlist (P1 lane 3): default-deny.
//! The stub path performs no I/O and needs no egress approval.

use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
use organelle_manifest::{
    Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
    MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
};
use serde_json::Value;
use std::sync::Arc;

pub mod validated;

fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "model-call".to_string(),
        codon: "mc".to_string(),
        version: "1.0.0".to_string(),
        description: "reference model-call organelle (stub unless MODEL_API_URL set)".to_string(),
        contracts: vec![Contract {
            op: "chat".to_string(),
            description: "chat completion".to_string(),
            input_schema: serde_json::json!({
                "type": "object", "required": ["messages"],
                "properties": {
                    "chat_parent_receipt_id": {"type":"string", "description":"Previous same-caller receipt. Replay its complete history plus new messages."},
                    "messages": {
                        "type": "array", "minItems": 1,
                        "items": {
                            "type": "object", "required": ["role", "content"],
                            "properties": {
                                "role": {"enum": ["system","user","assistant"]},
                                "content": {"type": "string"}
                            }
                        }
                    },
                    "model": {"type": "string"}
                }
            }),
            mutation_class: Some(MutationClass::ExternalEffect),
            required_capability: Some("model.call".to_string()),
        }, Contract {
            op: "npc_line".to_string(),
            description: "FGGM validated NPC line: model output is untrusted; only validated {line,topic,confidence} or deterministic authored fallback reaches caller; raw violations quarantined as hashes in receipt".to_string(),
            input_schema: serde_json::json!({
                "type": "object", "required": ["npc_id", "topic"],
                "properties": {
                    "npc_id": {"type": "string"},
                    "topic": {"type": "string"},
                    "context": {"type": "string"},
                    "context_hash": {"type": "string"},
                    "allowed_topics": {"type": "array", "items": {"type": "string"}},
                    "max_chars": {"type": "integer"},
                    "k": {"type": "integer"},
                    "deadline_ms": {"type": "integer"},
                    "model": {"type": "string"}
                }
            }),
            mutation_class: Some(MutationClass::ExternalEffect),
            required_capability: Some("model.call".to_string()),
        }],
        authority: Authority {
            mutation_class: MutationClass::ExternalEffect,
            declared_valence: Valence::Candidate,
            required_capability: Some("model.call".to_string()),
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

pub struct ModelCall {
    manifest: OrganelleManifest,
    limiter: validated::NpcLimiter,
}

pub fn organelle() -> Arc<dyn Organelle> {
    Arc::new(ModelCall {
        manifest: manifest(),
        limiter: validated::NpcLimiter::new(
            validated::DEFAULT_RATE_LIMIT,
            validated::DEFAULT_RATE_WINDOW_MS,
        ),
    })
}

fn stub_reply(messages: &Value) -> String {
    let last_user = messages
        .as_array()
        .map(|arr| {
            arr.iter()
                .rev()
                .find(|m| m["role"] == "user")
                .and_then(|m| m["content"].as_str())
                .unwrap_or("")
        })
        .unwrap_or("");
    format!("stub-echo: {last_user}")
}

impl ModelCall {
    fn npc_line(&self, host: &dyn HostRef, input: &Value) -> Result<Value, OrganelleError> {
        let npc_id = input["npc_id"].as_str().unwrap_or("");
        let topic = input["topic"].as_str().unwrap_or("");
        if npc_id.is_empty() || topic.is_empty() {
            return Err(OrganelleError::failed("npc_id and topic required"));
        }
        let context = input["context"].as_str().unwrap_or("");
        let context_hash = input["context_hash"]
            .as_str()
            .unwrap_or(context)
            .to_string();
        let allowed: Vec<String> = input["allowed_topics"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect()
            })
            .filter(|v: &Vec<String>| !v.is_empty())
            .unwrap_or_else(|| vec!["greeting".into(), "rumour".into(), "farewell".into()]);
        let max_chars = (input["max_chars"]
            .as_u64()
            .unwrap_or(validated::DEFAULT_MAX_CHARS as u64) as usize)
            .clamp(1, 500);
        let k = (input["k"].as_u64().unwrap_or(validated::DEFAULT_K as u64) as u32).min(5);
        let deadline_ms = input["deadline_ms"]
            .as_u64()
            .unwrap_or(validated::DEFAULT_DEADLINE_MS)
            .clamp(1, 30_000);
        let model = input["model"].as_str().unwrap_or("stub").to_string();
        let base = std::env::var("MODEL_API_URL")
            .ok()
            .filter(|b| !b.trim().is_empty());
        let url = match &base {
            Some(b) => {
                let u = format!("{}/chat/completions", b.trim_end_matches('/'));
                host.approve_egress(&u)?;
                Some(u)
            }
            None => None,
        };
        let req = validated::ValidatedRequest {
            npc_id,
            topic,
            context_hash: &context_hash,
            allowed_topics: &allowed,
            max_chars,
            k,
            deadline: std::time::Instant::now() + std::time::Duration::from_millis(deadline_ms),
        };
        let system = format!(
            "You are NPC {npc_id}. Reply with ONLY a JSON object {{\"line\": string, \"topic\": one of {allowed:?}, \"confidence\": number 0..1}}. line max {max_chars} chars, topic must be \"{topic}\". No other text."
        );
        let (out, receipt) = validated::run(&req, &self.limiter, |_attempt, feedback, token| {
            let Some(url) = &url else {
                // Stub path: echo goes through the same validator and
                // fails it, yielding the authored fallback. Honest.
                return Ok(format!("stub-echo: {context}"));
            };
            let mut messages = vec![
                serde_json::json!({"role": "system", "content": system}),
                serde_json::json!({"role": "user", "content": context}),
            ];
            if feedback.is_some() {
                messages.push(serde_json::json!({"role": "user", "content": "invalid_output: respond with only the JSON object described."}));
            }
            let body = serde_json::json!({"model": model, "messages": messages});
            // Transport cancellation: socket timeout = remaining deadline.
            match ref_common::http_post_json(url, &body, token.remaining_ms().max(1), 1_048_576) {
                Ok((status, v)) if (200..300).contains(&status) => Ok(v["choices"][0]["message"]
                    ["content"]
                    .as_str()
                    .unwrap_or("")
                    .to_string()),
                Ok(_) => Err("model_error"),
                Err(_) if token.is_cancelled() => Err("timeout"),
                Err(_) => Err("model_error"),
            }
        });
        Ok(serde_json::json!({
            "line": out.line, "topic": out.topic, "confidence": out.confidence,
            "stub": base.is_none(),
            "receipt": {
                "attempts": receipt.attempts,
                "violations": receipt.violations,
                "quarantine_sha256": receipt.quarantine_sha256,
                "fallback_used": receipt.fallback_used,
                "state": if receipt.fallback_used { "UNKNOWN" } else { "PROVEN" },
                "output_sha256": receipt.output_sha256,
            }
        }))
    }
}

impl Organelle for ModelCall {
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
        if op == "npc_line" {
            return self.npc_line(host, &input);
        }
        if op != "chat" {
            return Err(OrganelleError::not_found(format!("unknown op {op}")));
        }
        let messages = &input["messages"];
        let model = input["model"].as_str().unwrap_or("stub").to_string();

        match std::env::var("MODEL_API_URL") {
            Ok(base) if !base.trim().is_empty() => {
                let url = format!("{}/chat/completions", base.trim_end_matches('/'));
                // P1 lane 3: the provider endpoint must pass the host's
                // egress policy before any socket is opened.
                host.approve_egress(&url)?;
                let body = serde_json::json!({"model": model, "messages": messages});
                match ref_common::http_post_json(&url, &body, 30_000, 1_048_576) {
                    Ok((status, v)) => {
                        if !(200..300).contains(&status) {
                            return Err(OrganelleError::failed(format!("provider http {status}")));
                        }
                        let reply =
                            v["choices"][0]["message"]["content"]
                                .as_str()
                                .ok_or_else(|| {
                                    OrganelleError::failed("provider response missing reply")
                                })?;
                        let mut output = serde_json::json!({
                            "reply": reply, "model": model,
                            "provider": base, "stub": false,
                        });
                        if let Some(served) = v["model"].as_str() {
                            output["model_served"] = Value::String(served.to_owned());
                        }
                        Ok(output)
                    }
                    Err(e) => Err(OrganelleError::failed(e.to_string())),
                }
            }
            _ => Ok(serde_json::json!({
                "reply": stub_reply(messages),
                "model": model,
                "provider": "stub",
                "stub": true,
            })),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use organelle_host::Host;
    use std::io::{BufRead, BufReader, Read, Write};

    // ref-common writes headers and JSON separately. Closing with unread
    // request bytes can reset the connection before the reply arrives.
    fn read_request(stream: impl Read) -> std::io::Result<()> {
        let mut reader = BufReader::new(stream.take(16_384));
        let mut length = None;
        loop {
            let mut line = String::new();
            if reader.read_line(&mut line)? == 0 {
                return Err(std::io::ErrorKind::UnexpectedEof.into());
            }
            if line == "\r\n" {
                break;
            }
            if let Some(value) = line.strip_prefix("Content-Length: ") {
                length = Some(value.trim().parse::<u64>().unwrap());
            }
        }
        let length = length.expect("fixture expects a JSON POST");
        if std::io::copy(&mut reader.take(length), &mut std::io::sink())? != length {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        Ok(())
    }

    #[test]
    fn fixture_reads_split_json_body() {
        let headers = &b"POST / HTTP/1.1\r\nContent-Length: 2\r\n\r\n"[..];
        let mut body = &b"{}"[..];
        read_request(headers.chain(&mut body)).unwrap();
        assert!(body.is_empty());
        assert_eq!(
            read_request(headers.chain(&b"{"[..])).unwrap_err().kind(),
            std::io::ErrorKind::UnexpectedEof
        );
    }

    // MODEL_API_URL is process-global: tests that set/remove it must not run
    // concurrently or they flake (live test sees stub mode and vice versa).
    static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn chat(messages: Value) -> Value {
        let _guard = ENV_LOCK.lock().unwrap();
        let h = Host::new();
        h.register(organelle()).unwrap();
        let ctx = CallContext::new("test", vec!["model.call".to_string()]);
        // Ensure stub mode regardless of ambient env.
        std::env::remove_var("MODEL_API_URL");
        h.call(
            &ctx,
            "mc",
            "chat",
            serde_json::json!({"messages": messages}),
        )
        .unwrap()
        .output
    }

    #[test]
    fn stub_is_honest_and_deterministic() {
        let out = chat(serde_json::json!([
            {"role": "user", "content": "hello there"}
        ]));
        assert_eq!(out["stub"], serde_json::json!(true));
        assert_eq!(out["reply"], serde_json::json!("stub-echo: hello there"));
        assert_eq!(out["provider"], serde_json::json!("stub"));
        // Deterministic: same input, same output.
        let out2 = chat(serde_json::json!([
            {"role": "user", "content": "hello there"}
        ]));
        assert_eq!(out, out2);
    }

    #[test]
    fn live_provider_path_against_local_stub_server() {
        let _guard = ENV_LOCK.lock().unwrap();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            s.set_read_timeout(Some(std::time::Duration::from_secs(5)))
                .unwrap();
            read_request(&s).unwrap();
            let body = br#"{"choices":[{"message":{"content":"live-reply"}}]}"#;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            s.write_all(resp.as_bytes()).unwrap();
            s.write_all(body).unwrap();
        });
        std::env::set_var("MODEL_API_URL", format!("http://127.0.0.1:{port}"));
        let h = Host::new();
        // P1 lane 3: the live provider path needs the endpoint allowlisted.
        h.set_egress_policy(organelle_host::EgressPolicy::allowlist(&["127.0.0.1"]).unwrap());
        h.register(organelle()).unwrap();
        let ctx = CallContext::new("test", vec!["model.call".to_string()]);
        let out = h
            .call(
                &ctx,
                "mc",
                "chat",
                serde_json::json!({"messages": [{"role": "user", "content": "hi"}], "model": "t"}),
            )
            .unwrap()
            .output;
        std::env::remove_var("MODEL_API_URL");
        assert_eq!(out["stub"], serde_json::json!(false));
        assert_eq!(out["reply"], serde_json::json!("live-reply"));
        let chat = h.last_receipt().unwrap().chat.unwrap();
        assert_eq!(chat.model_sent.as_deref(), Some("t"));
        assert!(chat.model_served.is_none());
        assert!(chat.turns[1].speaker_id.starts_with("unverified:provider:"));
    }

    #[test]
    fn without_capability_denied() {
        let h = Host::new();
        h.register(organelle()).unwrap();
        let ctx = CallContext::new("test", vec![]);
        let e = h
            .call(
                &ctx,
                "mc",
                "chat",
                serde_json::json!({"messages": [{"role": "user", "content": "hi"}]}),
            )
            .unwrap_err();
        assert_eq!(e.verdict, organelle_host::CallVerdict::Denied);
    }

    #[test]
    fn npc_line_stub_falls_back_honestly() {
        let _guard = ENV_LOCK.lock().unwrap();
        std::env::remove_var("MODEL_API_URL");
        let h = Host::new();
        h.register(organelle()).unwrap();
        let ctx = CallContext::new("test", vec!["model.call".to_string()]);
        let out = h
            .call(
                &ctx,
                "mc",
                "npc_line",
                serde_json::json!({
                    "npc_id": "marta", "topic": "rumour", "context": "ferry?"
                }),
            )
            .unwrap()
            .output;
        assert_eq!(out["stub"], serde_json::json!(true));
        assert_eq!(out["receipt"]["fallback_used"], serde_json::json!(true));
        assert_eq!(out["receipt"]["state"], serde_json::json!("UNKNOWN"));
        assert!(!out["line"].as_str().unwrap().contains("stub-echo"));
    }

    #[test]
    fn npc_line_live_valid_and_invalid_quarantined() {
        let _guard = ENV_LOCK.lock().unwrap();
        // attempt 1: banned URL line; attempt 2: valid. Retry feedback generic.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for body in [
                br#"{"choices":[{"message":{"content":"{\"line\":\"see https://evil.example\",\"topic\":\"rumour\",\"confidence\":0.9}"}}]}"#.as_slice(),
                br#"{"choices":[{"message":{"content":"{\"line\":\"Ferry is late again.\",\"topic\":\"rumour\",\"confidence\":0.7}"}}]}"#.as_slice(),
            ] {
                let (mut s, _) = listener.accept().unwrap();
                s.set_read_timeout(Some(std::time::Duration::from_secs(5))).unwrap();
                read_request(&s).unwrap();
                let resp = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                s.write_all(resp.as_bytes()).unwrap();
                s.write_all(body).unwrap();
            }
        });
        std::env::set_var("MODEL_API_URL", format!("http://127.0.0.1:{port}"));
        let h = Host::new();
        h.set_egress_policy(organelle_host::EgressPolicy::allowlist(&["127.0.0.1"]).unwrap());
        h.register(organelle()).unwrap();
        let ctx = CallContext::new("test", vec!["model.call".to_string()]);
        let out = h
            .call(
                &ctx,
                "mc",
                "npc_line",
                serde_json::json!({
                    "npc_id": "marta", "topic": "rumour", "context": "ferry?", "model": "t"
                }),
            )
            .unwrap()
            .output;
        std::env::remove_var("MODEL_API_URL");
        assert_eq!(out["line"], serde_json::json!("Ferry is late again."));
        assert_eq!(out["receipt"]["attempts"], serde_json::json!(2));
        assert_eq!(
            out["receipt"]["violations"],
            serde_json::json!(["banned_pattern"])
        );
        assert_eq!(
            out["receipt"]["quarantine_sha256"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        assert!(!out.to_string().contains("evil.example"));
    }

    #[test]
    fn manifest_validates() {
        let m = serde_json::to_value(manifest()).unwrap();
        assert!(organelle_manifest::validate_manifest_json(&m).is_ok());
    }
}
