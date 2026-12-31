use organelle_host::{CallContext, Host, HostRef};
use ref_device_discovery::{
    build_advertisement, discover, organelle, select_device, sign_advertisement,
    verify_advertisement, DeviceKind,
};
use ref_keystore::{KeyRole, Keystore};
use serde_json::json;

fn call(
    op: &str,
    input: serde_json::Value,
) -> Result<serde_json::Value, organelle_host::OrganelleError> {
    let host = Host::new();
    let ctx = CallContext::new("wave85", vec![]);
    let href: &dyn HostRef = &*host;
    organelle().handle(&ctx, href, op, input)
}

#[test]
fn valid_discover_and_cpu_preserved() {
    let out = call("discover", json!({})).unwrap();
    assert_eq!(out["devices"][0]["id"], json!("cpu-0"));
    let cpu = call("request_device", json!({"kind": "cpu"})).unwrap();
    assert_eq!(cpu["kind"], json!("cpu"));
}

#[test]
fn defect_open_schemas_and_unknown_fields_ignored() {
    let m = organelle().manifest();
    for c in &m.contracts {
        assert_eq!(
            c.input_schema["additionalProperties"],
            json!(false),
            "{}",
            c.op
        );
        assert!(c.input_schema["properties"].is_object(), "{}", c.op);
    }
    assert!(call("discover", json!({"junk": 1})).is_err());
    assert!(call("discover", json!("junk")).is_err());
    assert!(call("request_device", json!({"kind": "cpu", "junk": 1})).is_err());
}

#[test]
fn defect_unbounded_echo_and_advertise_path_masked() {
    let huge = "x".repeat(100_000);
    let e = call("request_device", json!({"kind": huge.clone()})).unwrap_err();
    assert!(e.message.len() < 256, "{}", e.message.len());
    let e = call(&huge, json!({})).unwrap_err();
    assert!(e.message.len() < 256, "{}", e.message.len());
    // Mistyped/control path was masked by the no-signer denial.
    let e = call("advertise", json!({"path": "a\u{1}b"})).unwrap_err();
    assert_eq!(e.code, "invalid_input", "{}", e.message);
    let e = call("advertise", json!({"path": "p".repeat(100_000)})).unwrap_err();
    assert_eq!(e.code, "invalid_input", "{}", e.message);
}

#[test]
fn defect_verify_accepts_inconsistent_signed_bodies() {
    let ks = Keystore::create("wave85-passphrase").unwrap();
    let report = discover();
    // Wrong version, validly signed.
    let mut body = build_advertisement(&report);
    body["version"] = json!(999);
    let signed = sign_advertisement(&body, &ks, KeyRole::Personal).unwrap();
    assert!(verify_advertisement(&signed).is_err(), "version 999");
    // Unknown top-level field, validly signed.
    let mut body = build_advertisement(&report);
    body["surprise"] = json!(true);
    let signed = sign_advertisement(&body, &ks, KeyRole::Personal).unwrap();
    assert!(verify_advertisement(&signed).is_err(), "unknown field");
    // Duplicate device ids, validly signed.
    let mut body = build_advertisement(&report);
    let dev = body["devices"][0].clone();
    body["devices"] = json!([dev.clone(), dev]);
    let signed = sign_advertisement(&body, &ks, KeyRole::Personal).unwrap();
    assert!(verify_advertisement(&signed).is_err(), "duplicate ids");
    // Accelerator that is not in devices, validly signed.
    let mut body = build_advertisement(&report);
    body["accelerators"] =
        json!([{"id": "gpu-9", "kind": "gpu", "name": "Ghost", "capabilities": {}}]);
    let signed = sign_advertisement(&body, &ks, KeyRole::Personal).unwrap();
    assert!(verify_advertisement(&signed).is_err(), "ghost accelerator");
    // Signature without a role.
    let signed = sign_advertisement(&build_advertisement(&report), &ks, KeyRole::Personal).unwrap();
    let mut no_role = signed.clone();
    no_role["signature"].as_object_mut().unwrap().remove("role");
    assert!(verify_advertisement(&no_role).is_err(), "missing role");
}

#[test]
fn defect_verify_echo_and_noncanonical_hex() {
    let huge = "x".repeat(100_000);
    let e = verify_advertisement(&json!({"format": huge})).unwrap_err();
    assert!(e.len() < 256, "{}", e.len());
    let ks = Keystore::create("wave85-passphrase").unwrap();
    let signed =
        sign_advertisement(&build_advertisement(&discover()), &ks, KeyRole::Personal).unwrap();
    let mut upper = signed.clone();
    let pk = upper["signature"]["pubkey_hex"]
        .as_str()
        .unwrap()
        .to_uppercase();
    upper["signature"]["pubkey_hex"] = json!(pk);
    assert!(
        verify_advertisement(&upper).is_err(),
        "uppercase pubkey hex"
    );
}

#[test]
fn guard_discovery_consistency() {
    let report = discover();
    assert_eq!(
        report.accelerators.len(),
        report
            .devices
            .iter()
            .filter(|d| d.kind == DeviceKind::Gpu)
            .count()
    );
    assert!(select_device(&report, DeviceKind::Cpu).is_ok());
    assert!(report.accelerator_probes.len() >= 5);
}
