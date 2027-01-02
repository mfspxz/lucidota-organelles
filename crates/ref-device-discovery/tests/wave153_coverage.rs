//! Wave153 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use organelle_host::{CallContext, HostRef, OrganelleError};
use ref_device_discovery::{
    build_advertisement, organelle, select_device, sign_advertisement, verify_advertisement,
    ComputeDevice, DeviceKind, DiscoveryReport, ProbeResult,
};
use ref_keystore::{KeyRole, Keystore};
use serde_json::{json, Map, Value};
struct DummyHost;
impl HostRef for DummyHost {
    fn call_organelle(
        &self,
        _a: &str,
        _b: &str,
        _c: &str,
        _d: &str,
        _e: Value,
    ) -> Result<Value, OrganelleError> {
        Err(OrganelleError::failed("dummy"))
    }
    fn approve_write_path(&self, _raw: &str) -> Result<std::path::PathBuf, OrganelleError> {
        Err(OrganelleError::denied("dummy"))
    }
    fn approve_egress(&self, _url: &str) -> Result<(), OrganelleError> {
        Err(OrganelleError::denied("dummy"))
    }
}
fn handle(op: &str, input: Value) -> Result<Value, OrganelleError> {
    organelle().handle(&CallContext::new("wave153", vec![]), &DummyHost, op, input)
}
fn msg(op: &str, v: Value) -> String {
    handle(op, v).unwrap_err().message
}
fn has(m: &str, a: &str, b: &str) {
    assert!(m.contains(a) && m.contains(b), "{m}");
}
fn dev(id: &str, kind: DeviceKind, name: &str) -> ComputeDevice {
    let mut caps = Map::new();
    caps.insert("cores".into(), json!(4));
    ComputeDevice {
        id: id.into(),
        kind,
        name: name.into(),
        capabilities: caps,
    }
}
fn report() -> DiscoveryReport {
    let cpu = dev("cpu-0", DeviceKind::Cpu, "Fixture CPU");
    let gpu = dev("gpu-0", DeviceKind::Gpu, "Fixture GPU");
    DiscoveryReport {
        hostname: "fixture".into(),
        os: "linux".into(),
        arch: "x86_64".into(),
        probed_unix: 1_700_000_000,
        devices: vec![cpu, gpu.clone()],
        accelerators: vec![gpu],
        accelerator_probes: vec![ProbeResult {
            probe: "tool_on_path".into(),
            target: "rocm-smi".into(),
            found: false,
        }],
    }
}
fn signed_body(mutate: impl Fn(&mut Value)) -> Value {
    let ks = Keystore::create("wave153-passphrase").unwrap();
    let mut body = build_advertisement(&report());
    mutate(&mut body);
    sign_advertisement(&body, &ks, KeyRole::Personal).unwrap()
}
#[test]
fn valid_semantics_preserved_wave153() {
    let v = handle("discover", json!({})).unwrap();
    assert_eq!(v["devices"][0]["id"], json!("cpu-0"));
    assert_eq!(
        handle("request_device", json!({"kind":"cpu"})).unwrap()["id"],
        json!("cpu-0")
    );
    assert_eq!(
        select_device(&report(), DeviceKind::Gpu).unwrap().id,
        "gpu-0"
    );
    let ks = Keystore::create("wave153-passphrase").unwrap();
    let signed =
        sign_advertisement(&build_advertisement(&report()), &ks, KeyRole::Personal).unwrap();
    let v = verify_advertisement(&signed).unwrap();
    assert_eq!(v.devices.len(), 2);
    assert_eq!(v.accelerators.len(), 1);
}
#[test]
fn extended_invisibles_echo_and_rejection() {
    let bad = format!("x\u{e0100}\u{3164}\u{2800}{}", "y".repeat(100));
    let e = handle(&bad, json!({})).unwrap_err();
    assert!(
        !e.message.contains('\u{e0100}')
            && !e.message.contains('\u{3164}')
            && !e.message.contains('\u{2800}'),
        "leaked {:?}",
        e.message
    );
    assert!(e.message.contains('\u{2026}'), "no marker {}", e.message);
    assert!(e.message.contains("unknown op"), "{}", e.message);
    let m = msg("discover", json!({"bogus\u{e0100}":1}));
    assert!(!m.contains('\u{e0100}') && m.contains("bogus"), "{m}");
    has(
        &msg("request_device", json!({"kind":"cpu\u{e0100}"})),
        "kind",
        "invisible",
    );
    has(
        &msg("advertise", json!({"path":"/tmp/a\u{3164}"})),
        "path",
        "invisible",
    );
    let s = signed_body(|b| b["devices"][0]["name"] = json!("a\u{e0100}"));
    assert!(
        verify_advertisement(&s).is_err(),
        "invisible device name verified"
    );
}
#[test]
fn missing_null_mistyped_distinct() {
    has(&msg("request_device", json!({})), "kind", "missing");
    has(&msg("request_device", json!({"kind":null})), "kind", "null");
    has(&msg("request_device", json!({"kind":7})), "kind", "number");
    has(&msg("advertise", json!({})), "path", "missing");
    has(&msg("advertise", json!({"path":null})), "path", "null");
    has(&msg("advertise", json!({"path":7})), "path", "number");
}
#[test]
fn non_object_and_core_probes_validated() {
    for (v, word) in [
        (json!([]), "array"),
        (json!(null), "null"),
        (json!("x"), "string"),
        (json!(1), "number"),
        (json!(true), "boolean"),
    ] {
        let e = handle("discover", v).unwrap_err();
        assert!(
            e.message.contains("object") && e.message.contains(word),
            "{word}: {}",
            e.message
        );
    }
    // accelerator_probes was entirely unvalidated in verify_advertisement.
    for bad in [
        json!("junk"),
        json!([null]),
        json!([{"probe":"tool_on_path","target":"rocm-smi"}]),
        json!([{"probe":"tool_on_path","target":"rocm-smi","found":"no"}]),
        json!([{"probe":"tool_on_path","target":"rocm-smi","found":false,"extra":1}]),
        json!([{"probe":"tool_on_path","target":"rocm-smi","found":false},
                       {"probe":"tool_on_path","target":"rocm-smi","found":true}]),
    ] {
        let s = signed_body(|b| b["accelerator_probes"] = bad.clone());
        assert!(
            verify_advertisement(&s).is_err(),
            "bad probes verified: {bad}"
        );
    }
    let s = signed_body(|_| {});
    assert!(verify_advertisement(&s).is_ok());
}
#[test]
fn manifest_mutation_and_schema_declared() {
    let m = serde_json::to_value(organelle().manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        let want = if c["op"] == json!("advertise") {
            "write"
        } else {
            "read_only"
        };
        assert_eq!(c["mutation_class"], json!(want), "{c}");
    }
    let s = m.to_string();
    for needle in [
        "kind cpu|gpu",
        "path non-blank unpadded <=4096 no invisible/control",
        "accelerator_probes exact probe/target/found entries",
    ] {
        assert!(s.contains(needle), "missing {needle}: {s}");
    }
}
#[test]
fn cli_duplicate_keys_rejected() {
    let dir = std::env::temp_dir().join(format!("wave153-dd-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for (name, text) in [
        ("dup.json", r#"{"format":"x","format":"x"}"#),
        ("dup2.json", r#"{"host":{"hostname":"a","hostname":"a"}}"#),
    ] {
        let p = dir.join(name);
        std::fs::write(&p, text).unwrap();
        let out = std::process::Command::new(env!("CARGO_BIN_EXE_device-advertise"))
            .args(["verify", p.to_str().unwrap()])
            .output()
            .unwrap();
        assert!(!out.status.success());
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(err.contains("duplicate"), "{err}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
