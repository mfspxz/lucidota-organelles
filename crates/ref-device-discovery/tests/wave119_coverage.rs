use ref_device_discovery::{
    build_advertisement, organelle, select_device, sign_advertisement, verify_advertisement,
    ComputeDevice, DeviceKind, DiscoveryReport,
};
use ref_keystore::{KeyRole, Keystore};
use serde_json::{json, Map, Value};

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
        accelerator_probes: vec![],
    }
}
fn signed_body(mutate: impl Fn(&mut Value)) -> Value {
    let ks = Keystore::create("wave119-passphrase").unwrap();
    let mut body = build_advertisement(&report());
    mutate(&mut body);
    sign_advertisement(&body, &ks, KeyRole::Personal).unwrap()
}

#[test]
fn valid_semantics_preserved_wave119() {
    let r = report();
    assert_eq!(select_device(&r, DeviceKind::Gpu).unwrap().id, "gpu-0");
    let ks = Keystore::create("wave119-passphrase").unwrap();
    let signed = sign_advertisement(&build_advertisement(&r), &ks, KeyRole::Personal).unwrap();
    let v = verify_advertisement(&signed).unwrap();
    assert_eq!(v.devices.len(), 2);
    assert_eq!(v.accelerators.len(), 1);
}

#[test]
fn manifest_schema_bounds_wave119() {
    let m = organelle().manifest();
    let adv = m.contracts.iter().find(|c| c.op == "advertise").unwrap();
    assert_eq!(
        adv.input_schema["properties"]["path"]["minLength"],
        json!(1)
    );
    assert_eq!(
        adv.input_schema["properties"]["path"]["maxLength"],
        json!(4096)
    );
    let req = m
        .contracts
        .iter()
        .find(|c| c.op == "request_device")
        .unwrap();
    assert_eq!(
        req.input_schema["properties"]["kind"]["enum"],
        json!(["cpu", "gpu"])
    );
    for c in &m.contracts {
        assert_eq!(
            c.input_schema["additionalProperties"],
            json!(false),
            "{}",
            c.op
        );
    }
}

#[test]
fn identity_invisibles_rejected_wave119() {
    for bad in ["a\u{202e}b", "a\u{200b}b", "a\u{feff}b", "a\u{2060}b"] {
        let s = signed_body(|b| b["devices"][0]["name"] = json!(bad));
        assert!(
            verify_advertisement(&s).is_err(),
            "device name {bad:?} accepted"
        );
        let s = signed_body(|b| b["devices"][0]["id"] = json!(bad));
        assert!(
            verify_advertisement(&s).is_err(),
            "device id {bad:?} accepted"
        );
    }
}

#[test]
fn verify_accelerator_and_host_consistency_wave119() {
    // Duplicate accelerator entries.
    let s = signed_body(|b| {
        let a = b["accelerators"][0].clone();
        b["accelerators"] = json!([a.clone(), a]);
    });
    assert!(
        verify_advertisement(&s).is_err(),
        "duplicate accelerator accepted"
    );
    // Accelerator entry disagreeing with the device entry (name/caps).
    let s = signed_body(|b| b["accelerators"][0]["name"] = json!("Other GPU"));
    assert!(
        verify_advertisement(&s).is_err(),
        "mismatched accelerator accepted"
    );
    // No devices at all.
    let s = signed_body(|b| {
        b["devices"] = json!([]);
        b["accelerators"] = json!([]);
    });
    assert!(
        verify_advertisement(&s).is_err(),
        "empty device list accepted"
    );
    // Mistyped / extra host fields.
    let s = signed_body(|b| b["host"]["hostname"] = json!(42));
    assert!(
        verify_advertisement(&s).is_err(),
        "mistyped hostname accepted"
    );
    let s = signed_body(|b| b["host"]["surprise"] = json!(true));
    assert!(
        verify_advertisement(&s).is_err(),
        "extra host field accepted"
    );
    let s = signed_body(|b| b["host"]["probed_unix"] = json!("yesterday"));
    assert!(
        verify_advertisement(&s).is_err(),
        "mistyped probed_unix accepted"
    );
}

#[test]
fn binary_verify_bounded_wave119() {
    let dir = std::env::temp_dir().join(format!("wave119-dd-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let big = dir.join("big.json");
    std::fs::write(&big, vec![b' '; 17 * 1024 * 1024]).unwrap();
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_device-advertise"))
        .args(["verify", big.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("16MiB"), "unbounded verify read: {err}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn select_device_inconsistent_report_wave119() {
    // GPU present in devices but not in the accelerator list.
    let mut r = report();
    r.accelerators = vec![];
    assert!(
        select_device(&r, DeviceKind::Gpu).is_err(),
        "unlisted gpu selected"
    );
    // Duplicate device ids.
    let mut r = report();
    r.devices.push(dev("cpu-0", DeviceKind::Cpu, "Second CPU"));
    assert!(
        select_device(&r, DeviceKind::Cpu).is_err(),
        "duplicate ids selected"
    );
    // Unclean identity on the selected device.
    let mut r = report();
    r.devices[0].name = "a\u{202e}b".into();
    assert!(
        select_device(&r, DeviceKind::Cpu).is_err(),
        "bidi name selected"
    );
}
