//! org-004 — Unix socket IPC surface.
//!
//! A second membrane around the same host: JSON-lines over a unix socket.
//! The contract tests are transport-agnostic, so this surface runs the
//! identical scenarios as native/REST/MCP (see organelle-equivalence).
//!
//! GO-50 Phase 1, family F4 — typed projection: `spawn_server_typed`
//! serves the same wire protocol from the universal dispatcher instead
//! of the host directly. Single source:
//! [`organelle_typed::TypedDispatcher::typed_manifests`]. Calls route
//! through the dispatcher's staged pipeline and the response carries
//! truth + provenance (optional fields, absent for untyped calls).

use organelle_host::Host;
use organelle_typed::{InvocationEnvelope, TypedDispatcher};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::FileTypeExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::Duration;

/// One call, JSON-lines encoded.
///
/// P0: authority is unforgeable at this boundary. The request carries NO
/// capability claims — only a host-issued, HMAC-authenticated `grant`.
/// Capabilities are derived solely from the verified grant; unknown fields
/// (including any caller-supplied `capabilities`) are rejected outright.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WireRequest {
    pub id: u64,
    /// Claimed caller identity; must match the grant's subject.
    pub caller: String,
    /// Host-issued capability grant (see `Host::issue_grant`). Empty or
    /// invalid -> denial, never default-allow.
    pub grant: String,
    pub codon: String,
    pub op: String,
    pub input: Value,
}

/// One result. `receipt` is always populated — even for refusals.
/// `truth` / `provenance` are present only for typed calls (F4):
/// the dispatcher's typed outcome, as separate fields. Both default
/// to `None` on deserialization, so old wire responses (and untyped
/// calls) parse unchanged.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WireResponse {
    pub id: u64,
    pub ok: bool,
    pub output: Option<Value>,
    pub error: Option<WireError>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat: Option<organelle_host::ChatRecord>,
    pub receipt: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truth: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provenance: Option<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WireError {
    pub verdict: String,
    pub reason: String,
}

fn handle_conn(host: Arc<Host>, stream: UnixStream) {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut writer = stream;
    let mut line = String::new();
    loop {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) => break, // EOF
            Ok(_) => {}
            Err(_) => break,
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let resp = match serde_json::from_str::<WireRequest>(trimmed) {
            Err(e) => WireResponse {
                id: 0,
                ok: false,
                output: None,
                error: Some(WireError {
                    verdict: "rejected".to_string(),
                    reason: format!("malformed request: {e}"),
                }),
                chat: None,
                receipt: String::new(),
                truth: None,
                provenance: None,
            },
            Ok(req) => {
                // Authority comes ONLY from the grant. The claimed caller
                // identity is bound to the grant's subject inside
                // `call_with_grant`; a missing/invalid grant is denied.
                match host.call_with_grant(
                    &req.grant,
                    Some(&req.caller),
                    organelle_manifest::Transport::UnixSocket,
                    &req.codon,
                    &req.op,
                    req.input,
                ) {
                    // P1: the receipt id comes from the invocation result —
                    // the exact receipt this invocation emitted — never from
                    // a global "latest receipt" read (which cross-wires under
                    // concurrency).
                    Ok(ok) => WireResponse {
                        id: req.id,
                        ok: true,
                        output: Some(ok.output),
                        error: None,
                        chat: host.chat_for_response(&req.op, &ok.receipt_id),
                        receipt: ok.receipt_id,
                        truth: None,
                        provenance: None,
                    },
                    Err(e) => WireResponse {
                        id: req.id,
                        ok: false,
                        output: None,
                        error: Some(WireError {
                            verdict: format!("{:?}", e.verdict),
                            reason: e.reason,
                        }),
                        chat: host.chat_for_response(&req.op, &e.receipt_id),
                        receipt: e.receipt_id,
                        truth: None,
                        provenance: None,
                    },
                }
            }
        };
        let mut out = serde_json::to_string(&resp).unwrap();
        out.push('\n');
        if writer.write_all(out.as_bytes()).is_err() {
            break;
        }
    }
}

