//! Production composition root for row 4 (host group-commit batch
//! API + EffectStateLog mirror; nim296 wire/production-E2E, night
//! lane M). `Host::emit_receipts_batch` had no wire exposure: this
//! binary is its composition-root consumer.
//!
//! One dispatch, two transports: `host_batch --state DIR call
//! --op OP --input JSON` (argv) and `host_batch --state DIR serve`
//! (stdin JSONL). The durable receipt log lives at
//! `$STATE/receipts.log` through the host's own
//! `enable_receipt_log` recovery path — acked batch ids are
//! durable by the group-commit contract (one sync, BatchAck).
//!
//! Ops: `receipts.batch` {notes:[..], ts?} (empty batch is a
//! receipted denial, never a vacuous ack), `receipts.verify`,
//! `receipts.list`. `receipt_hash` covers op+input+outcome; batch
//! ids are content addresses, so the same command on fresh state
//! hashes identically on both transports.

use organelle_host::{CallVerdict, Host, Receipt, ReceiptKind};
use organelle_manifest::Valence;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::sync::Arc;

fn receipt_hash(op: &str, input: &Value, ok: bool, body: &Value) -> String {
    let preimage = json!({"op": op, "input": input, "ok": ok, "body": body});
    Sha256::digest(preimage.to_string().as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn run_op(host: &Arc<Host>, op: &str, input: &Value) -> Result<Value, String> {
    match op {
        "receipts.batch" => {
            let notes = input
                .get("notes")
                .and_then(Value::as_array)
                .ok_or("input.notes must be an array of strings")?;
            let ts = input
                .get("ts")
                .and_then(Value::as_str)
                .unwrap_or("2026-12-27T00:00:00Z")
                .to_string();
            let mut shells = Vec::new();
            for (i, note) in notes.iter().enumerate() {
                let note = note
                    .as_str()
                    .ok_or("input.notes must be an array of strings")?;
                shells.push(Receipt {
                    id: String::new(),
                    ts: ts.clone(),
                    seq: 0,
                    kind: ReceiptKind::Checkpoint,
                    codon: "hb".to_string(),
                    op: format!("batch-{i}"),
                    manifest_version: "1.0.0".to_string(),
                    caller: "host-batch".to_string(),
                    granted_capabilities: Vec::new(),
                    transport: None,
                    input_hash: "in".to_string(),
                    output_hash: "out".to_string(),
                    verdict: CallVerdict::Ok,
                    valence: Valence::Candidate,
                    chat: None,
                    typed_outcome: None,
                    prev: String::new(),
                    note: Some(note.to_string()),
                });
            }
            // Empty batch: Err from the host, surfaced as denial.
            let ids = host.emit_receipts_batch(shells)?;
            Ok(json!({
                "acked": ids.len(),
                "ids": ids,
                "head": host.last_receipt().map(|r| r.id),
                "chain": host.verify_chain()?,
            }))
        }
        "receipts.verify" => Ok(json!({
            "chain": host.verify_chain()?,
            "head": host.last_receipt().map(|r| r.id),
        })),
        "receipts.list" => Ok(json!({
            "receipts": host.receipts().iter().map(|r| json!({
                "seq": r.seq, "id": r.id, "prev": r.prev, "note": r.note,
            })).collect::<Vec<_>>(),
        })),
        other => Err(format!("unknown op {other:?}")),
    }
}

fn dispatch(host: &Arc<Host>, op: &str, input: &Value) -> Value {
    match run_op(host, op, input) {
        Ok(output) => json!({
            "ok": true, "op": op,
            "receipt_hash": receipt_hash(op, input, true, &output),
            "output": output,
        }),
        Err(error) => json!({
            "ok": false, "op": op,
            "receipt_hash": receipt_hash(op, input, false, &json!(error)),
            "error": error,
        }),
    }
}

fn main() -> std::process::ExitCode {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let mut state: Option<PathBuf> = None;
    let mut mode: Option<String> = None;
    let mut op: Option<String> = None;
    let mut input = json!({});
    let mut i = 0;
    while i < argv.len() {
        match argv[i].as_str() {
            "--state" => {
                i += 1;
                state = argv.get(i).map(PathBuf::from);
            }
            "--op" => {
                i += 1;
                op = argv.get(i).cloned();
            }
            "--input" => {
                i += 1;
                match argv.get(i).map(|s| serde_json::from_str::<Value>(s)) {
                    Some(Ok(v)) => input = v,
                    _ => {
                        eprintln!("host_batch: --input must be JSON");
                        return std::process::ExitCode::from(1);
                    }
                }
            }
            "call" | "serve" => mode = Some(argv[i].clone()),
            other => {
                eprintln!("host_batch: unknown argument {other:?} (want --state DIR call|serve)");
                return std::process::ExitCode::from(1);
            }
        }
        i += 1;
    }
    let (Some(state), Some(mode)) = (state, mode) else {
        eprintln!("host_batch: needs --state DIR and call|serve");
        return std::process::ExitCode::from(1);
    };
    if let Err(e) = std::fs::create_dir_all(&state) {
        eprintln!("host_batch: state dir: {e}");
        return std::process::ExitCode::from(1);
    }
    let host = Host::new();
    if let Err(e) = host.set_write_roots(vec![state.clone()]) {
        eprintln!("host_batch: write roots: {e}");
        return std::process::ExitCode::from(1);
    }
    let log = state.join("receipts.log");
    if let Err(e) = host.enable_receipt_log(log.to_str().unwrap_or_default()) {
        eprintln!("host_batch: receipt log recovery: {e}");
        return std::process::ExitCode::from(1);
    }
    match mode.as_str() {
        "call" => {
            let Some(op) = op else {
                eprintln!("host_batch call: needs --op");
                return std::process::ExitCode::from(1);
            };
            let result = dispatch(&host, &op, &input);
            println!("{result}");
            if result["ok"] == json!(true) {
                std::process::ExitCode::SUCCESS
            } else {
                std::process::ExitCode::from(2)
            }
        }
        _ => {
            let stdin = std::io::stdin();
            for line in stdin.lock().lines() {
                let Ok(line) = line else { break };
                if line.trim().is_empty() {
                    continue;
                }
                let result = match serde_json::from_str::<Value>(&line) {
                    Ok(req) => match req.get("op").and_then(Value::as_str) {
                        Some(op) => dispatch(&host, op, req.get("input").unwrap_or(&json!({}))),
                        None => json!({"ok": false, "verdict": "Rejected",
                                       "error": "request requires string op"}),
                    },
                    Err(e) => json!({"ok": false, "verdict": "Rejected",
                                     "error": format!("malformed JSON line: {e}")}),
                };
                println!("{result}");
                let _ = std::io::stdout().flush();
            }
            std::process::ExitCode::SUCCESS
        }
    }
}
