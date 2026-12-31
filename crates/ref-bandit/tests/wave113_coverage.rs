use ref_bandit::{handle_op, manifest, PyRandom};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-bandit"))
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
fn valid_semantics_preserved_wave113() {
    let out = handle_op(
        "update",
        &json!({"policy":{"a":[1.0,1.0]},"updates":[
        {"action_id":"a","reward":0.5},{"action_id":"b","reward":1.0},
        {"action_id":"b","reward":0.0}]}),
    )
    .unwrap();
    assert_eq!(out["policy"]["a"], json!([1.5, 2.0]));
    assert_eq!(out["policy"]["b"], json!([1.0, 2.0]));
    let out = handle_op(
        "select",
        &json!({"actions":["a","b"],
        "policy":{"a":[1.0,1.0],"b":[0.0,0.0]}}),
    )
    .unwrap();
    assert_eq!(out["action_id"], json!("a"));
}
#[test]
fn manifest_file_and_schema_bounds_current_wave113() {
    manifest_file_current("bandit.v1.json");
    assert_eq!(
        schema(0, "updates")["items"]["additionalProperties"],
        json!(false)
    );
    assert_eq!(
        schema(0, "updates")["items"]["properties"]["action_id"]["maxLength"],
        json!(4096)
    );
    assert_eq!(schema(1, "actions")["items"]["type"], json!("string"));
    assert_eq!(
        schema(1, "algorithm")["enum"],
        json!(["linucb", "epsilon_greedy", "thompson"])
    );
    assert_eq!(schema(1, "algorithm")["default"], json!("linucb"));
    assert_eq!(schema(1, "epsilon")["minimum"], json!(0));
    assert_eq!(schema(1, "epsilon")["maximum"], json!(1));
    assert_eq!(schema(1, "epsilon")["default"], json!(0.1));
    assert_eq!(schema(1, "seed")["default"], json!(7));
}
#[test]
fn binary_surface_bounded_wave113() {
    binary_bundle(br#"{"op":"select","input":{"actions":["a"]}}"#, "select");
}
#[test]
fn canonical_identity_wave113() {
    assert!(handle_op("select", &json!({"actions":["a\u{202e}b"]})).is_err());
    assert!(handle_op(
        "select",
        &json!({"actions":["a"],
        "policy":{"a\u{200b}":[0.0,0.0]}})
    )
    .is_err());
    assert!(handle_op(
        "select",
        &json!({"actions":["a"],
        "context":{"u\u{2060}":1}})
    )
    .is_err());
    assert!(handle_op(
        "update",
        &json!({"updates":[
        {"action_id":"a\u{feff}b","reward":1}]})
    )
    .is_err());
}
#[test]
fn update_round_trip_and_identity_budget_wave113() {
    // n=1e9 updated to 1000000001: output policy its own input
    // validation rejects on re-entry.
    assert!(handle_op(
        "update",
        &json!({"policy":{"a":[0.0,1000000000.0]},
        "updates":[{"action_id":"a","reward":1}]})
    )
    .is_err());
    // No total identity budget over updates: 300 x 4000-char actions.
    let updates: Vec<serde_json::Value> = (0..300)
        .map(|i| json!({"action_id": format!("{:04}{}", i, "a".repeat(3996)), "reward": 1}))
        .collect();
    let e = handle_op("update", &json!({"updates": updates})).unwrap_err();
    assert!(e.message.contains("identity"), "{}", e.message);
}
#[test]
fn getrandbits_bounds_wave113() {
    // getrandbits(0) shifted a u32 by 32 (panic in debug); k in
    // 33..64 returned a full 64-bit value exceeding k bits.
    let mut rng = PyRandom::new(7);
    assert_eq!(rng.getrandbits(0), 0);
    let mut fresh = PyRandom::new(7);
    assert_eq!(
        rng.random(),
        fresh.random(),
        "getrandbits(0) consumed draws"
    );
    let mut rng = PyRandom::new(7);
    assert!(rng.getrandbits(40) < (1u64 << 40));
    let mut rng = PyRandom::new(7);
    assert!(rng.getrandbits(64) > 0);
}
