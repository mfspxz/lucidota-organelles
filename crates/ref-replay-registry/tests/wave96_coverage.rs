//! Wave96 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use organelle_host::{CallContext, HostRef, OrganelleError};
use ref_replay_registry::{
    organelle, organelle_with, seal_of, MemoryStore, Registration, Registry, RegistryError,
    Retention, SealScope, Store,
};
use serde_json::json;

struct StubHost;
impl HostRef for StubHost {
    fn call_organelle(
        &self,
        _caller_codon: &str,
        _caller_trace: &str,
        _codon: &str,
        _op: &str,
        _input: serde_json::Value,
    ) -> Result<serde_json::Value, OrganelleError> {
        Err(OrganelleError::new("rejected", "stub"))
    }
    fn approve_write_path(&self, _raw: &str) -> Result<std::path::PathBuf, OrganelleError> {
        Err(OrganelleError::new("rejected", "stub"))
    }
    fn approve_egress(&self, _url: &str) -> Result<(), OrganelleError> {
        Err(OrganelleError::new("rejected", "stub"))
    }
}

fn ctx() -> CallContext {
    CallContext::new("test", vec!["replay.registry".to_string()])
}

#[test]
fn valid_present_replay_scoped_preserved_wave96() {
    let mut r = Registry::new(MemoryStore::new(), Retention::unbounded());
    let s = seal_of(b"wave96");
    assert!(r.present(&s, 100).unwrap().is_first());
    let v = r.present(&s, 200).unwrap();
    assert!(v.is_replay() && v.record().first_seen_ms == 100 && v.record().presentations == 2);
    let scope = SealScope::new("exchange", "alice", "redeem", "digest-1").unwrap();
    assert!(r.present_scoped(&scope, &s, 300).unwrap().is_first());
    assert!(r.present_scoped(&scope, &s, 400).unwrap().is_replay());
    let org = organelle_with(Retention::new(Some(3_600_000), Some(10_000)).unwrap());
    let out = org
        .handle(
            &ctx(),
            &StubHost,
            "present",
            json!({"seal": s, "now_ms": 100}),
        )
        .unwrap();
    assert_eq!(out["verdict"], "first");
    let out = org.handle(&ctx(), &StubHost, "stats", json!({})).unwrap();
    assert_eq!(out["count"], 1);
}

#[test]
fn scope_identities_canonical_and_deserialize_validated() {
    // Padded/invisible/control/oversize scope fields minted lookalike
    // scopes (replay bypass by invisible caller variant); a
    // deserialized SealScope bypassed new() entirely.
    for bad in [
        "alice ",
        " alice",
        "alice\u{200b}",
        "ali\u{202e}ce",
        "alice\u{0}",
    ] {
        assert!(
            SealScope::new("exchange", bad, "redeem", "d").is_err(),
            "caller {bad:?}"
        );
    }
    assert!(
        SealScope::new("exchange", &"a".repeat(257), "redeem", "d").is_err(),
        "oversize"
    );
    let scope: SealScope = serde_json::from_value(json!({
        "domain": "exchange", "caller": "alice\u{200b}", "purpose": "redeem",
        "artifact_digest": "d"
    }))
    .unwrap();
    assert!(
        scope.bound_key(&seal_of(b"x")).is_err(),
        "deserialized scope bound"
    );
    let mut scope = SealScope::new("exchange", "alice", "redeem", "d").unwrap();
    scope.caller = "alice\u{200b}".into();
    let mut r = Registry::new(MemoryStore::new(), Retention::unbounded());
    assert!(
        r.present_scoped(&scope, &seal_of(b"x"), 1).is_err(),
        "mutated scope presented"
    );
}

#[test]
fn retention_bypass_via_pub_fields_or_deserialize_refused() {
    // Retention::new validates, but pub fields / Deserialize bypassed
    // it: capacity 0 saturated everything, negative TTL swept all.
    let bad = Retention {
        ttl_ms: Some(-5),
        capacity: Some(0),
    };
    let mut r = Registry::new(MemoryStore::new(), bad);
    assert!(
        matches!(
            r.present(&seal_of(b"x"), 1),
            Err(RegistryError::InvalidConfig(_))
        ),
        "invalid retention presented"
    );
    assert!(
        matches!(r.sweep(1), Err(RegistryError::InvalidConfig(_))),
        "invalid retention swept"
    );
    let bad: Retention = serde_json::from_value(json!({"ttl_ms": 0, "capacity": null})).unwrap();
    let mut r = Registry::new(MemoryStore::new(), bad);
    assert!(
        r.present(&seal_of(b"x"), 1).is_err(),
        "deserialized retention presented"
    );
}

#[test]
fn organelle_unknown_fields_and_bounded_op_echo() {
    // Unknown/cross-op fields were ignored: a typo'd scope field fell
    // back to a legacy unscoped presentation; stats accepted garbage.
    let org = organelle();
    let s = seal_of(b"wave96-fields");
    let e = org
        .handle(
            &ctx(),
            &StubHost,
            "present",
            json!({"seal": s, "now_ms": 1, "domian": "exchange"}),
        )
        .unwrap_err();
    assert!(e.message.contains("unknown field"), "{}", e.message);
    assert!(org
        .handle(&ctx(), &StubHost, "stats", json!({"evil": 1}))
        .is_err());
    assert!(org.handle(&ctx(), &StubHost, "stats", json!([])).is_err());
    assert!(
        org.handle(&ctx(), &StubHost, "check", json!({"seal": s, "now_ms": 1}))
            .is_err(),
        "cross-op field accepted"
    );
    let big = "x".repeat(100_000) + "\u{202e}";
    let e = org.handle(&ctx(), &StubHost, &big, json!({})).unwrap_err();
    assert!(
        e.message.len() <= 200 && !e.message.contains('\u{202e}'),
        "op echo"
    );
}

#[test]
fn manifest_schema_closed_and_bounded() {
    // Schemas were open objects: no additionalProperties, seal/now_ms/
    // scope strings unbounded, stats a bare {"type":"object"}.
    let m = organelle().manifest();
    for c in &m.contracts {
        assert_eq!(
            c.input_schema["additionalProperties"],
            json!(false),
            "{} schema open: {}",
            c.op,
            c.input_schema
        );
    }
    let present = &m.contracts[0].input_schema["properties"];
    assert_eq!(
        present["seal"]["maxLength"],
        json!(64),
        "seal bounds: {present}"
    );
    assert_eq!(present["seal"]["pattern"], json!("^[0-9a-fA-F]{64}$"));
    assert_eq!(present["domain"]["maxLength"], json!(256));
    assert_eq!(present["scope_caller"]["maxLength"], json!(256));
    let stats = &m.contracts[3].input_schema;
    assert_eq!(stats["properties"], json!({}), "stats properties: {stats}");
}

#[test]
fn presentations_counter_saturates_not_overflows() {
    // A stored record at u64::MAX presentations panicked (debug) /
    // wrapped to 0 (release) on the next presentation.
    let mut store = MemoryStore::new();
    let s = seal_of(b"wave96-overflow");
    store
        .insert_if_absent(&Registration {
            seal: s.clone(),
            first_seen_ms: 1,
            presentations: u64::MAX,
        })
        .unwrap();
    let mut r = Registry::new(store, Retention::unbounded());
    let v = r.present(&s, 2).unwrap();
    assert!(v.is_replay());
    assert_eq!(v.record().presentations, u64::MAX);
}
