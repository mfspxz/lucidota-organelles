use ref_percyphon::{handle_op, manifest};
use serde_json::json;
fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-percyphon"))
        .args(args)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let data = input.to_vec();
    let writer = std::thread::spawn(move || {
        let _ = stdin.write_all(&data);
    });
    let out = child.wait_with_output().unwrap();
    let _ = writer.join();
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}
fn binary_bundle(valid_env: &[u8], op: &str) {
    let mut big = vec![b' '; 17 * 1024 * 1024];
    big.extend_from_slice(valid_env);
    let (ok, _o, err) = run_bin(&[], &big);
    assert!(!ok && err.contains("stdin"), "unbounded stdin accepted");
    let (ok, _o, err) = run_bin(&[], br#"{"op":42,"input":{}}"#);
    assert!(!ok && err.contains("envelope"), "mistyped op: {err}");
    let missing = ["{\"op\":\"", op, "\"}"].concat();
    let (ok, _o, err) = run_bin(&[], missing.as_bytes());
    assert!(!ok && err.contains("envelope"), "missing input: {err}");
    let mut extra = valid_env.to_vec();
    extra.pop();
    extra.extend_from_slice(br#","evil":1}"#);
    assert!(!run_bin(&[], &extra).0, "extra envelope field accepted");
    assert!(
        !run_bin(&["--bogus"], valid_env).0,
        "unknown CLI arg ignored"
    );
    assert!(
        !run_bin(&["--manifest", "extra"], b"").0,
        "--manifest extra accepted"
    );
    let (ok, out, _e) = run_bin(&["--manifest"], b"");
    assert!(ok && out.contains("\"name\""), "{out}");
    assert!(run_bin(&[], valid_env).0, "valid envelope refused");
}
fn manifest_file_current(file: &str) {
    let path = format!("{}/manifests/{file}", env!("CARGO_MANIFEST_DIR"));
    let on_disk: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(
        on_disk,
        serde_json::to_value(manifest()).unwrap(),
        "manifest file stale"
    );
}
fn schema(c: usize, prop: &str) -> serde_json::Value {
    manifest().contracts[c].input_schema["properties"][prop].clone()
}

#[test]
fn valid_semantics_preserved_wave112() {
    let v = handle_op("expansion", &json!({"seed":"s"})).unwrap();
    assert_eq!(v["expansion"].as_array().unwrap().len(), 8);
    let v = handle_op("scaffold", &json!({"villagers":[],"fluid_slots":0})).unwrap();
    assert_eq!(v["seed"], "lucidota-villager-baseline");
    assert_eq!(v["slot_count"], json!(29));
}
#[test]
fn manifest_file_and_schema_bounds_current_wave112() {
    manifest_file_current("percyphon.v1.json");
    assert_eq!(schema(0, "villagers")["items"]["type"], json!("string"));
    assert_eq!(schema(0, "villagers")["items"]["maxLength"], json!(4096));
    assert_eq!(schema(0, "fluid_slots")["maximum"], json!(100000));
    assert_eq!(schema(0, "fluid_slots")["default"], json!(100));
    assert_eq!(schema(1, "top_k")["default"], json!(5000));
    assert_eq!(schema(2, "seed")["minLength"], json!(1));
    assert_eq!(schema(2, "n")["default"], json!(8));
    assert_eq!(schema(4, "source")["default"], json!("Runtime"));
}
#[test]
fn binary_surface_bounded_wave112() {
    binary_bundle(
        br#"{"op":"expansion","input":{"seed":"s","n":2}}"#,
        "expansion",
    );
}
#[test]
fn identity_lookalikes_wave112() {
    // Bidi/invisible lookalikes were accepted as distinct identities
    // (clean() rejected only controls); matrix villagers skipped clean.
    for bad in ["a\u{202e}", "a\u{feff}", "a\u{200b}"] {
        assert!(
            handle_op("relevance", &json!({"seed":bad})).is_err(),
            "{bad:?}"
        );
        assert!(
            handle_op("curator", &json!({"seeds":[bad]})).is_err(),
            "{bad:?}"
        );
        assert!(
            handle_op("scaffold", &json!({"villagers":[bad],"fluid_slots":0})).is_err(),
            "{bad:?}"
        );
        assert!(
            handle_op("matrix_summary", &json!({"villagers":[bad]})).is_err(),
            "{bad:?}"
        );
    }
}
#[test]
fn wrath_shield_overflow_no_panic_wave112() {
    // (wrath*100) as i64 saturates at i64::MAX, then base+spread-1
    // overflowed (panic in debug, wrap in release).
    let v = handle_op(
        "scaffold",
        &json!({"villagers":["a"],"fluid_slots":1,
        "psyche_wrath_velocity":1e18,"psyche_forensic_shield_ratio":-1e18}),
    )
    .unwrap();
    for s in v["slots"].as_array().unwrap() {
        let t = s["ternary_offset"].as_i64().unwrap();
        assert!((-1..=1).contains(&t), "{s}");
    }
}
#[test]
fn caps_and_truncation_disclosed_wave112() {
    // Expansion cap ignored the ":expand:{i}" suffix: 100-char seed x
    // 100000 produced 11288890 chars under a 10000000 cap.
    let e = handle_op("expansion", &json!({"seed":"x".repeat(100),"n":100000})).unwrap_err();
    assert!(e.message.contains("expansion"), "{}", e.message);
    // Scaffold hashed the joined seed once per slot with no work cap.
    let villagers: Vec<String> = (0..200)
        .map(|i| format!("v{i:04}{}", "x".repeat(3995)))
        .collect();
    let e = handle_op(
        "scaffold",
        &json!({"villagers":villagers,"fluid_slots":100}),
    )
    .unwrap_err();
    assert!(e.message.contains("work"), "{}", e.message);
    // >5000 villagers/seeds were silently truncated.
    let many: Vec<String> = (0..5001).map(|i| format!("v{i}")).collect();
    let v = handle_op("scaffold", &json!({"villagers":many,"fluid_slots":0})).unwrap();
    assert_eq!(
        v["truncated"],
        json!(true),
        "scaffold truncation undisclosed"
    );
    let many: Vec<String> = (0..5001).map(|i| format!("v{i}")).collect();
    let v = handle_op("matrix_summary", &json!({"villagers":many})).unwrap();
    assert_eq!(v["truncated"], json!(true), "matrix truncation undisclosed");
    let many: Vec<String> = (0..5001).map(|i| format!("v{i}")).collect();
    let v = handle_op("curator", &json!({"seeds":many})).unwrap();
    assert_eq!(v["ranked"].as_array().unwrap().len(), 5000);
    assert_eq!(
        v["truncated"],
        json!(true),
        "curator truncation undisclosed"
    );
    let v = handle_op("curator", &json!({"seeds":["a","b"]})).unwrap();
    assert_eq!(v["truncated"], json!(false));
}
