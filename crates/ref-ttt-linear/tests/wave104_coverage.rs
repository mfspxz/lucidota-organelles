//! Wave104 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_ttt_linear::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-ttt-linear"))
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
fn valid_semantics_preserved_wave104() {
    let o = handle_op("loss", &json!({"W":[[1,2],[3,4]],"x":[1,1]})).unwrap();
    assert_eq!(o["loss"], json!(40.0));
    let g = handle_op("grad", &json!({"W":[[0]],"x":[2],"target":[1]})).unwrap();
    assert_eq!(g["grad"], json!([[-4.0]]));
    let s = handle_op("sequence", &json!({"W0":[[0]],"x_seq":[[1]],"eta":0.1})).unwrap();
    assert_eq!(s["W_final"], json!([[0.2]]));
    assert!(handle_op("init", &json!({})).is_err());
}
#[test]
fn error_echoes_bounded_and_masked_wave104() {
    echo_bundle("loss", json!({"W":[[1]],"x":[1]}));
}
#[test]
fn manifest_file_and_schema_bounds_current_wave104() {
    manifest_file_current("ttt-linear.v1.json");
    let c = manifest().contracts;
    assert_eq!(
        c[0].input_schema["properties"]["W"]["items"]["items"]["type"],
        json!("number")
    );
    assert_eq!(
        c[0].input_schema["properties"]["x"]["items"]["type"],
        json!("number")
    );
    assert_eq!(
        c[0].input_schema["properties"]["eta"]["default"],
        json!(0.01)
    );
    assert_eq!(
        c[4].input_schema["properties"]["x_seq"]["items"]["items"]["type"],
        json!("number")
    );
}
#[test]
fn binary_surface_bounded_wave104() {
    binary_bundle(br#"{"op":"loss","input":{"W":[[1]],"x":[1]}}"#, "loss");
}
#[test]
fn finite_cancellation_not_lost_wave104() {
    // Products each overflowed to inf while their sum is finite:
    // W.x = 1e308*10 - 1e308*10 = 0 was reported non-finite.
    let o = handle_op(
        "loss",
        &json!({"W":[[1e308,-1e308]],"x":[10,10],"target":[0]}),
    )
    .unwrap();
    assert_eq!(o["loss"], json!(0.0));
    // grad 2*r*xi overflowed in the 2*r step: r=1e308, xi=0.5
    // gives exactly 1e308, was inf.
    let g = handle_op("grad", &json!({"W":[[0]],"x":[0.5],"target":[-1e308]})).unwrap();
    let gv = g["grad"][0][0].as_f64().unwrap();
    assert_eq!(gv, 1e308);
    // Genuine overflow stays rejected.
    assert!(handle_op("loss", &json!({"W":[[1e308]],"x":[10],"target":[0]})).is_err());
}
#[test]
fn sequence_row_shape_checked_before_conversion_wave104() {
    // x_seq row lengths were only checked after converting every
    // element: a 200k-wide row against dim 1 was cloned first.
    let row: Vec<serde_json::Value> = (0..200_000).map(|_| json!(0)).collect();
    let e = handle_op("sequence", &json!({"W0":[[0]],"x_seq":[row],"eta":0})).unwrap_err();
    assert!(e.message.contains("x_seq"), "{}", e.message);
}
