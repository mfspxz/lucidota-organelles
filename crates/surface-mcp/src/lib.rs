//! org-005 — MCP surface generator.
//!
//! Generates MCP tool definitions from organelle manifests (one tool per
//! `codon.op`) and serves them over JSON-RPC 2.0 on stdio. The generator is
//! data-driven: `generate_tools(&host)` reflects whatever is registered.
//!
//! GO-50 Phase 1, family F4 — typed projection: `generate_tools_typed`
//! / `dispatch_typed` / `serve_stdio_typed` generate the same surface
//! from the universal dispatcher instead of the host registry. Single
//! source: [`organelle_typed::TypedDispatcher::typed_manifests`].
//! A typed organelle registered once via `register_typed` appears in
//! `tools/list` here with its ontology terms and typed output type in
//! the description, and `tools/call` routes through the dispatcher's
//! staged pipeline (ontology re-resolution, oracle/govern stages,
//! truth + provenance in the result) instead of calling the host
//! directly.

use organelle_host::Host;
use organelle_manifest::painprev;
use organelle_typed::{InvocationEnvelope, TypedDispatcher};
use serde_json::Value;
use std::io::{BufRead, Write};
use std::sync::Arc;

/// One generated MCP tool: `{organelle-name}.{op}`.
#[derive(Debug, Clone)]
pub struct McpTool {
    pub name: String,
    pub description: String,
    pub input_schema: Value,
    pub codon: String,
    pub op: String,
    /// Capability a grant must carry for this tool to be discoverable
    /// (row 11 scoped discovery) and callable. `None` = no capability
    /// required; still only listed to a verified grant holder.
    pub required_capability: Option<String>,
    /// `_meta` projection for this tool in `tools/list`: always the
    /// manifest-derived identity/requirements/behavior facts
    /// ([`manifest_meta`], rows 292/295), overlaid with verified C3
    /// annotations when generated via [`generate_tools_annotated`].
    pub meta: Option<Value>,
}

/// The `tools/list` wire shape for one tool: the base definition,
/// plus `_meta` when C3 annotations are attached.
fn tool_json(t: &McpTool) -> Value {
    let mut m = serde_json::Map::new();
    m.insert("name".to_string(), Value::String(t.name.clone()));
    m.insert(
        "description".to_string(),
        Value::String(t.description.clone()),
    );
    m.insert("inputSchema".to_string(), t.input_schema.clone());
    if let Some(meta) = &t.meta {
        m.insert("_meta".to_string(), meta.clone());
    }
    Value::Object(m)
}

/// The wire schema gains the envelope fields the server needs.
///
/// P0: authority is unforgeable at this boundary. The envelope carries
/// ONLY a host-issued `grant` (plus an optional `caller` identity
/// claim, which is bound to the grant's subject). There is no
/// `capabilities` field: caller-supplied capability claims are never
/// honored. Shared by the untyped and typed generators so both
/// surfaces advertise exactly the same envelope.
fn with_envelope_fields(schema: &Value) -> Value {
    let mut schema = schema.clone();
    if let Some(obj) = schema.as_object_mut() {
        let props = obj
            .entry("properties")
            .or_insert_with(|| Value::Object(serde_json::Map::new()));
        if let Some(p) = props.as_object_mut() {
            p.entry("grant")
                .or_insert(serde_json::json!({"type": "string"}));
            p.entry("caller")
                .or_insert(serde_json::json!({"type": "string"}));
        }
    }
    schema
}

/// Manifest-derived `_meta` for one tool (nim296 rows 292/295,
/// night lane L): versioned tool identity (name@version + derived
/// digest, row 295) and the requirements/behavior facts the
/// registered manifest itself declares (row 292) — required
/// capability as the authorization requirement, read-only from the
/// effective mutation class, declared transports, receipt policy.
/// Only manifest facts are projected: secrets/metadata requirements
/// are NOT asserted empty here (unknown is not empty); those arrive
/// only through verified C3 annotations
/// ([`generate_tools_annotated`]), which overlay this base.
fn manifest_meta(m: &organelle_manifest::OrganelleManifest, op: &str) -> Value {
    let id = m.tool_identity();
    let (mutation_class, required_capability) = m.authority_for(op);
    let authorization = match required_capability {
        Some(cap) => serde_json::json!({
            "provider_id": "organelle-host",
            "provider_type": "capability-grant",
            "oauth2_scopes": [cap],
        }),
        None => Value::Null,
    };
    serde_json::json!({
        "identity": {
            "fqn": id.fqn,
            "name": id.name,
            "version": id.version,
            "digest": id.digest,
            "codon": m.codon,
            "op": op,
        },
        "requirements": { "authorization": authorization },
        "behavior": {
            "read_only": mutation_class == organelle_manifest::MutationClass::ReadOnly,
            "mutation_class": mutation_class,
        },
        "transports": m.transports.iter().map(|t| t.as_str()).collect::<Vec<_>>(),
        "receipt_policy": {
            "content_addressed": m.receipt_policy.content_addressed,
            "algorithm": m.receipt_policy.algorithm,
            "chain": m.receipt_policy.chain,
        },
    })
}

/// Generate the tool list from currently registered (routed) manifests.
pub fn generate_tools(host: &Host) -> Vec<McpTool> {
    let mut tools = Vec::new();
    for m in host.list_manifests() {
        // Never advertise what the host will always deny: an
        // organelle that does not declare the MCP transport (e.g.
        // wp, native+unix only) must not appear in tools/list.
        if !m.transports.contains(&organelle_manifest::Transport::Mcp) {
            continue;
        }
        for c in &m.contracts {
            tools.push(McpTool {
                name: format!("{}.{}", m.name, c.op),
                description: format!("{} — {}", m.description, c.description),
                input_schema: with_envelope_fields(&c.input_schema),
                codon: m.codon.clone(),
                op: c.op.clone(),
                required_capability: m.authority_for(&c.op).1.map(|s| s.to_string()),
                meta: Some(manifest_meta(&m, &c.op)),
            });
        }
    }
    tools.sort_by(|a, b| a.name.cmp(&b.name));
    tools
}

