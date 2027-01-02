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
        description: "reference model-call organelle, Candidate (stub unless MODEL_API_URL set); strict input, extended-invisible identities refused and echoes masked, missing/null/mistyped named".to_string(),
        contracts: vec![Contract {
            op: "chat".to_string(),
            description: "chat completion; messages required, missing/null/mistyped named by shape".to_string(),
            input_schema: serde_json::json!({
                "type": "object", "required": ["messages"], "additionalProperties": false,
                "properties": {
                    "messages": {
                        "type": "array", "minItems": 1, "maxItems": 128,
                        "items": {
                            "type": "object", "required": ["role", "content"],
                            "additionalProperties": false,
                            "properties": {
                                "role": {"enum": ["system","user","assistant"]},
                                "content": {"type": "string", "maxLength": 100000}
                            }
                        }
                    },
                    "model": {"type": "string", "minLength": 1, "maxLength": 256}
                }
            }),
            mutation_class: Some(MutationClass::ExternalEffect),
            required_capability: Some("model.call".to_string()),
        }, Contract {
            op: "npc_line".to_string(),
            description: "FGGM validated NPC line: model output is untrusted; only validated {line,topic,confidence} or deterministic authored fallback reaches caller; raw violations quarantined as hashes in receipt".to_string(),
            input_schema: serde_json::json!({
                "type": "object", "required": ["npc_id", "topic"], "additionalProperties": false,
                "properties": {
                    "npc_id": {"type": "string", "minLength": 1, "maxLength": 256},
                    "topic": {"type": "string", "minLength": 1, "maxLength": 256},
                    "context": {"type": "string", "maxLength": 100000},
                    "context_hash": {"type": "string", "minLength": 1, "maxLength": 256},
                    "allowed_topics": {"type": "array", "minItems": 1, "maxItems": 64,
                        "items": {"type": "string", "minLength": 1, "maxLength": 256}},
                    "max_chars": {"type": "integer", "minimum": 1, "maximum": 500},
                    "k": {"type": "integer", "minimum": 0, "maximum": 5},
                    "deadline_ms": {"type": "integer", "minimum": 1, "maximum": 30000},
                    "model": {"type": "string", "minLength": 1, "maxLength": 256}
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
    // Wave14 race fix: None = read MODEL_API_URL per call (production,
    // unchanged). Some(base) pins the endpoint per instance so tests never
    // mutate process-global env. The old ENV_LOCK serialized the env
    // mutators, yet the live npc_line test still flaked (~1-3% of runs,
    // reproduced 2/200 + 1/62): every mutator held the lock, so the
    // remaining race was the stub server's single read() dropping the
    // socket with unread request bytes (RST -> model_error -> fallback),
    // and the panic then poisoned ENV_LOCK for the stub tests. Removing
    // both the global and the partial read removes both races.
    base_url_override: Option<Option<String>>,
}

pub fn organelle() -> Arc<dyn Organelle> {
    Arc::new(ModelCall {
        manifest: manifest(),
        limiter: validated::NpcLimiter::new(
            validated::DEFAULT_RATE_LIMIT,
            validated::DEFAULT_RATE_WINDOW_MS,
        ),
        base_url_override: None,
    })
}

#[cfg(test)]
fn organelle_with_base(base: Option<String>) -> Arc<dyn Organelle> {
    Arc::new(ModelCall {
        manifest: manifest(),
        limiter: validated::NpcLimiter::new(
            validated::DEFAULT_RATE_LIMIT,
            validated::DEFAULT_RATE_WINDOW_MS,
        ),
        base_url_override: Some(base),
    })
}

// Wave90: direct handle enforces the contract itself — mistyped or
// unknown fields were silently defaulted/dropped/clamped.
fn is_invisible_format(c: char) -> bool {
    // Wave124 extended set: variation selectors, tag chars, fillers.
    matches!(c, '\u{00ad}' | '\u{034f}' | '\u{061c}' | '\u{115f}' | '\u{1160}'
        | '\u{17b4}' | '\u{17b5}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
        | '\u{2028}' | '\u{2029}' | '\u{202a}'..='\u{202e}'
        | '\u{2060}'..='\u{206f}' | '\u{2800}' | '\u{3164}'
        | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}' | '\u{e0001}'
        | '\u{e0020}'..='\u{e007f}' | '\u{e0100}'..='\u{e01ef}')
}
fn bounded(s: &str) -> String {
    let mut out: String = s
        .chars()
        .take(64)
        .map(|c| {
            if c.is_control() || is_invisible_format(c) {
                '?'
            } else {
                c
            }
        })
        .collect();
    if s.chars().count() > 64 {
        out.push('\u{2026}');
    }
    out
}
/// Wave124: caller input errors are `rejected`, not `failed`.
fn rejected(m: impl Into<String>) -> OrganelleError {
    OrganelleError::new("rejected", m)
}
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
fn canonical(s: &str, max: usize) -> bool {
    !s.is_empty()
        && s.trim() == s
        && s.chars().count() <= max
        && !s.chars().any(|c| c.is_control() || is_invisible_format(c))
}
fn check_fields(input: &Value, allowed: &[&str]) -> Result<(), OrganelleError> {
    let obj = input
        .as_object()
        .ok_or_else(|| rejected(format!("input must be an object, got {}", shape(input))))?;
    for k in obj.keys() {
        if !allowed.contains(&k.as_str()) {
            return Err(rejected(format!("unknown field {:?}", bounded(k))));
        }
    }
    Ok(())
}
fn opt_canonical(input: &Value, key: &str, max: usize) -> Result<Option<String>, OrganelleError> {
    match input.get(key) {
        None => Ok(None),
        Some(v) => {
            let s = v
                .as_str()
                .ok_or_else(|| rejected(format!("{key} must be a string, got {}", shape(v))))?;
            if !canonical(s, max) {
                return Err(rejected(format!("{key} must be canonical, <={max} chars")));
            }
            Ok(Some(s.to_string()))
        }
    }
}
fn opt_int(input: &Value, key: &str, lo: u64, hi: u64) -> Result<Option<u64>, OrganelleError> {
    match input.get(key) {
        None => Ok(None),
        Some(v) => {
            // Wave124: JSON-schema integer accepts integral floats.
            let n = v
                .as_u64()
                .or_else(|| {
                    v.as_f64()
                        .filter(|f| f.is_finite() && f.fract() == 0.0 && *f >= 0.0)
                        .map(|f| f as u64)
                })
                .ok_or_else(|| rejected(format!("{key} must be an integer, got {}", shape(v))))?;
            if n < lo || n > hi {
                return Err(rejected(format!("{key} must be {lo}..={hi}")));
            }
            Ok(Some(n))
        }
    }
}

fn provider_label(base: &str) -> String {
    match base.split_once("://") {
        Some((scheme, rest)) => {
            let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
            let authority = authority.rsplit('@').next().unwrap_or(authority);
            format!("{scheme}://{authority}")
        }
        None => "provider".to_string(),
    }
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
    fn base_url(&self) -> Option<String> {
        match &self.base_url_override {
            Some(pinned) => pinned.clone(),
            None => std::env::var("MODEL_API_URL")
                .ok()
                .filter(|b| !b.trim().is_empty()),
        }
    }

    fn npc_line(&self, host: &dyn HostRef, input: &Value) -> Result<Value, OrganelleError> {
        check_fields(
            input,
            &[
                "npc_id",
                "topic",
                "context",
                "context_hash",
                "allowed_topics",
                "max_chars",
                "k",
                "deadline_ms",
                "model",
            ],
        )?;
        let npc_id = opt_canonical(input, "npc_id", 256)?
            .ok_or_else(|| rejected("npc_id missing (required)"))?;
        let topic = opt_canonical(input, "topic", 256)?
            .ok_or_else(|| rejected("topic missing (required)"))?;
        let context = match input.get("context") {
            None => String::new(),
            Some(v) => {
                let s = v.as_str().ok_or_else(|| {
                    rejected(format!("context must be a string, got {}", shape(v)))
                })?;
                if s.chars().count() > 100_000 {
                    return Err(rejected("context exceeds 100000 chars"));
                }
                s.to_string()
            }
        };
        let context_hash =
            opt_canonical(input, "context_hash", 256)?.unwrap_or_else(|| context.clone());
        let allowed: Vec<String> = match input.get("allowed_topics") {
            None => vec!["greeting".into(), "rumour".into(), "farewell".into()],
            Some(v) => {
                let arr = v.as_array().ok_or_else(|| {
                    rejected(format!("allowed_topics must be an array, got {}", shape(v)))
                })?;
                if arr.is_empty() || arr.len() > 64 {
                    return Err(rejected("allowed_topics must be 1..=64 entries"));
                }
                let mut out: Vec<String> = Vec::new();
                for item in arr {
                    let t = item.as_str().filter(|t| canonical(t, 256)).ok_or_else(|| {
                        rejected("allowed_topics entries must be canonical strings")
                    })?;
                    if out.iter().any(|x| x == t) {
                        return Err(rejected("allowed_topics entries must be unique"));
                    }
                    out.push(t.to_string());
                }
                out
            }
        };
        if !allowed.iter().any(|t| t == &topic) {
            return Err(rejected("topic must be in allowed_topics"));
        }
        let max_chars = opt_int(input, "max_chars", 1, 500)?
            .unwrap_or(validated::DEFAULT_MAX_CHARS as u64) as usize;
        let k = opt_int(input, "k", 0, 5)?.unwrap_or(validated::DEFAULT_K as u64) as u32;
        let deadline_ms =
            opt_int(input, "deadline_ms", 1, 30_000)?.unwrap_or(validated::DEFAULT_DEADLINE_MS);
        let model = opt_canonical(input, "model", 256)?.unwrap_or_else(|| "stub".into());
        let npc_id = npc_id.as_str();
        let topic = topic.as_str();
        let context = context.as_str();
        let base = self.base_url();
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
            return Err(OrganelleError::not_found(format!(
                "unknown op {}",
                bounded(op)
            )));
        }
        check_fields(&input, &["messages", "model"])?;
        let messages = match input.get("messages") {
            None => return Err(rejected("messages missing (required)")),
            Some(v) => v
                .as_array()
                .filter(|a| !a.is_empty() && a.len() <= 128)
                .ok_or_else(|| {
                    rejected(format!(
                        "messages must be an array of 1..=128, got {}",
                        shape(v)
                    ))
                })?,
        };
        let mut total_chars = 0usize;
        for m in messages {
            check_fields(m, &["role", "content"])?;
            match m.get("role") {
                None => return Err(rejected("message role missing (required)")),
                Some(v) => match v.as_str() {
                    Some("system" | "user" | "assistant") => {}
                    _ => {
                        return Err(rejected(format!(
                            "message role must be system|user|assistant, got {}",
                            shape(v)
                        )))
                    }
                },
            }
            let content = match m.get("content") {
                None => return Err(rejected("message content missing (required)")),
                Some(v) => v.as_str().ok_or_else(|| {
                    rejected(format!(
                        "message content must be a string, got {}",
                        shape(v)
                    ))
                })?,
            };
            total_chars += content.chars().count();
            if content.chars().count() > 100_000 || total_chars > 1_000_000 {
                return Err(rejected("message content too large"));
            }
        }
        let messages = &input["messages"];
        let model = opt_canonical(&input, "model", 256)?.unwrap_or_else(|| "stub".into());

        match self.base_url() {
            Some(base) => {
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
                        // Wave124: a 200 with no content is a provider
                        // failure, not an empty reply; the base URL is
                        // echoed only as scheme://authority (userinfo,
                        // query and fragment may carry secrets).
                        let reply = v["choices"][0]["message"]["content"]
                            .as_str()
                            .filter(|s| !s.is_empty())
                            .ok_or_else(|| OrganelleError::failed("provider returned no content"))?
                            .to_string();
                        Ok(serde_json::json!({
                            "reply": reply, "model": model,
                            "provider": provider_label(&base), "stub": false,
                        }))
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

    // Wave14: no test mutates process-global MODEL_API_URL and no ENV_LOCK
    // exists to poison. Each test pins its endpoint per instance via
    // organelle_with_base, so tests are parallel-safe by construction.

    fn chat(messages: Value) -> Value {
        let h = Host::new();
        h.register(organelle_with_base(None)).unwrap();
        let ctx = CallContext::new("test", vec!["model.call".to_string()]);
        h.call(
            &ctx,
            "mc",
            "chat",
            serde_json::json!({"messages": messages}),
        )
        .unwrap()
        .output
    }

    /// Stub provider serving one body per connection, in order. Reads the
    /// full request (headers + Content-Length body) before responding and
    /// half-closes cleanly: the old single read() could drop the socket
    /// with unread request bytes, RST-ing the client into model_error.
    fn serve(bodies: Vec<&'static [u8]>) -> (u16, std::thread::JoinHandle<()>) {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = std::thread::spawn(move || {
            for body in bodies {
                let (mut stream, _) = listener.accept().unwrap();
                let mut req = Vec::new();
                let mut buf = [0u8; 4096];
                let header_end = loop {
                    let n = stream.read(&mut buf).unwrap();
                    assert!(n > 0, "client closed before full request");
                    req.extend_from_slice(&buf[..n]);
                    if let Some(pos) = req.windows(4).position(|w| w == b"\r\n\r\n") {
                        break pos + 4;
                    }
                };
                let headers = String::from_utf8_lossy(&req[..header_end]).to_lowercase();
                let content_length: usize = headers
                    .lines()
                    .find_map(|l| l.strip_prefix("content-length:"))
                    .map(|v| v.trim().parse().unwrap())
                    .unwrap_or(0);
                while req.len() < header_end + content_length {
                    let n = stream.read(&mut buf).unwrap();
                    assert!(n > 0, "client closed before full body");
                    req.extend_from_slice(&buf[..n]);
                }
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                stream.write_all(resp.as_bytes()).unwrap();
                stream.write_all(body).unwrap();
                stream.shutdown(std::net::Shutdown::Write).unwrap();
            }
        });
        (port, handle)
    }

    fn live_host(port: u16) -> Arc<Host> {
        let h = Host::new();
        // P1 lane 3: the live provider path needs the endpoint allowlisted.
        h.set_egress_policy(organelle_host::EgressPolicy::allowlist(&["127.0.0.1"]).unwrap());
        h.register(organelle_with_base(Some(format!(
            "http://127.0.0.1:{port}"
        ))))
        .unwrap();
        h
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
        let (port, server) = serve(vec![
            br#"{"choices":[{"message":{"content":"live-reply"}}]}"#,
        ]);
        let h = live_host(port);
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
        server.join().unwrap();
        assert_eq!(out["stub"], serde_json::json!(false));
        assert_eq!(out["reply"], serde_json::json!("live-reply"));
    }

    #[test]
    fn without_capability_denied() {
        let h = Host::new();
        h.register(organelle_with_base(None)).unwrap();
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
        let h = Host::new();
        h.register(organelle_with_base(None)).unwrap();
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
        // attempt 1: banned URL line; attempt 2: valid. Retry feedback generic.
        let (port, server) = serve(vec![
            br#"{"choices":[{"message":{"content":"{\"line\":\"see https://evil.example\",\"topic\":\"rumour\",\"confidence\":0.9}"}}]}"#,
            br#"{"choices":[{"message":{"content":"{\"line\":\"Ferry is late again.\",\"topic\":\"rumour\",\"confidence\":0.7}"}}]}"#,
        ]);
        let h = live_host(port);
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
        server.join().unwrap();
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

    #[test]
    fn wave124_live_provider_echo_redacted_and_empty_reply_refused() {
        // Base URL carrying a secret path segment must not be echoed whole.
        let (port, server) = serve(vec![
            br#"{"choices":[{"message":{"content":"live-reply"}}]}"#,
            br#"{"choices":[]}"#,
        ]);
        let h = Host::new();
        h.set_egress_policy(organelle_host::EgressPolicy::allowlist(&["127.0.0.1"]).unwrap());
        h.register(organelle_with_base(Some(format!(
            "http://127.0.0.1:{port}/SECRET124"
        ))))
        .unwrap();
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
        assert!(
            !out.to_string().contains("SECRET124"),
            "provider echo leaked base-url secret: {out}"
        );
        assert_eq!(
            out["provider"],
            serde_json::json!(format!("http://127.0.0.1:{port}"))
        );
        // A 200 with no choices/content is not an empty reply.
        let r = h.call(
            &ctx,
            "mc",
            "chat",
            serde_json::json!({"messages": [{"role": "user", "content": "hi"}], "model": "t"}),
        );
        server.join().unwrap();
        assert!(r.is_err(), "empty provider reply must not be Ok");
    }
}
