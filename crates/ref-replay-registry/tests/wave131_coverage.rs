//! Wave131 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use organelle_host::{CallContext, HostRef, OrganelleError};
use ref_replay_registry::{
    organelle, seal_of, MemoryStore, Registration, Registry, Retention, SealScope, Store,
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
fn valid_present_replay_scoped_preserved_wave131() {
    let org = organelle();
    let s = seal_of(b"wave131");
    let out = org
        .handle(
            &ctx(),
            &StubHost,
            "present",
            json!({"seal": s, "now_ms": 100}),
        )
        .unwrap();
    assert_eq!(out["verdict"], "first");
    let out = org
        .handle(
            &ctx(),
            &StubHost,
            "present",
            json!({"seal": s, "now_ms": 200}),
        )
        .unwrap();
    assert_eq!(out["verdict"], "replay");
    assert_eq!(out["record"]["first_seen_ms"], 100);
    let out = org
        .handle(&ctx(), &StubHost, "check", json!({"seal": s}))
        .unwrap();
    assert_eq!(out["presentations"], 2);
}

#[test]
fn extended_invisibles_rejected_and_echo_marked() {
    for bad in ["alice\u{e0100}", "alice\u{3164}", "alice\u{2800}"] {
        assert!(
            SealScope::new("exchange", bad, "redeem", "d").is_err(),
            "{bad:?} accepted as scope caller"
        );
    }
    let org = organelle();
    let op = format!("x\u{e0100}\u{3164}{}", "y".repeat(100));
    let e = org.handle(&ctx(), &StubHost, &op, json!({})).unwrap_err();
    assert!(
        !e.message.contains('\u{e0100}') && !e.message.contains('\u{3164}'),
        "invisible leaked: {:?}",
        e.message
    );
    assert!(e.message.contains('\u{2026}'), "no marker: {}", e.message);
}

#[test]
fn missing_null_mistyped_errors_distinct() {
    let org = organelle();
    let s = seal_of(b"wave131-fields");
    let missing = org
        .handle(&ctx(), &StubHost, "present", json!({"now_ms": 1}))
        .unwrap_err();
    let null = org
        .handle(
            &ctx(),
            &StubHost,
            "present",
            json!({"seal": null, "now_ms": 1}),
        )
        .unwrap_err();
    let mistyped = org
        .handle(
            &ctx(),
            &StubHost,
            "present",
            json!({"seal": 7, "now_ms": 1}),
        )
        .unwrap_err();
    assert!(missing.message.contains("missing"), "{}", missing.message);
    assert!(null.message.contains("null"), "{}", null.message);
    assert!(mistyped.message.contains("number"), "{}", mistyped.message);
    let e = org
        .handle(
            &ctx(),
            &StubHost,
            "present",
            json!({"seal": s, "now_ms": null}),
        )
        .unwrap_err();
    assert!(
        e.message.contains("now_ms") && e.message.contains("null"),
        "{}",
        e.message
    );
    // Partial scope: domain present, purpose null vs missing.
    let e = org
        .handle(
            &ctx(),
            &StubHost,
            "present",
            json!({"seal": s, "now_ms": 1, "domain": "exchange",
                   "scope_caller": "alice", "purpose": null,
                   "artifact_digest": "d"}),
        )
        .unwrap_err();
    assert!(
        e.message.contains("purpose") && e.message.contains("null"),
        "{}",
        e.message
    );
}

#[test]
fn scoped_check_finds_scoped_registration_and_schema_declares_it() {
    // present_scoped registers under the bound key, but check only
    // knew the unscoped seal: a scoped registration was unfindable
    // without presenting (and counting) it again.
    let org = organelle();
    let s = seal_of(b"wave131-scoped");
    let scoped = json!({"seal": s, "now_ms": 100, "domain": "exchange",
                        "scope_caller": "alice", "purpose": "redeem",
                        "artifact_digest": "d1"});
    let out = org
        .handle(&ctx(), &StubHost, "present", scoped.clone())
        .unwrap();
    assert_eq!(out["verdict"], "first");
    let mut check = scoped.clone();
    check.as_object_mut().unwrap().remove("now_ms");
    let out = org.handle(&ctx(), &StubHost, "check", check).unwrap();
    assert_eq!(out["presentations"], 1, "scoped check missed: {out}");
    // Unscoped check still misses it (different registration).
    let out = org
        .handle(&ctx(), &StubHost, "check", json!({"seal": s}))
        .unwrap();
    assert!(out.is_null(), "unscoped check found scoped record: {out}");
    // Direct API too.
    let mut r = Registry::new(MemoryStore::new(), Retention::unbounded());
    let scope = SealScope::new("exchange", "alice", "redeem", "d1").unwrap();
    r.present_scoped(&scope, &s, 100).unwrap();
    assert_eq!(
        r.check_scoped(&scope, &s).unwrap().unwrap().presentations,
        1
    );
    // Schema declares scope fields on check and all-or-none on present.
    let m = org.manifest();
    let check_contract = m.contracts.iter().find(|c| c.op == "check").unwrap();
    assert!(
        check_contract.input_schema["properties"]["domain"].is_object(),
        "check schema lacks scope: {}",
        check_contract.input_schema
    );
    let present = m.contracts.iter().find(|c| c.op == "present").unwrap();
    assert!(
        present.description.contains("all four"),
        "present all-or-none scope undeclared: {}",
        present.description
    );
    for c in &m.contracts {
        assert!(c.mutation_class.is_some(), "{} mutation undeclared", c.op);
    }
}

#[test]
fn caller_and_scope_caller_both_present_rejected() {
    // Legacy `caller` was silently ignored when `scope_caller` was
    // also present: the registration bound a different caller than
    // one of the two stated identities.
    let org = organelle();
    let s = seal_of(b"wave131-caller");
    let e = org
        .handle(
            &ctx(),
            &StubHost,
            "present",
            json!({"seal": s, "now_ms": 1, "domain": "exchange",
                   "scope_caller": "alice", "caller": "mallory",
                   "purpose": "redeem", "artifact_digest": "d"}),
        )
        .unwrap_err();
    assert!(e.message.contains("caller"), "{}", e.message);
    // Legacy caller alone still works.
    let out = org
        .handle(
            &ctx(),
            &StubHost,
            "present",
            json!({"seal": s, "now_ms": 1, "domain": "exchange",
                   "caller": "alice", "purpose": "redeem",
                   "artifact_digest": "d"}),
        )
        .unwrap();
    assert_eq!(out["verdict"], "first");
}

#[test]
fn store_update_absent_record_errors_on_both_backends() {
    // MemoryStore::update inserted an absent record (minting a
    // registration); SqliteStore::update silently no-oped. The trait
    // contract is replace-existing, identical on every backend.
    let record = Registration {
        seal: seal_of(b"wave131-absent"),
        first_seen_ms: 1,
        presentations: 1,
    };
    let mut mem = MemoryStore::new();
    assert!(mem.update(&record).is_err(), "memory update minted record");
    assert_eq!(mem.count().unwrap(), 0);
    #[cfg(feature = "sqlite")]
    {
        let mut sql = ref_replay_registry::SqliteStore::in_memory().unwrap();
        assert!(sql.update(&record).is_err(), "sqlite update no-oped");
        assert_eq!(sql.count().unwrap(), 0);
    }
}