/// Handle one connection on the typed server: the same wire protocol,
/// but every call routes through the dispatcher's staged pipeline
/// (ontology re-resolution, oracle/govern stages, truth + provenance)
/// instead of the host directly. The grant is always passed through
/// (even empty, so a missing grant is denied by the host's grant
/// verification, never default-allowed onto the native path).
fn handle_conn_typed(dispatcher: Arc<TypedDispatcher>, stream: UnixStream) {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut writer = stream;
    let mut line = String::new();
    loop {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) => break, // EOF
            Ok(_) => {}
            Err(_) => break,
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let resp = match serde_json::from_str::<WireRequest>(trimmed) {
            Err(e) => WireResponse {
                id: 0,
                ok: false,
                output: None,
                error: Some(WireError {
                    verdict: "rejected".to_string(),
                    reason: format!("malformed request: {e}"),
                }),
                chat: None,
                receipt: String::new(),
                truth: None,
                provenance: None,
            },
            Ok(req) => {
                let envelope = InvocationEnvelope {
                    caller: req.caller,
                    codon: req.codon,
                    op: req.op,
                    input: req.input,
                    trace_id: None,
                    capabilities: Vec::new(),
                    transport: organelle_manifest::Transport::UnixSocket,
                    grant: Some(req.grant),
                };
                match dispatcher.dispatch(envelope) {
                    Ok(ok) => WireResponse {
                        id: req.id,
                        ok: true,
                        output: Some(ok.output),
                        error: None,
                        chat: None,
                        receipt: ok.receipt_id,
                        truth: Some(serde_json::to_value(&ok.truth).unwrap()),
                        provenance: Some(serde_json::to_value(&ok.provenance).unwrap()),
                    },
                    Err(e) => WireResponse {
                        id: req.id,
                        ok: false,
                        output: None,
                        error: Some(WireError {
                            verdict: e.verdict().to_string(),
                            reason: e.to_string(),
                        }),
                        chat: None,
                        receipt: e.receipt_id(),
                        truth: None,
                        provenance: None,
                    },
                }
            }
        };
        let mut out = serde_json::to_string(&resp).unwrap();
        out.push('\n');
        if writer.write_all(out.as_bytes()).is_err() {
            break;
        }
    }
}

pub struct UnixServerHandle {
    path: PathBuf,
    shutdown: mpsc::Sender<()>,
    thread: Option<thread::JoinHandle<()>>,
}

impl UnixServerHandle {
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Stop the server and remove the socket file.
    pub fn shutdown(mut self) {
        let _ = self.shutdown.send(());
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        let _ = std::fs::remove_file(&self.path);
    }
}

/// Spawn the unix-socket surface on `path` (stale socket removed;
/// live socket / non-socket / symlink refused — see `bind_socket`).
/// Returns a handle; dropping the handle does NOT stop the server —
/// call `shutdown()` explicitly.
///
/// Bind `path`, refusing to hijack anything live or foreign (Q8).
/// The old unconditional `remove_file`+bind let a second server
/// unlink a running server's socket and steal its path (root
/// mechanism of the row10 grant failure). Rules, same as the
/// organelle-unix bin's pre-check, now enforced in the library so
/// every caller inherits them:
/// - no file: bind.
/// - symlink: refuse (never unlink through a link we do not own).
/// - non-socket file: refuse, file untouched.
/// - socket that accepts a connection: live server, refuse.
/// - socket that refuses connection: stale, unlink and bind.
///   Residual race: between the stale check and bind another process
///   could claim the path; bind then fails AddrInUse instead of
///   hijacking, which is the safe direction.
fn bind_socket(path: &Path) -> std::io::Result<UnixListener> {
    match std::fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
        Ok(meta) => {
            if meta.file_type().is_symlink() {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::AddrInUse,
                    format!("{} is a symlink; refusing to unlink it", path.display()),
                ));
            }
            if !meta.file_type().is_socket() {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::AddrInUse,
                    format!(
                        "{} exists and is not a socket; refusing to unlink it",
                        path.display()
                    ),
                ));
            }
            if UnixStream::connect(path).is_ok() {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::AddrInUse,
                    format!(
                        "{} is a live socket (another server); refusing to hijack it",
                        path.display()
                    ),
                ));
            }
            // Stale socket from a dead process: safe to remove.
            std::fs::remove_file(path)?;
        }
    }
    UnixListener::bind(path)
}

