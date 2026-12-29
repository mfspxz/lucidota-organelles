//! Shipped binary consumer: emit then verify, tamper refused.
#[test]
fn bin_emit_verify_roundtrip() {
    let dir = std::env::temp_dir().join(format!("dd-bin-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("adv.json");
    let bin = env!("CARGO_BIN_EXE_device-advertise");
    let out = std::process::Command::new(bin)
        .arg("emit")
        .arg(&path)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let out = std::process::Command::new(bin)
        .arg("verify")
        .arg(&path)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(String::from_utf8(out.stdout)
        .unwrap()
        .contains("verified devices="));
    let mut v: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    v["host"]["hostname"] = serde_json::json!("tampered");
    std::fs::write(&path, v.to_string()).unwrap();
    let out = std::process::Command::new(bin)
        .arg("verify")
        .arg(&path)
        .output()
        .unwrap();
    assert!(!out.status.success(), "tampered advertisement verified");
    std::fs::remove_dir_all(&dir).ok();
}
