//! External consumer: limits -> bucket/window/reservation composed, unknown
//! limits fail closed (never invented headroom).
use fabric_quota::bucket::{Admission, TokenBucket};
use fabric_quota::reserve::{CostEstimate, ReservationBook, ReserveOutcome};
use fabric_quota::window::SlidingWindow;
use fabric_quota::{LimitKind, LimitSet, QuotaLimit};

fn limits() -> LimitSet {
    let mut s = LimitSet::new();
    for (kind, max, window_ms) in [
        (LimitKind::RequestRate, 2, Some(60_000)),
        (LimitKind::TokenRate, 100, Some(60_000)),
        (LimitKind::DailyUse, 10, None),
        (LimitKind::Concurrency, 1, None),
        (LimitKind::Cost, 1_000, None),
    ] {
        s.set(QuotaLimit {
            kind,
            max: Some(max),
            window_ms,
        });
    }
    s
}

#[test]
fn composed_admission_and_reservation() {
    let s = limits();
    let mut bucket = TokenBucket::from_limits(&s, 0).expect("known token limit");
    assert_eq!(bucket.try_acquire(100, 0), Admission::Granted);
    assert!(matches!(bucket.try_acquire(1, 0), Admission::Denied { .. }));
    let mut win = SlidingWindow::from_limits(&s).expect("known request limit");
    assert!(win.try_acquire(0) && win.try_acquire(1) && !win.try_acquire(2));
    assert!(win.try_acquire(60_001), "window slides");

    let mut book = ReservationBook::new();
    let est = CostEstimate {
        requests: 1,
        input_tokens: 10,
        output_tokens: 5,
        cost_micros: 10,
    };
    let id = match book.reserve("ep-1", &s, &est, 0) {
        ReserveOutcome::Granted(r) => r.id,
        ReserveOutcome::Denied(d) => panic!("denied: {}", d.detail),
    };
    // Concurrency=1: second concurrent reservation denied, not queued silently.
    assert!(matches!(
        book.reserve("ep-1", &s, &est, 0),
        ReserveOutcome::Denied(_)
    ));
    book.reconcile(id, &est).unwrap();
    assert!(matches!(
        book.reserve("ep-1", &s, &est, 0),
        ReserveOutcome::Granted(_)
    ));
}

#[test]
fn unknown_limits_fail_closed_everywhere() {
    let empty = LimitSet::new();
    assert!(TokenBucket::from_limits(&empty, 0).is_none());
    assert!(SlidingWindow::from_limits(&empty).is_none());
    let mut book = ReservationBook::new();
    let est = CostEstimate {
        requests: 1,
        input_tokens: 1,
        output_tokens: 1,
        cost_micros: 1,
    };
    match book.reserve("ep-x", &empty, &est, 0) {
        ReserveOutcome::Denied(d) => assert!(d.detail.contains("unknown"), "{}", d.detail),
        ReserveOutcome::Granted(_) => panic!("unknown limit granted headroom"),
    }
}
