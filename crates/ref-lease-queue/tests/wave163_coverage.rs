use organelle_host::{CallContext, Host, Organelle};
use ref_lease_queue::*;
use serde_json::json;
use std::sync::Arc;

fn cfg() -> QueueConfig {
    QueueConfig {
        lease_duration_ms: 1_000,
        max_attempts: 3,
        backoff: BackoffPolicy::Fixed { delay_ms: 100 },
        on_exhausted: ExhaustedAction::DeadLetter,
    }
}
fn queue() -> LeaseQueue<MemoryStore, ManualClock> {
    LeaseQueue::new(cfg(), MemoryStore::new(), ManualClock::new(0)).unwrap()
}
fn call(
    o: &Arc<dyn Organelle>,
    op: &str,
    input: serde_json::Value,
) -> Result<serde_json::Value, String> {
    let h = Host::new();
    o.handle(&CallContext::new("t", vec![]), &*h, op, input)
        .map_err(|e| e.to_string())
}
fn configured() -> Arc<dyn Organelle> {
    let o = organelle();
    call(
        &o,
        "configure",
        json!({"config": {"lease_duration_ms": 1000, "max_attempts": 3,
                          "backoff": {"kind": "fixed", "delay_ms": 100},
                          "on_exhausted": "dead_letter"}}),
    )
    .unwrap();
    o
}

#[test]
fn valid_lifecycle_preserved_wave163() {
    let q = queue();
    q.enqueue("job-1", json!({"n": 1}), Some("key-1")).unwrap();
    let c = q.claim("alice").unwrap().unwrap();
    assert_eq!(c.attempt, 1);
    let done = q
        .complete(&c.lease_id, "alice", json!({"ok": true}))
        .unwrap();
    assert_eq!(done.state, ItemState::Done);
}

#[test]
fn identities_canonical_and_echoes_bounded() {
    let desc = organelle().manifest().description;
    assert!(
        desc.contains("strict"),
        "manifest must declare strict handling: {desc}"
    );
    let q = queue();
    for bad in [
        "",
        " job",
        "job ",
        "job\u{e0100}",
        "job\u{2028}",
        "\u{200b}",
    ] {
        assert!(
            q.enqueue(bad, json!(1), None).is_err(),
            "id {bad:?} accepted"
        );
        assert!(q.claim(bad).is_err(), "claimant {bad:?} accepted");
    }
    assert!(q.enqueue("job-1", json!(1), Some(" key\u{e0100}")).is_err());
    let long = format!("{}\u{e0100}", "x".repeat(500));
    let e = q.enqueue(&long, json!(1), None).unwrap_err();
    assert!(!e.to_string().contains('\u{e0100}'), "echo leaked: {e}");
    assert!(e.to_string().chars().count() < 160, "echo unbounded: {e}");
}

#[test]
fn config_bounds_and_zero_base_backoff() {
    let mut c = cfg();
    c.lease_duration_ms = u64::MAX;
    assert!(
        c.validate().is_err(),
        "lease duration cast-negative accepted"
    );
    let mut c = cfg();
    c.backoff = BackoffPolicy::Fixed { delay_ms: u64::MAX };
    assert!(
        c.validate().is_err(),
        "backoff delay cast-negative accepted"
    );
    // Zero-base exponential looped once per attempt (DoS at u32::MAX).
    let p = BackoffPolicy::Exponential {
        base_ms: 0,
        factor: 2,
        cap_ms: 250,
    };
    assert_eq!(p.delay_after(u32::MAX), 0);
    let p = BackoffPolicy::Exponential {
        base_ms: 100,
        factor: 1,
        cap_ms: 250,
    };
    assert_eq!(p.delay_after(u32::MAX), 100);
}

