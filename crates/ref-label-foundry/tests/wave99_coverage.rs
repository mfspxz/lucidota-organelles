//! Wave99 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_label_foundry::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-label-foundry"))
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

#[test]
fn valid_semantics_preserved_wave99() {
    let o = handle_op(
        "aggregate",
        &json!({"batches":[[{"doc_id":"a","label":1},{"doc_id":"a","label":0},{"doc_id":"a","label":1}]]}),
    )
    .unwrap();
    assert_eq!(o["labels"][0]["label"], json!(1));
    let e = handle_op(
        "errors",
        &json!({"docs":[{"id":"a"}],"given":[0],"probs":[0.9]}),
    )
    .unwrap();
    assert_eq!(e["errors"][0]["doc_id"], json!("a"));
}

#[test]
fn error_echoes_bounded_and_masked_wave99() {
    // Unknown op/field were echoed whole: unbounded length, bidi/format
    // characters passed through into error text.
    let big = "x".repeat(100_000) + "\u{202e}\u{200b}";
    let e = handle_op(&big, &json!({})).unwrap_err();
    assert!(
        e.message.len() <= 200 && !e.message.contains('\u{202e}'),
        "op echo unbounded/unmasked"
    );
    let mut v = json!({"batches":[]});
    v[big.clone()] = json!(1);
    let e = handle_op("aggregate", &v).unwrap_err();
    assert!(
        e.message.len() <= 200 && !e.message.contains('\u{202e}'),
        "field echo unbounded/unmasked"
    );
}

#[test]
fn manifest_file_and_schema_bounds_current_wave99() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/manifests/label-foundry.v1.json"
    );
    let file: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(
        file,
        serde_json::to_value(manifest()).unwrap(),
        "manifest file stale"
    );

    // Record/doc objects were bare in schema and given/probs items
    // unbounded, though the handler enforces label/id/prob domains.
    let c = manifest().contracts;
    let batches = &c[0].input_schema["properties"]["batches"];
    assert_eq!(
        batches["maxItems"],
        json!(100000),
        "batches uncapped in schema"
    );
    let rec = &batches["items"]["items"];
    assert_eq!(rec["properties"]["label"]["minimum"], json!(-1));
    assert_eq!(rec["properties"]["label"]["maximum"], json!(1));
    assert_eq!(rec["properties"]["doc_id"]["minLength"], json!(1));
    assert_eq!(rec["properties"]["doc_id"]["maxLength"], json!(4096));
    let p = &c[1].input_schema["properties"];
    assert_eq!(p["given"]["items"]["minimum"], json!(0));
    assert_eq!(p["given"]["items"]["maximum"], json!(1));
    assert_eq!(p["probs"]["items"]["minimum"], json!(0));
    assert_eq!(p["probs"]["items"]["maximum"], json!(1));
    assert_eq!(
        p["docs"]["items"]["properties"]["id"]["maxLength"],
        json!(4096)
    );
}

#[test]
fn doc_identity_canonical_wave99() {
    // Invisible/bidi/unbounded doc ids minted lookalikes splitting
    // votes (aggregate) and echoed into errors output.
    for id in ["a\u{200b}", "a\u{202e}"] {
        assert!(
            handle_op(
                "aggregate",
                &json!({"batches":[[{"doc_id":"a","label":1},{"doc_id":id,"label":0}]]})
            )
            .is_err(),
            "lookalike doc_id accepted"
        );
        assert!(
            handle_op(
                "errors",
                &json!({"docs":[{"id":id}],"given":[0],"probs":[0.9]})
            )
            .is_err(),
            "lookalike doc id accepted"
        );
    }
    let big = "x".repeat(4097);
    assert!(handle_op(
        "aggregate",
        &json!({"batches":[[{"doc_id":big,"label":1}]]})
    )
    .is_err());
}

#[test]
fn batches_outer_cap_wave99() {
    // Records were capped at 100000 total, but the outer batches array
    // (e.g. empty batches) was unbounded iteration.
    let batches: Vec<serde_json::Value> = (0..100_001).map(|_| json!([])).collect();
    let e = handle_op("aggregate", &json!({"batches": batches})).unwrap_err();
    assert!(e.message.contains("capped"), "{}", e.message);
}

#[test]
fn binary_surface_wave99() {
    // Binary read stdin unbounded before parsing.
    let mut big = vec![b' '; 17 * 1024 * 1024];
    big.extend_from_slice(
        br#"{"op":"aggregate","input":{"batches":[[{"doc_id":"a","label":1}]]}}"#,
    );
    let (ok, _o, err) = run_bin(&[], &big);
    assert!(!ok && err.contains("stdin"), "unbounded stdin accepted");
    // Mistyped op became "", missing input became null, extra envelope
    // fields and unknown CLI args were ignored, --manifest accepted
    // trailing junk.
    let (ok, _o, err) = run_bin(&[], br#"{"op":42,"input":{}}"#);
    assert!(!ok && err.contains("envelope"), "mistyped op: {err}");
    let (ok, _o, err) = run_bin(&[], br#"{"op":"aggregate"}"#);
    assert!(!ok && err.contains("envelope"), "missing input: {err}");
    let mut extra =
        br#"{"op":"aggregate","input":{"batches":[[{"doc_id":"a","label":1}]]}}"#.to_vec();
    extra.pop();
    extra.extend_from_slice(br#","evil":1}"#);
    let (ok, _o, _e) = run_bin(&[], &extra);
    assert!(!ok, "extra envelope field accepted");
    let (ok, _o, _e) = run_bin(
        &["--bogus"],
        br#"{"op":"aggregate","input":{"batches":[[{"doc_id":"a","label":1}]]}}"#,
    );
    assert!(!ok, "unknown CLI arg ignored");
    let (ok, _o, _e) = run_bin(&["--manifest", "extra"], b"");
    assert!(!ok, "--manifest with extra arg accepted");
    let (ok, out, _e) = run_bin(&["--manifest"], b"");
    assert!(ok && out.contains("\"name\""), "{out}");
    let (ok, out, _e) = run_bin(
        &[],
        br#"{"op":"aggregate","input":{"batches":[[{"doc_id":"a","label":1}]]}}"#,
    );
    assert!(ok && out.contains("labels"), "{out}");
}