pub fn spawn_server(host: Arc<Host>, path: &Path) -> std::io::Result<UnixServerHandle> {
    let listener = bind_socket(path)?;
    listener.set_nonblocking(true)?;
    let (tx, rx) = mpsc::channel::<()>();
    let path_buf = path.to_path_buf();
    let thread = thread::spawn(move || loop {
        if rx.try_recv().is_ok() {
            break;
        }
        match listener.accept() {
            Ok((stream, _)) => {
                let h = host.clone();
                thread::spawn(move || handle_conn(h, stream));
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(5));
            }
            Err(_) => break,
        }
    });
    Ok(UnixServerHandle {
        path: path_buf,
        shutdown: tx,
        thread: Some(thread),
    })
}

/// Spawn the typed unix-socket surface on `path` (same bind guard
/// as [`spawn_server`]). Same wire protocol as [`spawn_server`]; calls route
/// through the dispatcher and responses carry truth + provenance.
pub fn spawn_server_typed(
    dispatcher: Arc<TypedDispatcher>,
    path: &Path,
) -> std::io::Result<UnixServerHandle> {
    let listener = bind_socket(path)?;
    listener.set_nonblocking(true)?;
    let (tx, rx) = mpsc::channel::<()>();
    let path_buf = path.to_path_buf();
    let thread = thread::spawn(move || loop {
        if rx.try_recv().is_ok() {
            break;
        }
        match listener.accept() {
            Ok((stream, _)) => {
                let d = dispatcher.clone();
                thread::spawn(move || handle_conn_typed(d, stream));
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(5));
            }
            Err(_) => break,
        }
    });
    Ok(UnixServerHandle {
        path: path_buf,
        shutdown: tx,
        thread: Some(thread),
    })
}

pub struct UnixClient;

