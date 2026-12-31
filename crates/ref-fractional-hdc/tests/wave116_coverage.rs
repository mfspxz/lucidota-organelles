use ref_fractional_hdc::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-fractional-hdc"))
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
fn valid_semantics_preserved_wave116() {
    let v = handle_op("bind", &json!({"X":[[1,0],[0,0]],"Y":[[0,1],[1,0]]})).unwrap();
    assert_eq!(v["result"], json!([[0.0, 1.0], [1.0, 0.0]]));
    let v = handle_op("similarity", &json!({"X":[[1,0]],"Y":[[1,0]]})).unwrap();
    assert_eq!(v["similarity"], json!(1.0));
}
#[test]
fn manifest_file_and_schema_bounds_current_wave116() {
    manifest_file_current("fractional-hdc.v1.json");
    for c in [0, 4, 7] {
        assert_eq!(schema(c, "X")["minItems"], json!(1), "contract {c}");
    }
    assert_eq!(schema(2, "alpha")["minimum"], json!(-1000000));
    assert_eq!(schema(2, "alpha")["maximum"], json!(1000000));
    assert_eq!(schema(7, "alpha")["minimum"], json!(-1000000));
    assert_eq!(schema(3, "hvs")["minItems"], json!(1));
    assert_eq!(schema(3, "weights")["items"]["type"], json!("number"));
    assert_eq!(schema(5, "codebook")["minItems"], json!(1));
    assert_eq!(schema(6, "items")["minItems"], json!(1));
}
#[test]
fn binary_surface_bounded_wave116() {
    binary_bundle(
        br#"{"op":"similarity","input":{"X":[[1,0]],"Y":[[1,0]]}}"#,
        "similarity",
    );
}
#[test]
fn bundle_cancelling_weights_overflow_wave116() {
    // Near-cancelling weights normalized to ~1e12 each; wi*hv overflowed
    // to inf although the weighted average is 1e308 (normalized [1,0]).
    let v = handle_op(
        "bundle",
        &json!({"hvs":[[[1e308,0.0]],[[1e308,0.0]]],
        "weights":[1.0,-0.999999999999]}),
    )
    .unwrap();
    assert_eq!(v["result"], json!([[1.0, 0.0]]), "{v}");
}
#[test]
fn encode_sequence_overflow_before_normalize_wave116() {
    // bind(item,pos) overflowed to inf before bundle normalization,
    // although the normalized encoding is [1,0].
    let v = handle_op(
        "encode_sequence",
        &json!({"items":[[[1e308,0.0]]],
        "pos":[[1e308,0.0]]}),
    )
    .unwrap();
    assert_eq!(v["result"], json!([[1.0, 0.0]]), "{v}");
}
#[test]
fn similarity_pole_snap_wave116() {
    // Identical vectors scored 0.9999999999999998 from rounding at the pole.
    let x = json!([
        [0.27681549928884897, 0],
        [1.209060244672734, 0],
        [-1.7475727124491627, 0],
        [-1.5283251853157558, 0],
        [1.0438497796503023, 0],
        [-0.11101902569553346, 0]
    ]);
    let v = handle_op("similarity", &json!({"X":x,"Y":x})).unwrap();
    assert_eq!(v["similarity"], json!(1.0), "{v}");
    let neg: Vec<serde_json::Value> = x
        .as_array()
        .unwrap()
        .iter()
        .map(|p| json!([-p[0].as_f64().unwrap(), 0]))
        .collect();
    let v = handle_op("similarity", &json!({"X":x,"Y":neg})).unwrap();
    assert_eq!(v["similarity"], json!(-1.0), "{v}");
}