#[test]
fn organelle_fields_strict_and_clock_not_mutated_on_reject() {
    let o = configured();
    // Enqueue a job at t=0, claim it; then a rejected call carrying
    // a far-future now_ms must not move the queue clock (which
    // would expire the live lease).
    call(
        &o,
        "enqueue",
        json!({"id": "job-1", "payload": 1, "now_ms": 0}),
    )
    .unwrap();
    let claim = call(&o, "claim", json!({"claimant": "alice", "now_ms": 0})).unwrap();
    let lease_id = claim["lease_id"].as_str().unwrap().to_string();
    for (op, input, want) in [
        (
            "claim",
            json!({"now_ms": 999_999}),
            "missing field \"claimant\"",
        ),
        (
            "claim",
            json!({"claimant": null, "now_ms": 999_999}),
            "null field \"claimant\"",
        ),
        (
            "claim",
            json!({"claimant": 7, "now_ms": 999_999}),
            "mistyped field \"claimant\"",
        ),
        (
            "claim",
            json!({"claimant": "bob", "now_ms": 999_999, "bogus": [1]}),
            "unknown field \"bogus\" (array)",
        ),
        (
            "enqueue",
            json!({"id": "j2", "now_ms": 999_999}),
            "missing field \"payload\"",
        ),
        (
            "enqueue",
            json!({"id": "j2", "payload": null, "now_ms": 999_999}),
            "null field \"payload\"",
        ),
        (
            "enqueue",
            json!({"id": "j2", "payload": 1, "idempotency_key": 7, "now_ms": 999_999}),
            "mistyped field \"idempotency_key\"",
        ),
        (
            "complete",
            json!({"lease_id": lease_id, "claimant": "alice", "now_ms": 999_999}),
            "missing field \"result\"",
        ),
        (
            "fail",
            json!({"lease_id": lease_id, "claimant": "alice", "reason": 7, "now_ms": 999_999}),
            "mistyped field \"reason\"",
        ),
        ("list", json!({"state": 7}), "mistyped field \"state\""),
    ] {
        let e = call(&o, op, input).unwrap_err();
        assert!(e.contains(want), "{op}: want {want:?} in {e:?}");
    }
    // Lease still live at the real clock: heartbeat at t=500 works.
    let hb = call(
        &o,
        "heartbeat",
        json!({"lease_id": lease_id, "claimant": "alice", "now_ms": 500}),
    );
    assert!(
        hb.is_ok(),
        "rejected call moved clock / expired lease: {hb:?}"
    );
}

#[test]
fn attempts_cap_enforced_for_store_seeded_items() {
    // An item already at the attempt cap in Queued state (seeded /
    // restored store) must exhaust, not claim attempt cap+1.
    let mut store = MemoryStore::new();
    store
        .insert(Item {
            id: "job-1".into(),
            payload: json!(1),
            idempotency_key: None,
            state: ItemState::Queued,
            attempts: 3,
            version: 0,
            seq: 0,
            enqueued_at_ms: 0,
            available_at_ms: 0,
            lease: None,
            result: None,
            last_error: None,
        })
        .unwrap();
    let q = LeaseQueue::new(cfg(), store, ManualClock::new(0)).unwrap();
    assert!(
        q.claim("alice").unwrap().is_none(),
        "claimed beyond attempt cap"
    );
    assert_eq!(q.get("job-1").unwrap().unwrap().state, ItemState::Dead);
}

#[test]
fn fail_reason_and_payload_bounded() {
    let q = queue();
    // Deeply nested payload: rejected, not stored/cloned unbounded.
    let mut deep = json!(1);
    for _ in 0..200 {
        deep = json!([deep]);
    }
    assert!(
        q.enqueue("deep", deep, None).is_err(),
        "deep payload accepted"
    );
    q.enqueue("job-1", json!(1), None).unwrap();
    let c = q.claim("alice").unwrap().unwrap();
    let reason = format!("boom\u{e0100}{}", "x".repeat(5_000));
    q.fail(&c.lease_id, "alice", &reason).unwrap();
    let item = q.get("job-1").unwrap().unwrap();
    let err = item.last_error.unwrap();
    assert!(!err.contains('\u{e0100}'), "last_error leaked invisible");
    assert!(
        err.chars().count() <= 300,
        "last_error unbounded: {}",
        err.len()
    );
    assert!(
        q.events()
            .iter()
            .all(|e| e.detail.chars().count() <= 400 && !e.detail.contains('\u{e0100}')),
        "event detail unbounded/leaked"
    );
}