impl UnixClient {
    /// Single request/response round-trip.
    pub fn call(path: &Path, req: &WireRequest) -> std::io::Result<WireResponse> {
        let mut stream = UnixStream::connect(path)?;
        stream.set_read_timeout(Some(Duration::from_secs(10)))?;
        let mut out = serde_json::to_string(req).unwrap();
        out.push('\n');
        stream.write_all(out.as_bytes())?;
        let mut reader = BufReader::new(stream);
        let mut line = String::new();
        reader.read_line(&mut line)?;
        serde_json::from_str(line.trim())
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use organelle_host::CallContext;

    fn tmp_sock(tag: &str) -> PathBuf {
        let mut p = std::env::temp_dir();
        p.push(format!(
            "organelle-unix-test-{tag}-{}.sock",
            std::process::id()
        ));
        p
    }

    fn host() -> Arc<Host> {
        let h = Host::new();
        h.register(ref_text_transform::organelle()).unwrap();
        h.register(ref_kv_store::organelle()).unwrap();
        h
    }

    fn req(
        id: u64,
        h: &Host,
        caller: &str,
        caps: &[&str],
        codon: &str,
        op: &str,
        input: Value,
    ) -> WireRequest {
        WireRequest {
            id,
            caller: caller.into(),
            grant: h.issue_grant(caller, caps.iter().map(|s| s.to_string()).collect(), 300),
            codon: codon.into(),
            op: op.into(),
            input,
        }
    }

    #[test]
    fn chat_wire_preserves_receipted_speakers() {
        use organelle_composition::{
            build_production_host, EvidenceStore, ProductionConfig, Profile,
        };
        let dir = tmp_sock("chat-state");
        std::fs::create_dir(&dir).unwrap();
        let h = build_production_host(ProductionConfig {
            grant_key: None,
            profile: Profile::Mcp13,
            outbox_dir: dir.join("outbox").display().to_string(),
            cas_dir: dir.join("cas").display().to_string(),
            write_roots: vec![dir.clone()],
            egress_allowlist: vec![],
            receipt_log_path: dir.join("receipts"),
            effect_log_path: dir.join("effects"),
            replay_log_path: dir.join("replay"),
            allow_unreconciled_effects: false,
            pl_ledger_path: None,
            wreck_seal_key: None,
            vc_trust: None,
            provisioning: Default::default(),
            evidence_store: EvidenceStore::Empty,
        })
        .unwrap();
        let (server, mut client) = UnixStream::pair().unwrap();
        client
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let host = h.clone();
        let worker = thread::spawn(move || handle_conn(host, server));
        let request = req(
            1,
            &h,
            "casey",
            &["model.call"],
            "mc",
            "chat",
            serde_json::json!({"messages":[{"role":"user","content":"hello"}]}),
        );
        writeln!(client, "{}", serde_json::to_string(&request).unwrap()).unwrap();
        client.shutdown(std::net::Shutdown::Write).unwrap();
        let response: WireResponse = serde_json::from_reader(client).unwrap();
        worker.join().unwrap();
        assert!(response.ok);
        let chat = response.chat.unwrap();
        assert_eq!(chat.turns[0].speaker_id, "caller:casey");
        assert_eq!(chat.turns[1].speaker_id, "stub:mc");
        let recorded = h.receipt_by_id(&response.receipt).unwrap().chat.unwrap();
        assert_eq!(chat.turns[1].turn_id, recorded.turns[1].turn_id);
        drop(h);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn roundtrip_ok() {
        let h = host();
        let path = tmp_sock("ok");
        let srv = spawn_server(h.clone(), &path).unwrap();
        let resp = UnixClient::call(
            &path,
            &req(
                1,
                &h,
                "test",
                &[],
                "tt",
                "transform",
                serde_json::json!({"text": "hi", "mode": "upper"}),
            ),
        )
        .unwrap();
        assert!(resp.ok);
        assert_eq!(resp.output.unwrap()["result"], serde_json::json!("HI"));
        assert!(!resp.receipt.is_empty());
        srv.shutdown();
        assert!(!path.exists());
    }

    #[test]
    fn denial_crosses_socket_with_receipt() {
        let h = host();
        let path = tmp_sock("denied");
        let srv = spawn_server(h.clone(), &path).unwrap();
        // Valid grant, but no kv.write -> the host denies on authority.
        let resp = UnixClient::call(
            &path,
            &req(
                2,
                &h,
                "test",
                &[],
                "kv",
                "put",
                serde_json::json!({"key": "a", "value": 1}),
            ),
        )
        .unwrap();
        assert!(!resp.ok);
        assert_eq!(resp.error.unwrap().verdict, "Denied");
        assert!(!resp.receipt.is_empty());
        srv.shutdown();
    }

    #[test]
    fn granted_capability_allows_gated_op() {
        let h = host();
        let path = tmp_sock("gated");
        let srv = spawn_server(h.clone(), &path).unwrap();
        let resp = UnixClient::call(
            &path,
            &req(
                3,
                &h,
                "test",
                &["kv.write"],
                "kv",
                "put",
                serde_json::json!({"key": "a", "value": 1}),
            ),
        )
        .unwrap();
        assert!(resp.ok, "{resp:?}");
        srv.shutdown();
    }

    #[test]
    fn malformed_request_rejected() {
        let path = tmp_sock("malformed");
        let srv = spawn_server(host(), &path).unwrap();
        let mut stream = UnixStream::connect(&path).unwrap();
        stream.write_all(b"not json\n").unwrap();
        let mut reader = BufReader::new(stream);
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        let resp: WireResponse = serde_json::from_str(line.trim()).unwrap();
        assert!(!resp.ok);
        srv.shutdown();
    }

    #[test]
    fn same_contract_as_native() {
        // The identical scenario through native and socket must agree
        // byte-for-byte (spot check; the full matrix is org-007).
        let h = host();
        let path = tmp_sock("parity");
        let srv = spawn_server(h.clone(), &path).unwrap();
        let input = serde_json::json!({"text": "Parity", "mode": "slug"});
        let ctx = CallContext::new("test", vec![]);
        let native = h
            .call(&ctx, "tt", "transform", input.clone())
            .unwrap()
            .output;
        let via_socket =
            UnixClient::call(&path, &req(9, &h, "test", &[], "tt", "transform", input)).unwrap();
        assert_eq!(
            organelle_manifest::canonical_json(&native),
            organelle_manifest::canonical_json(&via_socket.output.unwrap())
        );
        srv.shutdown();
    }

    #[test]
    fn concurrent_calls_receipts_correlate_on_wire() {
        // P1: this surface answered "my invocation's receipt" with a global
        // receipts().last() read, which cross-wires under concurrency.
        // The receipt id now rides the invocation result; prove it on the
        // wire: N threads, distinct callers/inputs, every returned receipt
        // id must name exactly its own invocation in the host store.
        const THREADS: usize = 8;
        const PER_THREAD: usize = 20;
        let h = host();
        let baseline = h.receipts().len();
        let path = tmp_sock("concurrent");
        let srv = spawn_server(h.clone(), &path).unwrap();

        let mut handles = Vec::new();
        for t in 0..THREADS {
            let h = h.clone();
            let path = path.clone();
            handles.push(thread::spawn(move || {
                let caller = format!("sock-caller-{t}");
                let mut out = Vec::new();
                for i in 0..PER_THREAD {
                    let input = serde_json::json!({
                        "text": format!("thread-{t}-call-{i}"),
                        "mode": "upper",
                    });
                    let resp = UnixClient::call(
                        &path,
                        &req(
                            (t * 1000 + i) as u64,
                            &h,
                            &caller,
                            &[],
                            "tt",
                            "transform",
                            input.clone(),
                        ),
                    )
                    .unwrap();
                    assert!(resp.ok, "{resp:?}");
                    assert_eq!(
                        resp.output.unwrap()["result"],
                        serde_json::json!(format!("THREAD-{t}-CALL-{i}"))
                    );
                    out.push((caller.clone(), input, resp.receipt));
                }
                out
            }));
        }
        let mut records = Vec::new();
        for hh in handles {
            records.extend(hh.join().unwrap());
        }
        assert_eq!(records.len(), THREADS * PER_THREAD);

        // Every wire receipt id is unique and resolves to the stored
        // receipt for exactly that invocation.
        let mut seen = std::collections::HashSet::new();
        let store: std::collections::HashMap<String, organelle_host::Receipt> = h
            .receipts()
            .into_iter()
            .map(|r| (r.id.clone(), r))
            .collect();
        assert_eq!(store.len() - baseline, THREADS * PER_THREAD);
        for (caller, input, rid) in &records {
            assert!(!rid.is_empty());
            assert!(seen.insert(rid.clone()), "duplicate receipt id {rid}");
            let r = store
                .get(rid)
                .unwrap_or_else(|| panic!("receipt {rid} missing from store"));
            assert_eq!(r.caller, *caller, "receipt {rid} caller");
            assert_eq!(r.codon, "tt", "receipt {rid} codon");
            assert_eq!(r.op, "transform", "receipt {rid} op");
            assert_eq!(
                r.input_hash,
                organelle_manifest::hash_value_total(input),
                "receipt {rid} input_hash"
            );
        }
        assert!(h.verify_chain().is_ok());
        srv.shutdown();
        assert!(!path.exists());
    }

    // -- P0 forged-capability tests: every forgery must be denied ---------

    fn raw_line(path: &Path, line: &str) -> WireResponse {
        let mut stream = UnixStream::connect(path).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        stream.write_all(line.as_bytes()).unwrap();
        stream.write_all(b"\n").unwrap();
        let mut reader = BufReader::new(stream);
        let mut out = String::new();
        reader.read_line(&mut out).unwrap();
        serde_json::from_str(out.trim()).unwrap()
    }

    #[test]
    fn forged_grant_denied() {
        let h = host();
        let path = tmp_sock("forged");
        let srv = spawn_server(h.clone(), &path).unwrap();
        // Take a valid grant and flip a payload nibble: the signature
        // is checked before the payload is even decoded, so this must
        // fail as an invalid signature.
        let good = h.issue_grant("test", vec!["kv.write".to_string()], 300);
        let (payload_hex, tag) = good.split_once('.').unwrap();
        let mut chars: Vec<char> = payload_hex.chars().collect();
        chars[0] = if chars[0] == '0' { '1' } else { '0' };
        let forged = format!("{}.{}", chars.into_iter().collect::<String>(), tag);
        let resp = UnixClient::call(
            &path,
            &WireRequest {
                id: 1,
                caller: "test".into(),
                grant: forged,
                codon: "kv".into(),
                op: "put".into(),
                input: serde_json::json!({"key": "a", "value": 1}),
            },
        )
        .unwrap();
        assert!(!resp.ok);
        assert_eq!(resp.error.as_ref().unwrap().verdict, "Denied");
        assert!(resp.error.unwrap().reason.contains("signature"));
        assert!(!resp.receipt.is_empty());
        srv.shutdown();
    }

    #[test]
    fn escalated_capability_denied() {
        let h = host();
        let path = tmp_sock("escalate");
        let srv = spawn_server(h.clone(), &path).unwrap();
        // Grant confers only kv.read; kv.put requires kv.write.
        let resp = UnixClient::call(
            &path,
            &req(
                1,
                &h,
                "test",
                &["kv.read"],
                "kv",
                "put",
                serde_json::json!({"key": "a", "value": 1}),
            ),
        )
        .unwrap();
        assert!(!resp.ok);
        assert_eq!(resp.error.as_ref().unwrap().verdict, "Denied");
        assert!(resp.error.unwrap().reason.contains("kv.write"));
        srv.shutdown();
    }

    #[test]
    fn caller_supplied_capabilities_rejected() {
        // The old forgeable field is gone: sending it is a malformed
        // request (input-rejected), not silently ignored.
        let h = host();
        let path = tmp_sock("capfield");
        let srv = spawn_server(h.clone(), &path).unwrap();
        let grant = h.issue_grant("test", vec![], 300);
        let line = serde_json::json!({
            "id": 1, "caller": "test", "grant": grant,
            "capabilities": ["kv.write", "admin.*"],
            "codon": "kv", "op": "put",
            "input": {"key": "a", "value": 1},
        })
        .to_string();
        let resp = raw_line(&path, &line);
        assert!(!resp.ok);
        assert_eq!(resp.error.as_ref().unwrap().verdict, "rejected");
        srv.shutdown();
    }

    #[test]
    fn replayed_grant_denied() {
        let h = host();
        let path = tmp_sock("replay");
        let srv = spawn_server(h.clone(), &path).unwrap();
        let grant = h.issue_single_use_grant("test", vec!["kv.write".to_string()], 300);
        let mk = |id| WireRequest {
            id,
            caller: "test".into(),
            grant: grant.clone(),
            codon: "kv".into(),
            op: "put".into(),
            input: serde_json::json!({"key": "a", "value": 1}),
        };
        let first = UnixClient::call(&path, &mk(1)).unwrap();
        assert!(first.ok, "{first:?}");
        let second = UnixClient::call(&path, &mk(2)).unwrap();
        assert!(!second.ok);
        assert_eq!(second.error.as_ref().unwrap().verdict, "Denied");
        assert!(second.error.unwrap().reason.contains("replay"));
        srv.shutdown();
    }

    #[test]
    fn wrong_caller_grant_denied() {
        let h = host();
        let path = tmp_sock("wrongcaller");
        let srv = spawn_server(h.clone(), &path).unwrap();
        // Grant issued to alice, presented as mallory.
        let grant = h.issue_grant("alice", vec!["kv.write".to_string()], 300);
        let resp = UnixClient::call(
            &path,
            &WireRequest {
                id: 1,
                caller: "mallory".into(),
                grant,
                codon: "kv".into(),
                op: "put".into(),
                input: serde_json::json!({"key": "a", "value": 1}),
            },
        )
        .unwrap();
        assert!(!resp.ok);
        assert_eq!(resp.error.as_ref().unwrap().verdict, "Denied");
        assert!(resp
            .error
            .unwrap()
            .reason
            .contains("does not match grant subject"));
        srv.shutdown();
    }

    #[test]
    fn missing_grant_denied_not_allowed() {
        let h = host();
        let path = tmp_sock("nogrant");
        let srv = spawn_server(h.clone(), &path).unwrap();
        let resp = UnixClient::call(
            &path,
            &WireRequest {
                id: 1,
                caller: "test".into(),
                grant: String::new(),
                codon: "tt".into(),
                op: "transform".into(),
                input: serde_json::json!({"text": "hi", "mode": "upper"}),
            },
        )
        .unwrap();
        assert!(!resp.ok, "no auth material must never default-allow");
        assert_eq!(resp.error.as_ref().unwrap().verdict, "Denied");
        srv.shutdown();
    }

    // -- F4: typed projection (single source: typed_manifests()) --------

    fn typed_dispatcher() -> Arc<TypedDispatcher> {
        let h = Host::new();
        let d = TypedDispatcher::new(h, organelle_typed::LockRegistry::with_go50());
        d.register_typed(ref_typed_hash::TypedHash::new())
            .expect("typed-hash must register");
        Arc::new(d)
    }

    #[test]
    fn typed_roundtrip_with_truth_and_provenance() {
        let d = typed_dispatcher();
        let path = tmp_sock("typed-ok");
        let srv = spawn_server_typed(d.clone(), &path).unwrap();
        let grant = d.host().issue_grant("test", vec![], 300);
        let resp = UnixClient::call(
            &path,
            &WireRequest {
                id: 1,
                caller: "test".into(),
                grant,
                codon: "th".into(),
                op: "sha256".into(),
                input: serde_json::json!({"text": "abc"}),
            },
        )
        .unwrap();
        assert!(resp.ok, "{resp:?}");
        assert_eq!(
            resp.output.as_ref().unwrap()["hex"],
            serde_json::json!("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
        );
        assert_eq!(
            resp.truth.as_ref().unwrap()["status"],
            serde_json::json!("proven")
        );
        assert_eq!(
            resp.provenance.as_ref().unwrap()["produced_by"],
            serde_json::json!("th@1.0.0")
        );
        assert!(!resp.receipt.is_empty());
        let r = d
            .host()
            .receipt_by_id(&resp.receipt)
            .expect("receipt resolves");
        assert_eq!(r.codon, "th");
        assert_eq!(r.op, "sha256");
        srv.shutdown();
    }

    #[test]
    fn typed_denial_crosses_socket_with_receipt() {
        let d = typed_dispatcher();
        let path = tmp_sock("typed-denied");
        let srv = spawn_server_typed(d.clone(), &path).unwrap();
        // No grant -> the host's grant verification denies.
        let resp = UnixClient::call(
            &path,
            &WireRequest {
                id: 1,
                caller: "test".into(),
                grant: String::new(),
                codon: "th".into(),
                op: "sha256".into(),
                input: serde_json::json!({"text": "abc"}),
            },
        )
        .unwrap();
        assert!(!resp.ok);
        assert_eq!(resp.error.as_ref().unwrap().verdict, "Denied");
        assert!(!resp.receipt.is_empty());
        srv.shutdown();
    }

    #[test]
    fn untyped_response_has_no_typed_fields() {
        // Backward compatibility: untyped calls serialize no truth /
        // provenance, and old wire JSON (without the fields) still
        // deserializes.
        let h = host();
        let path = tmp_sock("untyped-fields");
        let srv = spawn_server(h.clone(), &path).unwrap();
        let resp = UnixClient::call(
            &path,
            &req(
                1,
                &h,
                "test",
                &[],
                "tt",
                "transform",
                serde_json::json!({"text": "hi", "mode": "upper"}),
            ),
        )
        .unwrap();
        assert!(resp.ok);
        assert!(resp.truth.is_none());
        assert!(resp.provenance.is_none());
        let old_wire =
            r#"{"id":1,"ok":true,"output":{"result":"HI"},"error":null,"receipt":"abc"}"#;
        let parsed: WireResponse = serde_json::from_str(old_wire).unwrap();
        assert!(parsed.truth.is_none());
        assert!(parsed.provenance.is_none());
        srv.shutdown();
    }

    // -- Q8: bind guard ------------------------------------------------

    #[test]
    fn second_spawn_refuses_live_socket_and_first_survives() {
        let h = host();
        let path = tmp_sock("q8-live");
        let srv = spawn_server(h.clone(), &path).unwrap();
        let err = spawn_server(h.clone(), &path)
            .err()
            .expect("hijack refused");
        assert_eq!(err.kind(), std::io::ErrorKind::AddrInUse);
        assert!(err.to_string().contains("live socket"), "{err}");
        // Typed variant is guarded identically.
        let d = typed_dispatcher();
        assert!(spawn_server_typed(d, &path).is_err());
        // First server still serves on the original path.
        let resp = UnixClient::call(
            &path,
            &req(
                1,
                &h,
                "test",
                &[],
                "tt",
                "transform",
                serde_json::json!({"text": "hi", "mode": "upper"}),
            ),
        )
        .unwrap();
        assert!(resp.ok, "{resp:?}");
        srv.shutdown();
    }

    #[test]
    fn spawn_refuses_non_socket_file_untouched() {
        let path = tmp_sock("q8-file");
        std::fs::write(&path, b"not a socket").unwrap();
        let err = spawn_server(host(), &path).err().expect("refused");
        assert!(err.to_string().contains("not a socket"), "{err}");
        assert_eq!(std::fs::read(&path).unwrap(), b"not a socket");
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn spawn_refuses_symlink_untouched() {
        let target = tmp_sock("q8-link-target");
        std::fs::write(&target, b"x").unwrap();
        let path = tmp_sock("q8-link");
        let _ = std::fs::remove_file(&path);
        std::os::unix::fs::symlink(&target, &path).unwrap();
        let err = spawn_server(host(), &path).err().expect("refused");
        assert!(err.to_string().contains("symlink"), "{err}");
        assert!(path.symlink_metadata().unwrap().file_type().is_symlink());
        std::fs::remove_file(&path).unwrap();
        std::fs::remove_file(&target).unwrap();
    }

    #[test]
    fn spawn_replaces_stale_socket() {
        let path = tmp_sock("q8-stale");
        // Bind then drop: socket file remains, nobody listening.
        drop(bind_socket(&path).unwrap());
        assert!(path.exists());
        let h = host();
        let srv = spawn_server(h.clone(), &path).unwrap();
        let resp = UnixClient::call(
            &path,
            &req(
                1,
                &h,
                "test",
                &[],
                "tt",
                "transform",
                serde_json::json!({"text": "hi", "mode": "upper"}),
            ),
        )
        .unwrap();
        assert!(resp.ok, "{resp:?}");
        srv.shutdown();
        assert!(!path.exists());
    }
}