/// Generate the tool list with C3 annotations surfaced (Sun Eater
/// Arcade C3): like [`generate_tools`], then each annotation set
/// whose identity binding verifies against a registered manifest
/// (C6) *and* which validates against it
/// (`organelle_manifest::validate_annotations`) contributes its
/// per-op requirements/behavior projection as the tool's `_meta`.
/// An annotation set that fails either check is not surfaced at
/// all — unverified annotations are never advertised.
pub fn generate_tools_annotated(
    host: &Host,
    annotations: &[organelle_manifest::ManifestAnnotations],
) -> Vec<McpTool> {
    let mut tools = generate_tools(host);
    for m in host.list_manifests() {
        for ann in annotations {
            if m.verify_identity_pin(&ann.identity).is_err() {
                continue;
            }
            if !organelle_manifest::validate_annotations(&m, ann).is_empty() {
                continue;
            }
            for t in tools.iter_mut().filter(|t| t.codon == m.codon) {
                if let Some(meta) = ann.tool_meta(&t.op) {
                    // Overlay verified annotation keys on the
                    // manifest-derived base; identity survives.
                    match (&mut t.meta, meta) {
                        (Some(Value::Object(base)), Value::Object(overlay)) => {
                            for (k, v) in overlay {
                                base.insert(k, v);
                            }
                        }
                        (slot, meta) => *slot = Some(meta),
                    }
                }
            }
        }
    }
    tools
}

/// Generate the tool list from the typed dispatcher's registry —
/// the typed projection. Single source: `dispatcher.typed_manifests()`
/// (V1 manifests + typed contracts + schemas, sorted by codon). One
/// tool per typed `codon.op`, exactly as the untyped generator, plus
/// the typed facts in the description: the GO ontology terms and the
/// typed output type. The input schema is the contract's schema with
/// the same grant/caller envelope fields as the untyped surface.
pub fn generate_tools_typed(dispatcher: &TypedDispatcher) -> Vec<McpTool> {
    let mut tools = Vec::new();
    for m in dispatcher.typed_manifests() {
        for c in &m.base.contracts {
            let typed = m.typed_contract(&c.op);
            let mut description = format!("{} — {}", m.base.description, c.description);
            description.push_str(&format!(" [GO: {}]", m.ontology.go.join(", ")));
            if let Some(t) = typed {
                description.push_str(&format!(" [output: {}]", t.output_type));
            }
            let mut schema = with_envelope_fields(&c.input_schema);
            // F6-H5: the dispatcher rejects an empty caller at stage 1,
            // before grant verification, so a grant-only typed call can
            // never succeed — advertise `caller` as required on the
            // typed surface. The untyped surface genuinely allows
            // grant-only calls (caller from the grant subject), so only
            // the typed generator adds it.
            if let Some(obj) = schema.as_object_mut() {
                let req = obj
                    .entry("required")
                    .or_insert_with(|| Value::Array(Vec::new()));
                if let Some(arr) = req.as_array_mut() {
                    if !arr.iter().any(|r| r == "caller") {
                        arr.push(Value::String("caller".to_string()));
                    }
                }
            }
            tools.push(McpTool {
                name: format!("{}.{}", m.base.name, c.op),
                description,
                input_schema: schema,
                codon: m.base.codon.clone(),
                op: c.op.clone(),
                required_capability: m.base.authority_for(&c.op).1.map(|s| s.to_string()),
                meta: Some(manifest_meta(&m.base, &c.op)),
            });
        }
    }
    tools.sort_by(|a, b| a.name.cmp(&b.name));
    tools
}

fn rpc_result(id: &Value, result: Value) -> Value {
    serde_json::json!({"jsonrpc": "2.0", "id": id, "result": result})
}

