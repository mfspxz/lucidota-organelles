//! NIM-296 row 19 (C1+C2): lease claim/complete, expiry, idempotency.
use ref_lease_queue::*;
use serde_json::json;
fn queue(clock: ManualClock) -> LeaseQueue<MemoryStore, ManualClock> {
    LeaseQueue::new(
        QueueConfig {
            lease_duration_ms: 1000,
            max_attempts: 2,
            backoff: BackoffPolicy::Fixed { delay_ms: 100 },
            on_exhausted: ExhaustedAction::DeadLetter,
        },
        MemoryStore::new(),
        clock,
    )
    .unwrap()
}
#[test]
fn c1_r019_enqueue_claim_complete_and_idempotent_replay() {
    let q = queue(ManualClock::new(0));
    q.enqueue("a", json!({"x":1}), Some("key-a")).unwrap();
    // Idempotency replay creates nothing.
    let dup = q
        .enqueue("other-id", json!({"x":2}), Some("key-a"))
        .unwrap();
    assert!(matches!(dup, EnqueueOutcome::Duplicate { .. }));
    assert_eq!(q.stats().unwrap().total, 1);
    let claim = q.claim("worker1").unwrap().unwrap();
    assert_eq!(claim.item_id, "a");
    // Second claimant gets nothing while leased.
    assert!(q.claim("worker2").unwrap().is_none());
    let done = q
        .complete(&claim.lease_id, "worker1", json!({"ok":true}))
        .unwrap();
    assert_eq!(done.state, ItemState::Done);
}
#[test]
fn c2_r019_expired_lease_completion_rejected_and_wrong_claimant() {
    let clock = ManualClock::new(0);
    let q = queue(clock);
    q.enqueue("a", json!({}), None).unwrap();
    let claim = q.claim("worker1").unwrap().unwrap();
    // Wrong claimant cannot complete.
    assert!(q.complete(&claim.lease_id, "mallory", json!({})).is_err());
    // Late completion after expiry rejected (W4 rule).
    q.clock().set(5000);
    assert!(q.complete(&claim.lease_id, "worker1", json!({})).is_err());
    // Item is recoverable by another worker after backoff.
    q.clock().set(10000);
    let claim2 = q.claim("worker2").unwrap().unwrap();
    assert_eq!(claim2.item_id, "a");
    assert!(claim2.attempt >= 2);
    // Invalid configs refused.
    assert!(LeaseQueue::new(
        QueueConfig {
            lease_duration_ms: 0,
            max_attempts: 1,
            backoff: BackoffPolicy::Fixed { delay_ms: 0 },
            on_exhausted: ExhaustedAction::DeadLetter
        },
        MemoryStore::new(),
        ManualClock::new(0)
    )
    .is_err());
}
