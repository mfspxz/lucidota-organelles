use organelle_host::{CallContext, Host, HostRef, Organelle};
use ref_breaker_quota::{
    organelle, Admission, Breaker, BreakerConfig, BreakerState, CooldownPolicy, QuotaConfig,
    QuotaMeter, WindowSpec,
};
use serde_json::json;

fn bcfg() -> BreakerConfig {
    BreakerConfig {
        failure_threshold: 2,
        window_ms: 10_000,
        cooldown: CooldownPolicy::Fixed { cooldown_ms: 1000 },
        half_open_max_probes: 1,
        half_open_successes_to_close: 2,
    }
}
fn call(
    org: &std::sync::Arc<dyn Organelle>,
    op: &str,
    input: serde_json::Value,
) -> Result<serde_json::Value, organelle_host::OrganelleError> {
    let host = Host::new();
    let ctx = CallContext::new("wave119", vec!["breaker.quota".into()]);
    let href: &dyn HostRef = &*host;
    org.handle(&ctx, href, op, input)
}

#[test]
fn valid_semantics_preserved_wave119() {
    let mut b = Breaker::new("svc", bcfg(), 0).unwrap();
    b.record_failure(0, 0);
    b.record_failure(10, 0);
    assert_eq!(b.snapshot(10).state, BreakerState::Open);
    assert_eq!(b.admit(2000), Admission::AllowedProbe);
    b.record_success(2001);
    assert_eq!(b.snapshot(2001).state, BreakerState::HalfOpen);
    assert_eq!(b.admit(2002), Admission::AllowedProbe);
    b.record_success(2003);
    assert_eq!(b.snapshot(2003).state, BreakerState::Closed);
    let mut q = QuotaMeter::new(
        "api",
        QuotaConfig {
            limit: 2,
            window: WindowSpec::Sliding { window_ms: 1000 },
        },
        0,
    )
    .unwrap();
    assert!(q.try_consume(0, 2).granted);
    assert!(!q.try_consume(1, 1).granted);
    assert!(q.try_consume(1001, 1).granted);
}

#[test]
fn manifest_schema_closed_typed_wave119() {
    let m = organelle().manifest();
    for c in &m.contracts {
        assert_eq!(
            c.input_schema["additionalProperties"],
            json!(false),
            "{}",
            c.op
        );
        assert_eq!(
            c.input_schema["properties"]["name"]["maxLength"],
            json!(4096),
            "{}",
            c.op
        );
    }
    let cfg = m
        .contracts
        .iter()
        .find(|c| c.op == "configure_breaker")
        .unwrap();
    let props = &cfg.input_schema["properties"]["config"]["properties"];
    assert_eq!(props["failure_threshold"]["minimum"], json!(1));
    assert_eq!(props["window_ms"]["minimum"], json!(1));
    assert_eq!(
        cfg.input_schema["properties"]["config"]["additionalProperties"],
        json!(false)
    );
    let consume = m.contracts.iter().find(|c| c.op == "try_consume").unwrap();
    assert_eq!(
        consume.input_schema["properties"]["units"]["minimum"],
        json!(0)
    );
}

#[test]
fn organelle_surface_strict_wave119() {
    let org = organelle();
    let cfg = json!({"failure_threshold": 2, "window_ms": 10000,
        "cooldown": {"fixed": {"cooldown_ms": 1000}},
        "half_open_max_probes": 1, "half_open_successes_to_close": 1});
    // Unknown field, mistyped now_ms, invisible/empty names refused.
    assert!(call(
        &org,
        "configure_breaker",
        json!({"name": "a", "config": cfg, "bogus": 1})
    )
    .is_err());
    assert!(call(
        &org,
        "configure_breaker",
        json!({"name": "a", "config": cfg, "now_ms": "soon"})
    )
    .is_err());
    assert!(call(
        &org,
        "configure_breaker",
        json!({"name": "a\u{202e}b", "config": cfg})
    )
    .is_err());
    assert!(call(
        &org,
        "configure_breaker",
        json!({"name": "", "config": cfg})
    )
    .is_err());
    call(
        &org,
        "configure_breaker",
        json!({"name": "a", "config": cfg, "now_ms": 0}),
    )
    .unwrap();
    // Mistyped jitter must not silently default to 0.
    assert!(call(
        &org,
        "record_failure",
        json!({"name": "a", "now_ms": 1, "jitter_ms": "lots"})
    )
    .is_err());
    // Mistyped state name must not silently mean "all subjects".
    assert!(call(&org, "state", json!({"name": 42, "now_ms": 1})).is_err());
    assert!(call(&org, "trace", json!({"name": 42})).is_err());
    // Pure API names are identities too.
    assert!(Breaker::new("", bcfg(), 0).is_err());
    assert!(Breaker::new("a\u{200b}b", bcfg(), 0).is_err());
}