fn rpc_error(id: &Value, code: i64, message: String) -> Value {
    serde_json::json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

/// §7 AM-12 — this surface's declared forwarding contract. An MCP
/// `tools/call` argument object carries two kinds of keys: the
/// envelope keys this surface itself consumes (`grant` — the only
/// source of authority; `caller` — an identity claim bound to the
/// grant; `capabilities` — caller-supplied claims, never honoured)
/// and the tool's actual arguments. Forwarding strips exactly the
/// envelope keys. Until now nothing verified that the strip stayed
/// within that contract: a supplied argument whose name collides
/// with an envelope key — a tool whose contract genuinely declares
/// a `caller` data field, say — was silently dropped by this layer
/// and the call executed without it (the taxonomy's
/// argument-present-at-the-top, absent-at-the-invocation failure).
const ENVELOPE_KEYS: [&str; 3] = ["grant", "caller", "capabilities"];

/// Forward a `tools/call` argument object toward the host: strip
/// the envelope keys, then verify argument preservation with the
/// canonical AM-12 guard (`painprev::check_arg_preservation`) —
/// the declared argument set diffed against the set that will
/// actually reach the invocation. A drop is legitimate only when
/// it is one of the declared envelope keys AND that key is not a
/// genuine property of the target contract's own input schema
/// (checked against the raw contract schema, before
/// `with_envelope_fields` augmentation). Any other drop — an
/// envelope-named tool argument, or a future forwarding change
/// that removes more than the contract — is refused here, naming
/// the field, and the call never reaches the host. The host's own
/// forwarding from this point is the identity (`input.clone()` at
/// `invoke_resolved`), so this diff is the end-to-end diff for the
/// MCP chain.
fn forward_arguments(
    raw_schema: Option<&Value>,
    args: &Value,
) -> Result<Value, Vec<painprev::GuardViolation>> {
    let mut forwarded = args.clone();
    if let Some(obj) = forwarded.as_object_mut() {
        for k in ENVELOPE_KEYS {
            obj.remove(k);
        }
    }
    let genuine: Vec<&str> = ENVELOPE_KEYS
        .iter()
        .copied()
        .filter(|k| {
            raw_schema
                .and_then(|s| s.get("properties"))
                .and_then(|p| p.get(*k))
                .is_some()
        })
        .collect();
    let violations: Vec<painprev::GuardViolation> =
        match painprev::check_arg_preservation(args, &forwarded) {
            Ok(()) => Vec::new(),
            Err(vs) => vs
                .into_iter()
                .filter(|v| {
                    let name = v.field.strip_prefix("$.").unwrap_or(&v.field);
                    !ENVELOPE_KEYS.contains(&name) || genuine.contains(&name)
                })
                .collect(),
        };
    if violations.is_empty() {
        Ok(forwarded)
    } else {
        Err(violations)
    }
}

/// Row 11 — scoped discovery. `tools/list` is grant-filtered: the
/// caller presents its host-issued grant as `params.grant`; the host
/// verifies it (signature, expiry, replay) and only tools whose
/// `required_capability` is conferred by that grant (or which require
/// none) are projected — name, schema and `_meta` alike. A missing,
/// forged or expired grant is an error, never the full registry:
/// unauthenticated enumeration of the surface is the defect this
/// closes. Caller-supplied `capabilities`/`caller` params are ignored;
/// scope comes from the verified grant alone. An audience-scoped
/// grant additionally sees only its own codon. Note: verifying a
/// single-use grant here consumes it (host replay semantics) —
/// discovery grants should be ordinary grants.
fn scoped_tools_list(host: &Host, tools: &[McpTool], params: &Value) -> Result<Value, String> {
    let grant = params
        .get("grant")
        .and_then(|g| g.as_str())
        .filter(|g| !g.is_empty())
        .ok_or_else(|| "tools/list requires a valid grant".to_string())?;
    let verified = host
        .verify_grant(grant)
        .map_err(|e| format!("tools/list grant refused: {e}"))?;
    let visible: Vec<Value> = tools
        .iter()
        .filter(|t| match &verified.audience {
            Some(codon) => &t.codon == codon,
            None => true,
        })
        .filter(|t| match &t.required_capability {
            None => true,
            Some(cap) => verified.capabilities.iter().any(|c| c == cap),
        })
        .map(tool_json)
        .collect();
    Ok(serde_json::json!({ "tools": visible }))
}

/// Resolve a `tools/call` name that is absent from the advertised tool
/// list because its organelle does not declare the MCP transport
/// (`generate_tools` never advertises it). The call still reaches the
/// host so the refusal is the host's receipted "not declared" denial —
/// identical verdict/reason/receipt shape to the unix and REST
/// surfaces, which address codons directly (hostile-matrix
/// equivalence). This path can never execute: the host checks the
/// declared transports before capability or invocation. A name with
/// no registered manifest (e.g. Zone B `ts` in a client build, not
/// registered at all) stays an unknown-tool protocol error.
fn unadvertised_non_mcp(host: &Host, name: &str) -> Option<(String, String)> {
    host.list_manifests()
        .into_iter()
        .filter(|m| !m.transports.contains(&organelle_manifest::Transport::Mcp))
        .find_map(|m| {
            m.contracts
                .iter()
                .find(|c| format!("{}.{}", m.name, c.op) == name)
                .map(|c| (m.codon.clone(), c.op.clone()))
        })
}

/// Dispatch one JSON-RPC message against the host. Returns `None` for
/// notifications (no `id`) — the caller sends no response. Pure w.r.t. the
/// wire: `serve_stdio` is just this function over stdin/stdout, and the
/// equivalence harness calls it directly in-process.
pub fn dispatch(host: &Host, tools: &[McpTool], msg: &Value) -> Option<Value> {
    let id = msg.get("id")?.clone();
    let method = msg.get("method").and_then(|m| m.as_str()).unwrap_or("");
    let params = msg.get("params").cloned().unwrap_or(Value::Null);
    let out = match method {
        "initialize" => rpc_result(
            &id,
            serde_json::json!({
                "protocolVersion": "2024-11-05",
                "capabilities": {"tools": {}},
                "serverInfo": {"name": "parkwreck-organelle-host", "version": "1.0.0"},
            }),
        ),
        "tools/list" => match scoped_tools_list(host, tools, &params) {
            Ok(result) => rpc_result(&id, result),
            Err(e) => rpc_error(&id, -32001, e),
        },
        "tools/call" => {
            let name = params.get("name").and_then(|n| n.as_str()).unwrap_or("");
            let args = params
                .get("arguments")
                .cloned()
                .unwrap_or(Value::Object(serde_json::Map::new()));
            let resolved = tools
                .iter()
                .find(|t| t.name == name)
                .map(|t| (t.codon.clone(), t.op.clone()))
                .or_else(|| unadvertised_non_mcp(host, name));
            match resolved {
                None => rpc_error(&id, -32602, format!("unknown tool {name}")),
                Some((codon, op)) => {
                    // P0: authenticate at the transport boundary. The grant
                    // is the only source of authority; any caller-supplied
                    // `capabilities` in the arguments are ignored (stripped
                    // like the rest of the envelope before schema dispatch).
                    let grant = args
                        .get("grant")
                        .and_then(|g| g.as_str())
                        .unwrap_or("")
                        .to_string();
                    let caller_claim = args
                        .get("caller")
                        .and_then(|c| c.as_str())
                        .map(|s| s.to_string());
                    // §7 AM-12: forward through the instrumented
                    // forwarding path — the envelope strip is checked
                    // against the declared forwarding contract before
                    // the call reaches the host.
                    let raw_schema = host
                        .list_manifests()
                        .iter()
                        .find(|m| m.codon == codon)
                        .and_then(|m| m.contract(&op))
                        .map(|c| c.input_schema.clone());
                    let input = match forward_arguments(raw_schema.as_ref(), &args) {
                        Ok(v) => v,
                        Err(vs) => {
                            return Some(rpc_error(
                                &id,
                                -32602,
                                format!(
                                    "arguments refused at forwarding: {}",
                                    vs.iter()
                                        .map(|v| v.describe())
                                        .collect::<Vec<_>>()
                                        .join("; ")
                                ),
                            ));
                        }
                    };
                    let mut response = match host.call_with_grant(
                        &grant,
                        caller_claim.as_deref(),
                        organelle_manifest::Transport::Mcp,
                        &codon,
                        &op,
                        input,
                    ) {
                        // P1: the receipt id rides with the invocation
                        // result — the exact receipt this call emitted.
                        Ok(ok) => rpc_result(
                            &id,
                            serde_json::json!({
                                "content": [{"type": "text", "text": organelle_manifest::canonical_json(&ok.output)}],
                                "isError": false,
                                "receipt": ok.receipt_id,
                            }),
                        ),
                        Err(e) => rpc_result(
                            &id,
                            serde_json::json!({
                                "content": [{"type": "text", "text": format!("{:?}: {}", e.verdict, e.reason)}],
                                "isError": true,
                                // F6-H2: the denial's receipt id rides
                                // with the error, like the REST and unix
                                // surfaces — a refusal without a receipt
                                // is a bug.
                                "receipt": e.receipt_id,
                            }),
                        ),
                    };
                    if let Some(id) = response["result"]["receipt"].as_str() {
                        if let Some(chat) = host.chat_for_response(&op, id) {
                            response["result"]["_meta"] =
                                serde_json::json!({"cc.cutecity/chat":chat});
                        }
                    }
                    response
                }
            }
        }
        "ping" => rpc_result(&id, serde_json::json!({})),
        _ => rpc_error(&id, -32601, format!("method not found: {method}")),
    };
    Some(out)
}

/// Dispatch one JSON-RPC message against the typed dispatcher.
/// Mirrors [`dispatch`] exactly (initialize / tools/list / tools/call
/// / ping, notifications silent, unknown methods -32601), except
/// `tools/call` routes through the dispatcher's staged pipeline
/// instead of the host directly — so ontology re-resolution, the
/// oracle/govern stages, and truth + provenance all run on the MCP
/// path. A successful call returns the output text plus the receipt
/// id AND the typed truth + provenance as separate result fields.
/// The grant is always passed through (even empty, so a missing grant
/// is denied by the host's grant verification, never default-allowed
/// onto the native path).
pub fn dispatch_typed(
    dispatcher: &TypedDispatcher,
    tools: &[McpTool],
    msg: &Value,
) -> Option<Value> {
    let id = msg.get("id")?.clone();
    let method = msg.get("method").and_then(|m| m.as_str()).unwrap_or("");
    let params = msg.get("params").cloned().unwrap_or(Value::Null);
    let out = match method {
        "initialize" => rpc_result(
            &id,
            serde_json::json!({
                "protocolVersion": "2024-11-05",
                "capabilities": {"tools": {}},
                "serverInfo": {"name": "parkwreck-organelle-host", "version": "1.0.0"},
            }),
        ),
        "tools/list" => match scoped_tools_list(dispatcher.host(), tools, &params) {
            Ok(result) => rpc_result(&id, result),
            Err(e) => rpc_error(&id, -32001, e),
        },
        "tools/call" => {
            let name = params.get("name").and_then(|n| n.as_str()).unwrap_or("");
            let args = params
                .get("arguments")
                .cloned()
                .unwrap_or(Value::Object(serde_json::Map::new()));
            match tools.iter().find(|t| t.name == name) {
                None => rpc_error(&id, -32602, format!("unknown tool {name}")),
                Some(tool) => {
                    let grant = args
                        .get("grant")
                        .and_then(|g| g.as_str())
                        .unwrap_or("")
                        .to_string();
                    let caller = args
                        .get("caller")
                        .and_then(|c| c.as_str())
                        .unwrap_or("")
                        .to_string();
                    // §7 AM-12: same instrumented forwarding as the
                    // untyped path — the typed pipeline receives only
                    // arguments whose preservation is verified.
                    let raw_schema = dispatcher
                        .typed_manifests()
                        .iter()
                        .find(|m| m.base.codon == tool.codon)
                        .and_then(|m| m.base.contract(&tool.op))
                        .map(|c| c.input_schema.clone());
                    let input = match forward_arguments(raw_schema.as_ref(), &args) {
                        Ok(v) => v,
                        Err(vs) => {
                            return Some(rpc_error(
                                &id,
                                -32602,
                                format!(
                                    "arguments refused at forwarding: {}",
                                    vs.iter()
                                        .map(|v| v.describe())
                                        .collect::<Vec<_>>()
                                        .join("; ")
                                ),
                            ));
                        }
                    };
                    let envelope = InvocationEnvelope {
                        caller,
                        codon: tool.codon.clone(),
                        op: tool.op.clone(),
                        input,
                        trace_id: None,
                        capabilities: Vec::new(),
                        transport: organelle_manifest::Transport::Mcp,
                        grant: Some(grant),
                    };
                    match dispatcher.dispatch(envelope) {
                        Ok(ok) => rpc_result(
                            &id,
                            serde_json::json!({
                                "content": [{"type": "text", "text": organelle_manifest::canonical_json(&ok.output)}],
                                "isError": false,
                                "receipt": ok.receipt_id,
                                "truth": ok.truth,
                                "provenance": ok.provenance,
                            }),
                        ),
                        Err(e) => rpc_result(
                            &id,
                            serde_json::json!({
                                "content": [{"type": "text", "text": format!("{}: {}", e.verdict(), e)}],
                                "isError": true,
                                // F6-H2: the denial's receipt id rides
                                // with the error, like the REST and unix
                                // surfaces (empty for pre-host refusals,
                                // which emit no receipt).
                                "receipt": e.receipt_id(),
                            }),
                        ),
                    }
                }
            }
        }
        "ping" => rpc_result(&id, serde_json::json!({})),
        _ => rpc_error(&id, -32601, format!("method not found: {method}")),
    };
    Some(out)
}

/// Serve JSON-RPC 2.0 over stdin/stdout (line-delimited). Handles
/// `initialize`, `tools/list`, `tools/call`, `ping`. Notifications (no id)
/// are acknowledged silently. Unknown methods -> -32601.
pub fn serve_stdio(host: Arc<Host>) -> std::io::Result<()> {
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    let tools = generate_tools(&host);
    for line in stdin.lock().lines() {
        let line = line?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let msg: Value = match serde_json::from_str(trimmed) {
            Ok(v) => v,
            Err(e) => {
                let out = rpc_error(&Value::Null, -32700, format!("parse error: {e}"));
                writeln!(stdout, "{}", serde_json::to_string(&out).unwrap())?;
                stdout.flush()?;
                continue;
            }
        };
        if let Some(out) = dispatch(&host, &tools, &msg) {
            writeln!(stdout, "{}", serde_json::to_string(&out).unwrap())?;
            stdout.flush()?;
        }
    }
    Ok(())
}

/// Serve the typed projection over stdin/stdout (line-delimited
/// JSON-RPC 2.0). Mirrors [`serve_stdio`]: the tool list comes from
/// `generate_tools_typed` (the dispatcher's registry) and calls route
/// through [`dispatch_typed`].
pub fn serve_stdio_typed(dispatcher: Arc<TypedDispatcher>) -> std::io::Result<()> {
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    let tools = generate_tools_typed(&dispatcher);
    for line in stdin.lock().lines() {
        let line = line?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let msg: Value = match serde_json::from_str(trimmed) {
            Ok(v) => v,
            Err(e) => {
                let out = rpc_error(&Value::Null, -32700, format!("parse error: {e}"));
                writeln!(stdout, "{}", serde_json::to_string(&out).unwrap())?;
                stdout.flush()?;
                continue;
            }
        };
        if let Some(out) = dispatch_typed(&dispatcher, &tools, &msg) {
            writeln!(stdout, "{}", serde_json::to_string(&out).unwrap())?;
            stdout.flush()?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn host() -> Arc<Host> {
        let h = Host::new();
        h.register(ref_kv_store::organelle()).unwrap();
        h.register(ref_text_transform::organelle()).unwrap();
        h.register(ref_hash_seal::organelle()).unwrap();
        h
    }

    #[test]
    fn annotated_tools_surface_verified_meta_only() {
        use organelle_manifest::{
            Behavior, ContractAnnotations, ManifestAnnotations, ToolIdentityPin, ToolRequirements,
        };
        let h = host();
        let kv = h
            .list_manifests()
            .into_iter()
            .find(|m| m.codon == "kv")
            .unwrap();
        let id = kv.tool_identity();
        let mut contracts = std::collections::BTreeMap::new();
        contracts.insert(
            "put".to_string(),
            ContractAnnotations {
                requirements: Some(ToolRequirements {
                    authorization: None,
                    secrets: vec!["api_key".to_string()],
                    metadata: vec![],
                }),
                behavior: Some(Behavior {
                    operations: vec!["create".to_string()],
                    read_only: false,
                    destructive: false,
                    idempotent: false,
                    open_world: false,
                }),
                ..Default::default()
            },
        );
        let contracts_for_bad = contracts.clone();
        let ann = ManifestAnnotations {
            identity: ToolIdentityPin {
                fqn: id.fqn.clone(),
                digest: id.digest.clone(),
            },
            contracts,
        };
        // Verified annotations surface as _meta on the annotated tool only.
        let tools = generate_tools_annotated(&h, &[ann]);
        let put = tools.iter().find(|t| t.name == "kv-store.put").unwrap();
        let meta = put.meta.as_ref().expect("put carries annotation meta");
        assert_eq!(meta["requirements"]["secrets"][0], "api_key");
        assert_eq!(meta["behavior"]["read_only"], false);
        let get = tools.iter().find(|t| t.name == "kv-store.get").unwrap();
        // Unannotated op still carries the manifest-derived base
        // (identity/requirements, rows 292/295) but no annotation
        // secrets are asserted for it.
        let get_meta = get.meta.as_ref().expect("base meta present");
        assert_eq!(get_meta["identity"]["digest"], id.digest);
        assert!(get_meta["requirements"].get("secrets").is_none());
        // The tools/list wire shape carries _meta for the annotated tool.
        let list_grant = h.issue_grant("test", vec!["kv.write".to_string()], 300);
        let resp = dispatch(
            &h,
            &tools,
            &serde_json::json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": {"grant": list_grant}}),
        )
        .unwrap();
        let listed = resp["result"]["tools"].as_array().unwrap();
        let put_json = listed.iter().find(|t| t["name"] == "kv-store.put").unwrap();
        assert_eq!(put_json["_meta"]["requirements"]["secrets"][0], "api_key");
        // An annotation set bound to a different digest is never surfaced.
        let bad = ManifestAnnotations {
            identity: ToolIdentityPin {
                fqn: id.fqn.clone(),
                digest: "0".repeat(64),
            },
            contracts: contracts_for_bad,
        };
        let tools = generate_tools_annotated(&h, &[bad]);
        // Unverified annotations never surface: no secrets key on
        // any tool, while the manifest-derived identity remains.
        assert!(tools.iter().all(|t| t
            .meta
            .as_ref()
            .map(|m| m["requirements"].get("secrets").is_none()
                && m["identity"]["digest"]
                    .as_str()
                    .is_some_and(|d| d.len() == 64))
            .unwrap_or(false)));
    }

    #[test]
    fn generates_one_tool_per_op() {
        let h = host();
        let tools = generate_tools(&h);
        // kv: 4 ops, tt: 1, hs: 2
        assert_eq!(tools.len(), 7);
        assert!(tools.iter().any(|t| t.name == "kv-store.put"));
        assert!(tools.iter().any(|t| t.name == "text-transform.transform"));
        assert!(tools.iter().any(|t| t.name == "hash-seal.verify"));
        let put = tools.iter().find(|t| t.name == "kv-store.put").unwrap();
        assert_eq!(put.codon, "kv");
        assert_eq!(put.op, "put");
    }

    /// Wave13 G0: a registered organelle that does not declare MCP is
    /// never advertised, but a guessed-name `tools/call` must still
    /// reach the host and return its receipted "not declared" denial
    /// (unix/REST equivalence) — not an unreceipted unknown-tool
    /// error. A name with no registered manifest at all (Zone B `ts`
    /// in a client build) stays unknown-tool with no receipt.
    #[test]
    fn non_declared_transport_call_is_receipted_denial_not_unknown_tool() {
        use organelle_host::{CallVerdict, Organelle, OrganelleError};
        use organelle_manifest::{
            Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport,
            Valence, MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
        };
        struct NativeOnly;
        impl Organelle for NativeOnly {
            fn manifest(&self) -> OrganelleManifest {
                OrganelleManifest {
                    schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
                    name: "native-only-probe".to_string(),
                    codon: "nq".to_string(),
                    version: "1.0.0".to_string(),
                    description: "native transport only".to_string(),
                    contracts: vec![Contract {
                        op: "ping".to_string(),
                        description: "ping".to_string(),
                        input_schema: serde_json::json!({"type": "object"}),
                        mutation_class: None,
                        required_capability: None,
                    }],
                    authority: Authority {
                        mutation_class: MutationClass::ReadOnly,
                        declared_valence: Valence::Proven,
                        required_capability: None,
                        granted_capabilities: vec![],
                    },
                    transports: vec![Transport::Native],
                    receipt_policy: ReceiptPolicy {
                        content_addressed: true,
                        algorithm: RECEIPT_ALGORITHM.to_string(),
                        chain: true,
                    },
                }
            }
            fn handle(
                &self,
                _ctx: &organelle_host::CallContext,
                _host: &dyn organelle_host::HostRef,
                _op: &str,
                _input: Value,
            ) -> Result<Value, OrganelleError> {
                Ok(serde_json::json!({"pong": true}))
            }
        }
        let h = host();
        h.register(Arc::new(NativeOnly)).unwrap();
        let tools = generate_tools(&h);
        assert!(
            tools.iter().all(|t| t.codon != "nq"),
            "non-MCP organelle must not be advertised"
        );
        let grant = h.issue_grant("test", vec![], 300);
        let resp = dispatch(
            &h,
            &tools,
            &serde_json::json!({
                "jsonrpc": "2.0", "id": 1, "method": "tools/call",
                "params": {"name": "native-only-probe.ping",
                           "arguments": {"grant": grant, "caller": "test"}},
            }),
        )
        .unwrap();
        assert!(resp.get("error").is_none(), "not a protocol error: {resp}");
        assert_eq!(resp["result"]["isError"], true);
        let text = resp["result"]["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("not declared"), "denial reason: {text}");
        let receipt_id = resp["result"]["receipt"].as_str().unwrap_or("");
        assert!(!receipt_id.is_empty(), "denial carries a receipt id");
        let receipt = h.last_receipt().expect("receipt recorded");
        assert_eq!(receipt.id, receipt_id);
        assert_eq!(receipt.verdict, CallVerdict::Denied);
        assert_eq!(receipt.codon, "nq");
        assert_eq!(receipt.transport, Some(Transport::Mcp));

        // Unregistered name: unknown tool, and no new receipt.
        let grant = h.issue_grant("test", vec![], 300);
        let resp = dispatch(
            &h,
            &tools,
            &serde_json::json!({
                "jsonrpc": "2.0", "id": 2, "method": "tools/call",
                "params": {"name": "truth-store.upsert",
                           "arguments": {"grant": grant, "caller": "test"}},
            }),
        )
        .unwrap();
        assert_eq!(resp["error"]["code"], -32602);
        assert_eq!(h.last_receipt().unwrap().id, receipt_id);
    }

    #[test]
    fn tool_schemas_carry_envelope() {
        let h = host();
        let tools = generate_tools(&h);
        let t = &tools[0];
        assert!(t.input_schema["properties"]["grant"].is_object());
        assert!(t.input_schema["properties"]["caller"].is_object());
        // The forgeable field is gone from the advertised schema.
        assert!(t.input_schema["properties"].get("capabilities").is_none());
    }

    /// tools/call with a grant-bearing envelope; returns the result text and
    /// whether the call errored.
    fn tools_call(
        h: &Host,
        tools: &[McpTool],
        id: u64,
        tool_name: &str,
        args: Value,
    ) -> (bool, String) {
        let msg = serde_json::json!({
            "jsonrpc": "2.0", "id": id, "method": "tools/call",
            "params": {"name": tool_name, "arguments": args},
        });
        let resp = dispatch(h, tools, &msg).expect("response");
        if let Some(err) = resp.get("error") {
            return (true, format!("jsonrpc: {err}"));
        }
        let result = &resp["result"];
        let is_error = result["isError"].as_bool().unwrap_or(false);
        let text = result["content"][0]["text"]
            .as_str()
            .unwrap_or("")
            .to_string();
        (is_error, text)
    }

    fn kv_put_args(h: &Host, caller: &str, caps: &[&str], grant_override: Option<String>) -> Value {
        let grant = grant_override.unwrap_or_else(|| {
            h.issue_grant(caller, caps.iter().map(|s| s.to_string()).collect(), 300)
        });
        serde_json::json!({
            "grant": grant,
            "caller": caller,
            "key": "a",
            "value": 1,
        })
    }

    #[test]
    fn granted_call_succeeds() {
        let h = host();
        let tools = generate_tools(&h);
        let (is_err, text) = tools_call(
            &h,
            &tools,
            1,
            "kv-store.put",
            kv_put_args(&h, "test", &["kv.write"], None),
        );
        assert!(!is_err, "{text}");
        assert!(text.contains("\"ok\":true"), "{text}");
    }

    #[test]
    fn forged_grant_denied() {
        let h = host();
        let tools = generate_tools(&h);
        let good = h.issue_grant("test", vec!["kv.write".to_string()], 300);
        let (payload_hex, tag) = good.split_once('.').unwrap();
        let mut chars: Vec<char> = payload_hex.chars().collect();
        chars[0] = if chars[0] == '0' { '1' } else { '0' };
        let forged = format!("{}.{}", chars.into_iter().collect::<String>(), tag);
        let (is_err, text) = tools_call(
            &h,
            &tools,
            1,
            "kv-store.put",
            kv_put_args(&h, "test", &["kv.write"], Some(forged)),
        );
        assert!(is_err);
        assert!(text.contains("Denied"), "{text}");
        assert!(text.contains("signature"), "{text}");
    }

    #[test]
    fn escalated_capability_denied() {
        let h = host();
        let tools = generate_tools(&h);
        // Valid grant, but it confers no kv.write -> authority denial.
        let (is_err, text) = tools_call(
            &h,
            &tools,
            1,
            "kv-store.put",
            kv_put_args(&h, "test", &[], None),
        );
        assert!(is_err);
        assert!(text.contains("Denied"), "{text}");
        assert!(text.contains("kv.write"), "{text}");
    }

    #[test]
    fn caller_supplied_capabilities_ignored() {
        // Stuffing `capabilities` into the arguments must not confer
        // authority: the grant (empty here) is the only source.
        let h = host();
        let tools = generate_tools(&h);
        let mut args = kv_put_args(&h, "test", &[], None);
        args["capabilities"] = serde_json::json!(["kv.write", "admin.*"]);
        let (is_err, text) = tools_call(&h, &tools, 1, "kv-store.put", args);
        assert!(is_err);
        assert!(text.contains("Denied"), "{text}");
    }

    #[test]
    fn replayed_grant_denied() {
        let h = host();
        let tools = generate_tools(&h);
        let grant = h.issue_single_use_grant("test", vec!["kv.write".to_string()], 300);
        let mk = |id| {
            let msg_args = serde_json::json!({
                "grant": grant, "caller": "test", "key": "a", "value": 1,
            });
            (id, msg_args)
        };
        let (id1, a1) = mk(1);
        let (is_err1, t1) = tools_call(&h, &tools, id1, "kv-store.put", a1);
        assert!(!is_err1, "{t1}");
        let (id2, a2) = mk(2);
        let (is_err2, t2) = tools_call(&h, &tools, id2, "kv-store.put", a2);
        assert!(is_err2);
        assert!(t2.contains("Denied"), "{t2}");
        assert!(t2.contains("replay"), "{t2}");
    }

    #[test]
    fn wrong_caller_grant_denied() {
        let h = host();
        let tools = generate_tools(&h);
        // Grant issued to alice, presented as mallory.
        let grant = h.issue_grant("alice", vec!["kv.write".to_string()], 300);
        let args = serde_json::json!({
            "grant": grant, "caller": "mallory", "key": "a", "value": 1,
        });
        let (is_err, text) = tools_call(&h, &tools, 1, "kv-store.put", args);
        assert!(is_err);
        assert!(text.contains("Denied"), "{text}");
        assert!(text.contains("does not match grant subject"), "{text}");
    }

    #[test]
    fn missing_grant_denied_not_allowed() {
        let h = host();
        let tools = generate_tools(&h);
        let args = serde_json::json!({"caller": "test", "key": "a", "value": 1});
        let (is_err, text) = tools_call(&h, &tools, 1, "kv-store.put", args);
        assert!(is_err, "no auth material must never default-allow");
        assert!(text.contains("Denied"), "{text}");
    }

    // -- F4: typed projection (single source: typed_manifests()) --------

    fn typed_dispatcher() -> Arc<TypedDispatcher> {
        let h = Host::new();
        let d = TypedDispatcher::new(h, organelle_typed::LockRegistry::with_go50());
        d.register_typed(ref_typed_hash::TypedHash::new())
            .expect("typed-hash must register");
        Arc::new(d)
    }

    fn typed_tools_call(
        d: &TypedDispatcher,
        tools: &[McpTool],
        id: u64,
        tool_name: &str,
        args: Value,
    ) -> Value {
        let msg = serde_json::json!({
            "jsonrpc": "2.0", "id": id, "method": "tools/call",
            "params": {"name": tool_name, "arguments": args},
        });
        dispatch_typed(d, tools, &msg).expect("response")
    }

    #[test]
    fn typed_tools_generated_from_dispatcher() {
        let d = typed_dispatcher();
        let tools = generate_tools_typed(&d);
        assert_eq!(tools.len(), 2);
        let sha = tools
            .iter()
            .find(|t| t.name == "typed-hash.sha256")
            .expect("typed-hash.sha256");
        assert_eq!(sha.codon, "th");
        assert_eq!(sha.op, "sha256");
        // Typed facts in the description: GO terms + output type.
        assert!(sha.description.contains("TOOL"), "{}", sha.description);
        assert!(sha.description.contains("EVIDENCE"), "{}", sha.description);
        assert!(
            sha.description.contains("HashOutput::Sha256"),
            "{}",
            sha.description
        );
        // Same envelope as the untyped surface.
        assert!(sha.input_schema["properties"]["grant"].is_object());
        assert!(sha.input_schema["properties"]["caller"].is_object());
        assert!(sha.input_schema["properties"].get("capabilities").is_none());
        assert!(tools.iter().any(|t| t.name == "typed-hash.verify"));
    }

    #[test]
    fn typed_tools_list_via_dispatch() {
        let d = typed_dispatcher();
        let tools = generate_tools_typed(&d);
        let list_grant = d.host().issue_grant("test", vec![], 300);
        let msg = serde_json::json!({
            "jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": {"grant": list_grant},
        });
        let resp = dispatch_typed(&d, &tools, &msg).expect("response");
        let listed = resp["result"]["tools"].as_array().unwrap();
        assert_eq!(listed.len(), 2);
        assert!(listed.iter().any(|t| t["name"] == "typed-hash.sha256"));
        assert!(listed.iter().any(|t| t["name"] == "typed-hash.verify"));
    }

    #[test]
    fn typed_call_returns_truth_and_provenance() {
        let d = typed_dispatcher();
        let tools = generate_tools_typed(&d);
        let grant = d.host().issue_grant("test", vec![], 300);
        let resp = typed_tools_call(
            &d,
            &tools,
            1,
            "typed-hash.sha256",
            serde_json::json!({"grant": grant, "caller": "test", "text": "abc"}),
        );
        let result = &resp["result"];
        assert_eq!(result["isError"], serde_json::json!(false));
        let text = result["content"][0]["text"].as_str().unwrap();
        assert!(
            text.contains("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"),
            "{text}"
        );
        assert_eq!(result["truth"]["status"], serde_json::json!("proven"));
        assert_eq!(
            result["provenance"]["source"],
            serde_json::json!("computed_locally")
        );
        assert_eq!(
            result["provenance"]["produced_by"],
            serde_json::json!("th@1.0.0")
        );
        // The receipt id resolves to a receipt carrying the same
        // typed outcome.
        let rid = result["receipt"].as_str().unwrap();
        let r = d.host().receipt_by_id(rid).expect("receipt resolves");
        assert_eq!(r.codon, "th");
        assert_eq!(r.op, "sha256");
        assert_eq!(
            r.typed_outcome.as_ref().unwrap()["truth"]["status"],
            serde_json::json!("proven")
        );
    }

    #[test]
    fn typed_call_without_grant_denied() {
        let d = typed_dispatcher();
        let tools = generate_tools_typed(&d);
        let resp = typed_tools_call(
            &d,
            &tools,
            1,
            "typed-hash.sha256",
            serde_json::json!({"caller": "test", "text": "abc"}),
        );
        assert_eq!(resp["result"]["isError"], serde_json::json!(true));
        let text = resp["result"]["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("Denied"), "{text}");
    }

    #[test]
    fn typed_call_unknown_tool() {
        let d = typed_dispatcher();
        let tools = generate_tools_typed(&d);
        let resp = typed_tools_call(&d, &tools, 1, "kv-store.put", serde_json::json!({}));
        assert_eq!(resp["error"]["code"], serde_json::json!(-32602));
    }

    // -- F6: hostile review ----------------------------------------------

    /// F6-H2: a typed denial over MCP must carry the receipt id, like
    /// the REST and unix surfaces do. A refusal without a receipt is
    /// a bug (host doctrine) — the caller cannot audit the denial.
    #[test]
    fn f6_typed_denial_carries_receipt() {
        let d = typed_dispatcher();
        let tools = generate_tools_typed(&d);
        let resp = typed_tools_call(
            &d,
            &tools,
            1,
            "typed-hash.sha256",
            serde_json::json!({"caller": "test", "text": "abc"}),
        );
        assert_eq!(resp["result"]["isError"], serde_json::json!(true));
        let rid = resp["result"]["receipt"]
            .as_str()
            .expect("denial must carry a receipt id");
        assert!(!rid.is_empty());
        let r = d.host().receipt_by_id(rid).expect("receipt resolves");
        assert_eq!(r.codon, "th");
        assert_eq!(r.op, "sha256");
        assert_eq!(r.verdict, organelle_host::CallVerdict::Denied);
    }

    /// F6-H2 (untyped twin): the untyped MCP error arm drops the
    /// receipt id too.
    #[test]
    fn f6_untyped_denial_carries_receipt() {
        let h = host();
        let tools = generate_tools(&h);
        let msg = serde_json::json!({
            "jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": {"name": "kv-store.put",
                       "arguments": {"caller": "test", "key": "a", "value": 1}},
        });
        let resp = dispatch(&h, &tools, &msg).expect("response");
        assert_eq!(resp["result"]["isError"], serde_json::json!(true));
        let rid = resp["result"]["receipt"]
            .as_str()
            .expect("denial must carry a receipt id");
        assert!(!rid.is_empty());
        let r = h.receipt_by_id(rid).expect("receipt resolves");
        assert_eq!(r.codon, "kv");
        assert_eq!(r.verdict, organelle_host::CallVerdict::Denied);
    }

    /// F6-H5: the typed MCP schema must advertise `caller` as
    /// required — the dispatcher rejects an empty caller at stage 1,
    /// before grant verification, so a grant-only typed call can
    /// never succeed. The untyped surface genuinely allows
    /// grant-only calls (caller from the grant subject), so only the
    /// typed generator changes.
    #[test]
    fn f6_typed_tool_schema_requires_caller() {
        let d = typed_dispatcher();
        let tools = generate_tools_typed(&d);
        for t in &tools {
            let req = t.input_schema["required"]
                .as_array()
                .expect("typed tool schema has required");
            assert!(
                req.iter().any(|r| r == "caller"),
                "tool {} must require caller: {}",
                t.name,
                t.input_schema
            );
        }
        // And the untyped schema still does not (grant-only is valid
        // there).
        let h = host();
        let untyped = generate_tools(&h);
        let put = untyped.iter().find(|t| t.name == "kv-store.put").unwrap();
        let req = put.input_schema["required"].as_array().unwrap();
        assert!(!req.iter().any(|r| r == "caller"));
    }

    /// F6 (prove-sound): smuggled `capabilities` on a typed MCP call
    /// are stripped before the envelope is built — if stripping
    /// broke, the dispatcher's grant-XOR-capabilities check would
    /// reject the call. A valid grant + smuggled caps succeeds.
    #[test]
    fn f6_typed_capabilities_smuggled_are_stripped() {
        let d = typed_dispatcher();
        let tools = generate_tools_typed(&d);
        let grant = d.host().issue_grant("test", vec![], 300);
        let resp = typed_tools_call(
            &d,
            &tools,
            1,
            "typed-hash.sha256",
            serde_json::json!({
                "grant": grant, "caller": "test", "text": "abc",
                "capabilities": ["admin.*", "hash"],
            }),
        );
        assert_eq!(resp["result"]["isError"], serde_json::json!(false));
        assert_eq!(
            resp["result"]["truth"]["status"],
            serde_json::json!("proven")
        );
    }

    /// Row 11 exit test — scoped discovery, two roles, 7 assertions.
    /// Role A holds kv.write only, role B ledger.write only, same host.
    #[test]
    fn scoped_tools_list_two_role_seven_assertions() {
        use std::collections::BTreeSet;
        let h = Host::new();
        h.register(ref_kv_store::organelle()).unwrap();
        h.register(ref_ledger_append::organelle()).unwrap();
        h.register(ref_text_transform::organelle()).unwrap();
        let tools = generate_tools(&h);
        let list = |params: Value| -> Value {
            dispatch(
                &h,
                &tools,
                &serde_json::json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": params}),
            )
            .unwrap()
        };
        let names = |resp: &Value| -> BTreeSet<String> {
            resp["result"]["tools"]
                .as_array()
                .expect("tools array")
                .iter()
                .map(|t| t["name"].as_str().unwrap().to_string())
                .collect()
        };
        let grant_a = h.issue_grant("alice", vec!["kv.write".to_string()], 300);
        let grant_b = h.issue_grant("bob", vec!["ledger.write".to_string()], 300);
        let expected = |cap: &str| -> BTreeSet<String> {
            tools
                .iter()
                .filter(|t| match &t.required_capability {
                    None => true,
                    Some(c) => c == cap,
                })
                .map(|t| t.name.clone())
                .collect()
        };
        // 1. Exact set equality per role; X/Y tools disjoint.
        let a = names(&list(serde_json::json!({"grant": grant_a})));
        let b = names(&list(serde_json::json!({"grant": grant_b})));
        assert_eq!(a, expected("kv.write"));
        assert_eq!(b, expected("ledger.write"));
        assert!(a.contains("kv-store.put") && !a.contains("ledger-append.append"));
        assert!(b.contains("ledger-append.append") && !b.contains("kv-store.put"));
        // 2. No grant / forged / expired: error, never the full set.
        for params in [
            serde_json::json!({}),
            serde_json::json!({"grant": ""}),
            serde_json::json!({"grant": "00.00"}),
            serde_json::json!({"grant": h.issue_grant("alice", vec!["kv.write".to_string()], 0)}),
        ] {
            let resp = list(params);
            assert!(resp.get("error").is_some(), "must refuse: {resp}");
            assert!(resp.get("result").is_none());
        }
        // 3. Guessing a hidden tool name under grant A: refusal, denial
        //    receipt emitted, zero effect (no ledger file written).
        let resp = dispatch(
            &h,
            &tools,
            &serde_json::json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call",
                "params": {"name": "ledger-append.append", "arguments": {
                    "grant": grant_a, "caller": "alice",
                    "entry": {"x": 1}, "ledger_path": "/tmp/lane5-must-not-exist.jsonl"}}}),
        )
        .unwrap();
        assert_eq!(resp["result"]["isError"], serde_json::json!(true));
        let rid = resp["result"]["receipt"].as_str().expect("denial receipt");
        assert_eq!(
            h.receipt_by_id(rid).unwrap().verdict,
            organelle_host::CallVerdict::Denied
        );
        assert!(!std::path::Path::new("/tmp/lane5-must-not-exist.jsonl").exists());
        // 4. Grant invalidated between list and call: a single-use grant
        //    consumed once is refused on replay for both list and call.
        //    (No revocation registry exists yet — rows 18/61; expiry and
        //    replay are the invalidation mechanisms at HEAD.)
        let single = h.issue_single_use_grant("alice", vec!["kv.write".to_string()], 300);
        let (err1, _) = tools_call(
            &h,
            &tools,
            3,
            "kv-store.put",
            serde_json::json!({"grant": single, "caller": "alice", "key": "k", "value": 1}),
        );
        assert!(!err1);
        assert!(list(serde_json::json!({"grant": single}))
            .get("error")
            .is_some());
        // 5. Caller-supplied capabilities/caller params never widen scope.
        let widened = names(&list(serde_json::json!({
            "grant": grant_a, "caller": "bob",
            "capabilities": ["ledger.write", "admin.*"]})));
        assert_eq!(widened, a);
        // 6. Interleaved sessions A/B: no cross-session leakage.
        for _ in 0..3 {
            assert_eq!(names(&list(serde_json::json!({"grant": grant_a}))), a);
            assert_eq!(names(&list(serde_json::json!({"grant": grant_b}))), b);
        }
        // 7. Scoped projection is strictly smaller than the full registry.
        let scoped_bytes = serde_json::to_string(&list(serde_json::json!({"grant": grant_a})))
            .unwrap()
            .len();
        let full_bytes: usize = tools
            .iter()
            .map(|t| serde_json::to_string(&tool_json(t)).unwrap().len())
            .sum();
        assert!(scoped_bytes < full_bytes, "{scoped_bytes} !< {full_bytes}");
    }
}
