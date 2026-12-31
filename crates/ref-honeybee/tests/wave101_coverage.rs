//! Wave101 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_honeybee::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-honeybee"))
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
    let missing = format!(r#"{{"op":"{op}"}}"#);
    let (ok, _o, err) = run_bin(&[], missing.as_bytes());
    assert!(!ok && err.contains("envelope"), "missing input: {err}");
    let mut extra = valid_env.to_vec();
    extra.pop();
    extra.extend_from_slice(br#","evil":1}"#);
    let (ok, _o, _e) = run_bin(&[], &extra);
    assert!(!ok, "extra envelope field accepted");
    let (ok, _o, _e) = run_bin(&["--bogus"], valid_env);
    assert!(!ok, "unknown CLI arg ignored");
    let (ok, _o, _e) = run_bin(&["--manifest", "extra"], b"");
    assert!(!ok, "--manifest with extra arg accepted");
    let (ok, out, _e) = run_bin(&["--manifest"], b"");
    assert!(ok && out.contains("\"name\""), "{out}");
    let (ok, _out, _e) = run_bin(&[], valid_env);
    assert!(ok, "valid envelope refused");
}
fn echo_bundle(op: &str, mut v: serde_json::Value) {
    let big = "x".repeat(100_000) + "\u{202e}\u{200b}";
    let e = handle_op(&big, &json!({})).unwrap_err();
    assert!(
        e.message.len() <= 200 && !e.message.contains('\u{202e}'),
        "op echo unbounded/unmasked"
    );
    v[big] = json!(1);
    let e = handle_op(op, &v).unwrap_err();
    assert!(
        e.message.len() <= 200 && !e.message.contains('\u{202e}'),
        "field echo unbounded/unmasked"
    );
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
fn valid_semantics_preserved_wave101() {
    let o = handle_op("update", &json!({"store":10,"inflow":[5],"outflow":[3]})).unwrap();
    assert_eq!(o["store"], json!(12.0));
    assert_eq!(o["delta"], json!(2.0));
    assert_eq!(o["dance_duration"], json!(3.0));
    let d = handle_op("dance", &json!({"delta_store":-5})).unwrap();
    assert_eq!(d["dance_duration"], json!(0.0));
}
#[test]
fn error_echoes_bounded_and_masked_wave101() {
    echo_bundle("dance", json!({"delta_store":1}));
}
#[test]
fn manifest_file_and_schema_bounds_current_wave101() {
    manifest_file_current("honeybee.v1.json");
    let c = manifest().contracts;
    assert_eq!(
        c[0].input_schema["properties"]["inflow"]["maxItems"],
        json!(1000000)
    );
    assert_eq!(
        c[0].input_schema["properties"]["inflow"]["items"]["minimum"],
        json!(0)
    );
    assert_eq!(
        c[1].input_schema["properties"]["limit"]["minimum"],
        json!(0)
    );
}
#[test]
fn binary_surface_bounded_wave101() {
    binary_bundle(br#"{"op":"dance","input":{"delta_store":2}}"#, "dance");
}
#[test]
fn flow_cap_not_masked_by_other_flow_wave101() {
    // Inflow was converted before the outflow cap was checked, so a
    // mistyped inflow element masked the outflow cap error.
    let e = handle_op(
        "update",
        &json!({"store":0,"inflow":["x"],"outflow":vec![0.0; 1_000_001]}),
    )
    .unwrap_err();
    assert!(e.message.contains("outflow exceeds"), "{}", e.message);
    let e = handle_op(
        "update",
        &json!({"store":0,"inflow":vec![0.0; 1_000_001],"outflow":["x"]}),
    )
    .unwrap_err();
    assert!(e.message.contains("inflow exceeds"), "{}", e.message);
}
#[test]
fn dance_negative_zero_normalized_wave101() {
    // base=-0, gain*delta=-0: clamp preserved -0.0 in the output JSON
    // while store/delta were already normalised.
    let d = handle_op(
        "dance",
        &json!({"delta_store":-0.0,"base":-0.0,"gain":1.0,"limit":10.0}),
    )
    .unwrap();
    assert!(!d.to_string().contains("-0"), "negative zero leaked: {d}");
    assert_eq!(d["dance_duration"], json!(0.0));
}
