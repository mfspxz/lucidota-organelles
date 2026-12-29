//! NIM-296 row 20 (C1+C2): breaker trip/cooldown/probe, quota limit.
use ref_breaker_quota::*;
fn cfg() -> BreakerConfig {
    BreakerConfig {
        failure_threshold: 2,
        window_ms: 10_000,
        cooldown: CooldownPolicy::Fixed { cooldown_ms: 1000 },
        half_open_max_probes: 1,
        half_open_successes_to_close: 1,
    }
}
#[test]
fn c1_r020_trips_after_threshold_and_recovers_via_probe() {
    let mut b = Breaker::new("svc", cfg(), 0).unwrap();
    assert_eq!(b.admit(0), Admission::Allowed);
    b.record_failure(0, 0);
    assert_eq!(b.admit(10), Admission::Allowed);
    b.record_failure(10, 0);
    assert!(matches!(
        b.admit(20),
        Admission::Denied {
            reason: DenyReason::BreakerOpen,
            ..
        }
    ));
    // After cooldown: one probe; second concurrent probe denied.
    assert_eq!(b.admit(2000), Admission::AllowedProbe);
    assert!(matches!(
        b.admit(2000),
        Admission::Denied {
            reason: DenyReason::ProbesSaturated,
            ..
        }
    ));
    b.record_success(2001);
    assert_eq!(b.admit(2002), Admission::Allowed);
    assert_eq!(b.snapshot(2002).state, BreakerState::Closed);
}
#[test]
fn c2_r020_quota_exhaustion_and_invalid_config() {
    let mut q = QuotaMeter::new(
        "api",
        QuotaConfig {
            limit: 2,
            window: WindowSpec::Sliding { window_ms: 1000 },
        },
        0,
    )
    .unwrap();
    assert!(q.try_consume(0, 1).granted);
    assert!(q.try_consume(0, 1).granted);
    assert!(
        !q.try_consume(0, 1).granted,
        "third consume over limit denied"
    );
    // Invalid breaker config refused (no silent default).
    let bad = BreakerConfig {
        failure_threshold: 0,
        ..cfg()
    };
    assert!(Breaker::new("x", bad, 0).is_err());
    let bad2 = BreakerConfig {
        cooldown: CooldownPolicy::Fixed { cooldown_ms: -5 },
        ..cfg()
    };
    assert!(Breaker::new("x", bad2, 0).is_err());
}
