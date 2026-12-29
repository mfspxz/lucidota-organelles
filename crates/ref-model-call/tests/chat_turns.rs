//! Exercise the real mc.chat handler against a durable host, with no provider.
use organelle_host::{CallContext, CallVerdict, Host, Receipt};
use serde_json::{json, Value};
use std::path::Path;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

const PROMPT: &str = "private prompt 76a0";

fn offline() {
    static SETUP: std::sync::Once = std::sync::Once::new();
    SETUP.call_once(|| std::env::remove_var("MODEL_API_URL"));
}

fn open_host(dir: &Path) -> Arc<Host> {
    let host = Host::new();
    host.set_write_roots(vec![dir.to_path_buf()]).unwrap();
    host.enable_receipt_log(dir.join("receipts").to_str().unwrap())
        .unwrap();
    host.register(ref_model_call::organelle()).unwrap();
    host
}

fn caller(name: &str) -> CallContext {
    CallContext::new(name, vec!["model.call".to_owned()])
}

fn assert_digest(value: &Value) {
    let hex = value.as_str().unwrap();
    assert_eq!(hex.len(), 64);
    assert!(hex.bytes().all(|b| b.is_ascii_hexdigit()));
}

fn assert_exchange(chat: &Value, ctx: &CallContext) {
    assert_eq!(chat["trace_id"], ctx.trace_id);
    assert!(!chat["conversation_id"].as_str().unwrap().is_empty());
    let turns = chat["turns"].as_array().unwrap();
    assert_eq!(turns.len(), 2);
    let user = &turns[0];
    let reply = &turns[1];
    assert_eq!(user["role"], "user");
    assert_eq!(user["source"], "caller");
    assert_eq!(user["speaker_id"], format!("caller:{}", ctx.caller));
    assert_eq!(reply["role"], "assistant");
    assert_eq!(reply["source"], "stub");
    assert_eq!(reply["speaker_id"], "stub:mc");
    assert_eq!(reply["parent_turn_id"], user["turn_id"]);
    assert_ne!(user["turn_id"], reply["turn_id"]);
    assert_ne!(user["content_hash"], reply["content_hash"]);
    for turn in turns {
        assert_digest(&turn["turn_id"]);
        assert_digest(&turn["content_hash"]);
        assert!(turn["observed_at_ms"].as_u64().unwrap() > 0);
    }
}

fn assert_refused(host: &Host, ctx: &CallContext, input: Value) -> CallVerdict {
    let err = host.call(ctx, "mc", "chat", input).unwrap_err();
    let receipt = host.last_receipt().unwrap();
    assert_eq!(receipt.id, err.receipt_id);
    assert_eq!(receipt.verdict, err.verdict);
    assert!(serde_json::to_value(receipt).unwrap()["chat"].is_null());
    err.verdict
}

#[test]
fn authenticated_history_continues_after_restart_without_relogging_old_turns() {
    offline();
    let dir = std::env::temp_dir().join(format!(
        "mc-chat-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&dir).unwrap();
    let host = open_host(&dir);
    let ctx = caller("alice");
    let input = json!({"messages": [{"role": "user", "content": PROMPT}]});
    assert_eq!(
        assert_refused(&host, &CallContext::new("alice", vec![]), input.clone()),
        CallVerdict::Denied
    );
    let first = host.call(&ctx, "mc", "chat", input).unwrap();
    assert_eq!(first.output["stub"], true);
    let receipt = serde_json::to_value(host.last_receipt().unwrap()).unwrap();
    assert_eq!(receipt["id"], first.receipt_id);
    assert_exchange(&receipt["chat"], &ctx);
    let mut tampered = receipt.clone();
    tampered["chat"]["turns"][0]["speaker_id"] = json!("caller:bob");
    let modified: Receipt = serde_json::from_value(tampered).unwrap();
    assert_ne!(modified.compute_id(), first.receipt_id);
    let count = host.verify_chain().unwrap();
    drop(host);

    let host = open_host(&dir);
    assert_eq!(host.verify_chain().unwrap(), count + 1); // re-registration
    let replayed = host.receipt_by_id(&first.receipt_id).unwrap();
    assert_eq!(serde_json::to_value(replayed).unwrap(), receipt);
    let next = json!({
        "chat_parent_receipt_id": first.receipt_id,
        "messages": [
            {"role": "user", "content": PROMPT},
            {"role": "assistant", "content": first.output["reply"]},
            {"role": "user", "content": "private followup 76a1"}
        ]
    });
    let same_user = caller("alice");
    assert_refused(&host, &caller("bob"), next.clone());
    let mut changed = next.clone();
    changed["messages"][1]["content"] = json!("different answer");
    assert_refused(&host, &same_user, changed);

    let second = host.call(&same_user, "mc", "chat", next).unwrap();
    let continued = serde_json::to_value(host.last_receipt().unwrap()).unwrap();
    assert_eq!(continued["id"], second.receipt_id);
    assert_exchange(&continued["chat"], &same_user);
    assert_eq!(
        continued["chat"]["conversation_id"],
        receipt["chat"]["conversation_id"]
    );
    assert_eq!(
        continued["chat"]["turns"][0]["parent_turn_id"],
        receipt["chat"]["turns"][1]["turn_id"]
    );
    host.verify_chain().unwrap();
    drop(host);
    let bytes = std::fs::read(dir.join("receipts")).unwrap();
    let log = String::from_utf8_lossy(&bytes);
    for raw in [
        PROMPT,
        "stub-echo:",
        "private followup 76a1",
        "different answer",
    ] {
        assert!(!log.contains(raw), "raw message in durable receipt log");
    }
    std::fs::remove_dir_all(dir).unwrap();
}

// Identical concurrent requests must never alias, even when the caller
// deliberately reuses a trace id and the system clock gives equal times.
#[test]
fn concurrent_history_attribution_is_separate_from_real_replies() {
    offline();
    let h = Host::new();
    h.register(ref_model_call::organelle()).unwrap();
    let ctx = caller("alice");
    let attempts: Vec<_> = (0..16).map(|_| {
        let host = h.clone();
        let context = ctx.clone();
        std::thread::spawn(move || {
            let input = json!({"messages":[
                {"role":"system", "content":"fixed"},
                {"role":"assistant", "content":"imported", "speaker_id":"model:false"},
                {"role":"user","content":"same", "speaker_id":"caller:bob", "turn_id":"rewritten"}
            ]});
            let id = host.call(&context,"mc","chat", input).unwrap().receipt_id;
            host.receipt_by_id(&id).unwrap().chat.unwrap()
        })
    }).collect();
    let mut ids = std::collections::HashSet::new();
    for work in attempts {
        let record = work.join().unwrap();
        let turns = record.turns;
        assert_eq!(turns.len(), 4);
        assert_eq!(turns[1].source, "supplied");
        assert!(turns[1].speaker_id.starts_with("unverified:assistant:"));
        assert_eq!(turns[2].speaker_id, "caller:alice");
        assert_eq!(turns[3].source, "stub");
        for (index, turn) in turns.iter().enumerate() {
            assert_eq!(turn.ordinal, index as u64 + 1);
            assert_eq!(
                turn.parent_turn_id.as_deref(),
                index.checked_sub(1).map(|n| turns[n].turn_id.as_str())
            );
            assert!(ids.insert(turn.turn_id.clone()));
        }
    }
    assert_eq!(ids.len(), 64);
    h.verify_chain().unwrap();
}
