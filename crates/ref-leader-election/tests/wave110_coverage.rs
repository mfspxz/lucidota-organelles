use ref_leader_election::{handle_op, manifest};
use serde_json::json;
fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-leader-election"))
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

#[test]
fn valid_semantics_preserved_wave110() {
    let o = handle_op("broadcast", &json!({"phase":4,"step":2})).unwrap();
    assert_eq!(o["p"], json!(0.25));
    let o = handle_op(
        "mis",
        &json!({"graph":{"0":[1],"1":[0,2],"2":[1,3],"3":[2,4],"4":[3]},"seed":42}),
    )
    .unwrap();
    assert_eq!(o["leaders"], json!([0, 2, 4]));
}
#[test]
fn manifest_file_and_schema_bounds_current_wave110() {
    manifest_file_current("leader-election.v1.json");
    let c = manifest().contracts;
    assert_eq!(
        c[0].input_schema["properties"]["phase"]["minimum"],
        json!(1)
    );
    assert_eq!(c[0].input_schema["properties"]["step"]["minimum"], json!(1));
    assert_eq!(
        c[1].input_schema["properties"]["graph"]["additionalProperties"]["items"]["type"],
        json!("integer")
    );
    assert_eq!(
        c[1].input_schema["properties"]["phases"]["default"],
        json!(8)
    );
}
#[test]
fn binary_surface_bounded_wave110() {
    binary_bundle(
        br#"{"op":"broadcast","input":{"phase":4,"step":2}}"#,
        "broadcast",
    );
}
#[test]
fn graph_key_length_prescan_wave110() {
    // Oversized node-id key was parsed/scanned before any length cap.
    let big = "1".repeat(4097);
    let mut g = serde_json::Map::new();
    g.insert(big, json!([]));
    let e = handle_op("mis", &json!({"graph":g,"seed":1})).unwrap_err();
    assert!(e.message.contains("20"), "{}", e.message);
}
#[test]
fn node_id_integer_identity_wave110() {
    // Node ids beyond 2^53-1 were echoed in leaders, where JSON-number
    // consumers cannot distinguish neighbours.
    assert!(handle_op("mis", &json!({"graph":{"9007199254740993":[]},"seed":1})).is_err());
    assert!(handle_op(
        "mis",
        &json!({"graph":{"0":[9007199254740993i64],
        "9007199254740993":[0]},"seed":1})
    )
    .is_err());
}
#[test]
fn work_budget_counts_table_scans_wave110() {
    // Star 2000 nodes / ~4000 adjacency entries, phases 1024: old budget
    // (nodes+edges)*phases = 6.1M passed, but per-phase PyIntSet table
    // scans (capacity >> used) plus iter allocations are several times
    // that. Budget must count them.
    let mut g = serde_json::Map::new();
    let leaves: Vec<i64> = (1..2000).collect();
    g.insert("0".to_string(), json!(leaves));
    for i in 1..2000 {
        g.insert(i.to_string(), json!([0]));
    }
    let e = handle_op("mis", &json!({"graph":g,"seed":1,"phases":1024})).unwrap_err();
    assert!(e.message.contains("work"), "{}", e.message);
}
