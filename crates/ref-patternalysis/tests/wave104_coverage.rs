//! Wave104 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_patternalysis::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-patternalysis"))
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
    let o = handle_op(
        "digest",
        &json!({"rows":[
        {"file":"src/a.rs","finding":"  fake   done  ","severity":"ROT"},
        {"file":"BOOKS/x.md","finding":"noise"}]}),
    )
    .unwrap();
    assert_eq!(o["raw_count"], json!(2));
    assert_eq!(o["real_count"], json!(1));
    assert_eq!(o["digest"], json!("src/a.rs: fake done"));
    assert_eq!(
        handle_op("lenses", &json!({})).unwrap()["lenses"]
            .as_array()
            .unwrap()
            .len(),
        20
    );
    let p = handle_op(
        "payload",
        &json!({"lens_index":0,"real_count":1,"digest":"a: b"}),
    )
    .unwrap();
    assert_eq!(p["model"], json!("llama-3.3-70b-versatile"));
    assert_eq!(
        handle_op("retry_policy", &json!({"attempt":0,"status":429})).unwrap()["sleep_secs"],
        json!(4)
    );
    assert_eq!(
        handle_op("retry_policy", &json!({"attempt":0,"status":null})).unwrap()["sleep_secs"],
        json!(3)
    );
}
#[test]
fn error_echoes_bounded_and_masked_wave104() {
    echo_bundle("lenses", json!({}));
}
#[test]
fn manifest_file_and_schema_bounds_current_wave104() {
    manifest_file_current("patternalysis.v1.json");
    let c = manifest().contracts;
    let items = &c[0].input_schema["properties"]["rows"]["items"];
    assert_eq!(items["properties"]["file"]["maxLength"], json!(4096));
    assert_eq!(items["properties"]["finding"]["maxLength"], json!(1000000));
    assert_eq!(items["required"], json!(["file", "finding"]));
    assert_eq!(
        c[3].input_schema["properties"]["status"]["minimum"],
        json!(100)
    );
    assert_eq!(
        c[3].input_schema["properties"]["status"]["maximum"],
        json!(599)
    );
}
#[test]
fn binary_surface_bounded_wave104() {
    binary_bundle(br#"{"op":"lenses","input":{}}"#, "lenses");
}
#[test]
fn canonical_file_identity_wave104() {
    // File rejected control but not invisible/bidi: a lookalike
    // path evaded the NOISE filter and split one file in two.
    let v = json!({"rows":[{"file":"BOOKS\u{200b}/x.md","finding":"noise"}]});
    assert!(handle_op("digest", &v).is_err(), "lookalike file accepted");
    let v = json!({"rows":[{"file":"src/a\u{202e}.rs","finding":"x"}]});
    assert!(handle_op("digest", &v).is_err(), "bidi file accepted");
}
#[test]
fn total_row_text_budget_wave104() {
    // Row count and per-finding chars were capped, total text was
    // not: 3000 rows x ~3900-byte findings were collapsed/cloned
    // with no total bound.
    let rows: Vec<serde_json::Value> = (0..3000)
        .map(|i| json!({"file": format!("src/{i}.rs"), "finding": "x".repeat(3900)}))
        .collect();
    let e = handle_op("digest", &json!({"rows":rows})).unwrap_err();
    assert!(e.message.contains("total"), "{}", e.message);
}
