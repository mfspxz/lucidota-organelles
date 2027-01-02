//! Wave154 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use organelle_host::{CallContext, Host, HostRef, Organelle, OrganelleError};
use ref_breaker_quota::{
    organelle, Admission, Breaker, BreakerConfig, BreakerState, CooldownPolicy, QuotaConfig,
    QuotaMeter, WindowSpec,
};
use serde_json::json;
use std::sync::Arc;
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
    org: &Arc<dyn Organelle>,
    op: &str,
    input: serde_json::Value,
) -> Result<serde_json::Value, OrganelleError> {
    let host = Host::new();
    let ctx = CallContext::new("wave154", vec!["breaker.quota".into()]);
    let href: &dyn HostRef = &*host;
    org.handle(&ctx, href, op, input)
}
fn msg(org: &Arc<dyn Organelle>, op: &str, v: serde_json::Value) -> String {
    call(org, op, v).unwrap_err().message
}
fn has(m: &str, a: &str, b: &str) {
    assert!(m.contains(a) && m.contains(b), "{m}");
}
fn cfg_json() -> serde_json::Value {
    json!({"failure_threshold":2,"window_ms":10000,
        "cooldown":{"fixed":{"cooldown_ms":1000}},
        "half_open_max_probes":1,"half_open_successes_to_close":1})
}
#[test]
fn valid_semantics_preserved_wave154() {
    let mut b = Breaker::new("svc", bcfg(), 0).unwrap();
    b.record_failure(0, 0);
    b.record_failure(10, 0);
    assert_eq!(b.snapshot(10).state, BreakerState::Open);
    assert_eq!(b.admit(2000), Admission::AllowedProbe);
    b.record_success(2001);
    assert_eq!(b.admit(2002), Admission::AllowedProbe);
    b.record_success(2003);
    assert_eq!(b.snapshot(2003).state, BreakerState::Closed);
    let org = organelle();
    call(
        &org,
        "configure_breaker",
        json!({"name":"a","config":cfg_json(),"now_ms":0}),
    )
    .unwrap();
    let v = call(&org, "admit", json!({"name":"a","now_ms":0})).unwrap();
    assert_eq!(v, json!("allowed"));
}
#[test]
fn extended_invisibles_echo_and_rejection() {
    for bad in ["a\u{e0100}b", "a\u{3164}b", "a\u{2800}b"] {
        let e = Breaker::new(bad, bcfg(), 0).unwrap_err();
        assert!(e.to_string().contains("invisible"), "{bad:?}: {e}");
        let e = QuotaMeter::new(
            bad,
            QuotaConfig {
                limit: 1,
                window: WindowSpec::Sliding { window_ms: 1000 },
            },
            0,
        )
        .unwrap_err();
        assert!(e.to_string().contains("invisible"), "{bad:?}: {e}");
    }
    let org = organelle();
    let bad = format!("x\u{e0100}\u{3164}\u{2800}{}", "y".repeat(100));
    let m = msg(&org, &bad, json!({}));
    assert!(
        !m.contains('\u{e0100}') && !m.contains('\u{3164}') && !m.contains('\u{2800}'),
        "leaked {m:?}"
    );
    assert!(m.contains('\u{2026}') && m.contains("unknown op"), "{m}");
    let m = msg(
        &org,
        "admit",
        json!({"name":"a","now_ms":0,"bogus\u{e0100}":1}),
    );
    assert!(!m.contains('\u{e0100}') && m.contains("bogus"), "{m}");
    has(
        &msg(
            &org,
            "configure_breaker",
            json!({"name":"a\u{2800}","config":cfg_json()}),
        ),
        "name",
        "invisible",
    );
}
#[test]
fn missing_null_mistyped_distinct() {
    let org = organelle();
    has(
        &msg(&org, "configure_breaker", json!({"config":cfg_json()})),
        "name",
        "missing",
    );
    has(
        &msg(
            &org,
            "configure_breaker",
            json!({"name":null,"config":cfg_json()}),
        ),
        "name",
        "null",
    );
    has(
        &msg(
            &org,
            "configure_breaker",
            json!({"name":1,"config":cfg_json()}),
        ),
        "name",
        "number",
    );
    has(
        &msg(&org, "configure_breaker", json!({"name":"a"})),
        "config",
        "missing",
    );
    has(
        &msg(&org, "configure_breaker", json!({"name":"a","config":null})),
        "config",
        "null",
    );
    has(
        &msg(&org, "configure_breaker", json!({"name":"a","config":[]})),
        "config",
        "array",
    );
    has(
        &msg(&org, "admit", json!({"name":"a"})),
        "now_ms",
        "missing",
    );
    has(
        &msg(&org, "admit", json!({"name":"a","now_ms":null})),
        "now_ms",
        "null",
    );
    has(
        &msg(&org, "admit", json!({"name":"a","now_ms":"x"})),
        "now_ms",
        "string",
    );
    has(
        &msg(&org, "try_consume", json!({"name":"a","now_ms":0})),
        "units",
        "missing",
    );
    has(
        &msg(
            &org,
            "try_consume",
            json!({"name":"a","now_ms":0,"units":null}),
        ),
        "units",
        "null",
    );
    has(
        &msg(
            &org,
            "try_consume",
            json!({"name":"a","now_ms":0,"units":"x"}),
        ),
        "units",
        "string",
    );
}
#[test]
fn non_object_and_core_sliding_retry_sorted() {
    let org = organelle();
    for (v, word) in [
        (json!([]), "array"),
        (json!(null), "null"),
        (json!("x"), "string"),
        (json!(1), "number"),
        (json!(true), "boolean"),
    ] {
        let m = msg(&org, "admit", v);
        assert!(m.contains("object") && m.contains(word), "{word}: {m}");
    }
    // Out-of-order sliding consumptions: retry walked insertion order
    // and reported the later expiry (1900) instead of the earliest (1000).
    let mut q = QuotaMeter::new(
        "api",
        QuotaConfig {
            limit: 2,
            window: WindowSpec::Sliding { window_ms: 1000 },
        },
        0,
    )
    .unwrap();
    assert!(q.try_consume(900, 1).granted);
    assert!(q.try_consume(0, 1).granted);
    let out = q.try_consume(950, 1);
    assert!(!out.granted);
    assert_eq!(out.retry_at_ms, Some(1000));
    // Exponential cooldown with factor 1 / base 0 looped open_count times.
    assert_eq!(
        CooldownPolicy::Exponential {
            base_ms: 100,
            factor: 1,
            max_ms: 100_000
        }
        .cooldown_ms(u32::MAX),
        100
    );
    assert_eq!(
        CooldownPolicy::Exponential {
            base_ms: 0,
            factor: 5,
            max_ms: 1000
        }
        .cooldown_ms(u32::MAX),
        0
    );
}
#[test]
fn manifest_mutation_and_schema_declared() {
    let m = serde_json::to_value(organelle().manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        let want = if ["available", "state", "trace"].contains(&c["op"].as_str().unwrap()) {
            "read_only"
        } else {
            "write"
        };
        assert_eq!(c["mutation_class"], json!(want), "{c}");
    }
    let s = m.to_string();
    for needle in ["invisible", "retry", "cooldown"] {
        assert!(s.contains(needle), "missing {needle}: {s}");
    }
}
#[test]
fn cli_duplicate_keys_rejected() {
    use std::io::Write;
    let exe = std::env::current_exe().unwrap();
    let bin = exe
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("ref-breaker-quota");
    for payload in [
        "{\"op\":\"state\",\"\\u006fp\":\"state\",\"input\":{\"now_ms\":0}}",
        "{\"op\":\"state\",\"input\":{\"now_ms\":0,\"\\u006eow_ms\":0}}",
    ] {
        let mut child = std::process::Command::new(&bin)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap_or_else(|e| panic!("spawn {}: {e}", bin.display()));
        child
            .stdin
            .take()
            .unwrap()
            .write_all(payload.as_bytes())
            .unwrap();
        let out = child.wait_with_output().unwrap();
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success() && err.contains("duplicate"), "{err}");
    }
}