#[test]
fn config_unknown_fields_rejected_wave119() {
    // A typo'd extra field beside the correct ones must not be ignored.
    let bad: Result<BreakerConfig, _> = serde_json::from_value(json!({
        "failure_threshold": 2, "failure_treshold": 99, "window_ms": 10000,
        "cooldown": {"fixed": {"cooldown_ms": 1000}},
        "half_open_max_probes": 1, "half_open_successes_to_close": 1}));
    assert!(bad.is_err(), "unknown breaker config field accepted");
    let bad: Result<QuotaConfig, _> = serde_json::from_value(json!({
        "limit": 2, "limt": 99, "window": {"sliding": {"window_ms": 1000}}}));
    assert!(bad.is_err(), "unknown quota config field accepted");
    let bad: Result<BreakerConfig, _> = serde_json::from_value(json!({
        "failure_threshold": 2, "window_ms": 10000,
        "cooldown": {"fixed": {"cooldown_ms": 1000, "cooldown": 5}},
        "half_open_max_probes": 1, "half_open_successes_to_close": 1}));
    assert!(bad.is_err(), "unknown cooldown field accepted");
}

#[test]
fn half_open_unadmitted_outcomes_ignored_wave119() {
    let mut b = Breaker::new("svc", bcfg(), 0).unwrap();
    b.record_failure(0, 0);
    b.record_failure(10, 0);
    assert_eq!(b.admit(2000), Admission::AllowedProbe);
    b.record_success(2001); // one admitted probe success; still half-open
    assert_eq!(b.snapshot(2001).state, BreakerState::HalfOpen);
    // No probe in flight now: further successes prove nothing.
    b.record_success(2002);
    b.record_success(2003);
    assert_eq!(
        b.snapshot(2003).state,
        BreakerState::HalfOpen,
        "unadmitted successes closed the breaker"
    );
    // Likewise an unadmitted failure must not re-open it.
    b.record_failure(2004, 0);
    assert_eq!(
        b.snapshot(2004).state,
        BreakerState::HalfOpen,
        "unadmitted failure re-opened the breaker"
    );
    assert_eq!(b.admit(2005), Admission::AllowedProbe);
}

#[test]
fn extreme_time_arithmetic_saturates_wave119() {
    // Trip near i64::MAX: cooldown addition must saturate, not overflow.
    let mut cfg = bcfg();
    cfg.failure_threshold = 1;
    let mut b = Breaker::new("svc", cfg, i64::MAX - 10).unwrap();
    b.record_failure(i64::MAX - 10, i64::MAX);
    assert_eq!(b.snapshot(i64::MAX - 10).cooldown_until_ms, Some(i64::MAX));
    // Prune floor near i64::MIN must not underflow.
    let mut b = Breaker::new("svc", bcfg(), i64::MIN).unwrap();
    b.record_failure(i64::MIN, 0);
    assert_eq!(b.snapshot(i64::MIN).failures_in_window, 1);
    // Fixed-window bounds near i64::MAX must saturate.
    let mut q = QuotaMeter::new(
        "api",
        QuotaConfig {
            limit: 1,
            window: WindowSpec::Fixed {
                window_ms: 1000,
                anchor_ms: 0,
            },
        },
        0,
    )
    .unwrap();
    let out = q.try_consume(i64::MAX - 1, 1);
    assert!(out.granted);
    assert_eq!(out.window_end_ms, Some(i64::MAX));
    // Sliding retry moment saturates.
    let mut q = QuotaMeter::new(
        "api",
        QuotaConfig {
            limit: 1,
            window: WindowSpec::Sliding { window_ms: 1000 },
        },
        0,
    )
    .unwrap();
    assert!(q.try_consume(i64::MAX - 10, 1).granted);
    let out = q.try_consume(i64::MAX - 5, 1);
    assert!(!out.granted);
    assert_eq!(out.retry_at_ms, Some(i64::MAX));
}
