//! nim296 row 9 wire/production-E2E (night lane V): production
//! RoleStateOracle/GovernAuthorizer implementations
//! (FileRoleStateOracle/FileGovernAuthorizer) wired through the
//! production composition root (`typed_dispatcher_with`, the env
//! wrapper's core), driving real th.sha256 dispatch. Live
//! revocation (file re-read per call), govern gate denial,
//! unknown caller, malformed state fail-closed, denial receipts,
//! restart with same state files. Exchange D1/govern() remain
//! unreachable residuals — not claimed here.
use organelle_composition::typed_dispatcher_with;
use organelle_host::Host;
use organelle_typed::InvocationEnvelope;
use serde_json::json;
use std::path::PathBuf;

fn write(path: &PathBuf, v: &serde_json::Value) {
    std::fs::write(path, v.to_string()).unwrap();
}

fn dispatch(
    d: &organelle_typed::TypedDispatcher,
    caller: &str,
) -> Result<organelle_typed::TypedCallOk, organelle_typed::TypedDispatchError> {
    d.dispatch(InvocationEnvelope::native(
        caller,
        "th",
        "sha256",
        json!({"text": "abc"}),
    ))
}

#[test]
fn row9_production_oracle_govern_wire_revocation_restart() {
    let root = std::env::temp_dir().join(format!("row9-lane-v-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let roles = root.join("roles.json");
    let policy = root.join("govern.json");
    write(
        &roles,
        &json!({"version": 1, "callers": {
            "alice": {"roles": ["operator"], "revoked": false, "allow": ["th.*"], "deny": []},
            "mallory": {"roles": [], "revoked": true, "allow": ["*"], "deny": []}
        }}),
    );
    write(
        &policy,
        &json!({"version": 1, "allow_capabilities": ["th.sha256"],
        "deny_capabilities": [], "deny_callers": [],
        "allowed_data_classes": ["public"], "max_spend_authority": 0}),
    );

    let host = Host::new();
    let d = typed_dispatcher_with(host.clone(), Some(roles.clone()), Some(policy.clone()))
        .expect("production dispatcher with row9 seams");
    assert!(d.has_oracle() && d.has_govern());
    assert!(d.oracle_name().unwrap().contains("file-role-state"));
    assert!(d.govern_name().unwrap().contains("file-govern-policy"));

    // Allow path: real typed dispatch, known vector.
    let ok = dispatch(&d, "alice").expect("alice allowed by oracle+govern");
    assert_eq!(
        ok.output["hex"],
        json!("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
    );

    // Revoked + unknown callers denied pre-host, denial receipt resolvable.
    for caller in ["mallory", "nobody"] {
        let err = dispatch(&d, caller).unwrap_err();
        assert_eq!(err.verdict(), "Denied", "{caller}: {err}");
        let rid = err.receipt_id();
        assert!(!rid.is_empty());
        assert!(d.denial_receipt(&rid).is_some(), "denial receipt resolves");
    }

    // Live revocation: same dispatcher, file change effective next call
    // (TOCTOU closure — no restart, no cached allow).
    write(
        &roles,
        &json!({"version": 1, "callers": {
            "alice": {"roles": ["operator"], "revoked": true, "allow": ["th.*"], "deny": []}
        }}),
    );
    let err = dispatch(&d, "alice").unwrap_err();
    assert_eq!(err.verdict(), "Denied");
    assert!(err.to_string().contains("revoked"), "{err}");
    // Restore: allowed again on the same dispatcher.
    write(
        &roles,
        &json!({"version": 1, "callers": {
            "alice": {"roles": ["operator"], "revoked": false, "allow": ["th.*"], "deny": []}
        }}),
    );
    dispatch(&d, "alice").expect("un-revoked live");

    // Govern gate: capability removed from allow list -> named gate denial.
    write(
        &policy,
        &json!({"version": 1, "allow_capabilities": ["tc.commit"],
        "allowed_data_classes": ["public"], "max_spend_authority": 0}),
    );
    let err = dispatch(&d, "alice").unwrap_err();
    assert_eq!(err.verdict(), "Denied");
    assert!(err.to_string().contains("capability-not-allowed"), "{err}");
    write(
        &policy,
        &json!({"version": 1, "allow_capabilities": ["th.sha256"],
        "allowed_data_classes": ["public"], "max_spend_authority": 0}),
    );
    dispatch(&d, "alice").expect("govern restored live");

    // Malformed live state fail-closed (never falls back to allow).
    std::fs::write(&roles, "{not json").unwrap();
    let err = dispatch(&d, "alice").unwrap_err();
    assert_eq!(
        err.verdict(),
        "Failed",
        "oracle unavailable fail-closed: {err}"
    );
    // Missing file likewise.
    std::fs::remove_file(&roles).unwrap();
    assert!(dispatch(&d, "alice").is_err());
    // Startup refusal on malformed configured state.
    std::fs::write(&roles, json!({"version": 99, "callers": {}}).to_string()).unwrap();
    assert!(
        typed_dispatcher_with(Host::new(), Some(roles.clone()), None).is_err(),
        "bad version refused at construction"
    );

    // Restart: fresh host+dispatcher over the same state files.
    write(
        &roles,
        &json!({"version": 1, "callers": {
            "alice": {"roles": ["operator"], "revoked": false, "allow": ["th.*"], "deny": []}
        }}),
    );
    let d2 = typed_dispatcher_with(Host::new(), Some(roles.clone()), Some(policy.clone()))
        .expect("restart dispatcher");
    let ok2 = dispatch(&d2, "alice").expect("allowed after restart");
    assert_eq!(
        ok2.output["hex"], ok.output["hex"],
        "same output across restart"
    );
    // Mutation: different input, different digest (negative control).
    let ok3 = d2
        .dispatch(InvocationEnvelope::native(
            "alice",
            "th",
            "sha256",
            json!({"text": "abd"}),
        ))
        .unwrap();
    assert_ne!(ok3.output["hex"], ok.output["hex"]);

    let _ = std::fs::remove_dir_all(&root);
}
