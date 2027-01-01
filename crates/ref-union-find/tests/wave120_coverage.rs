// Wave120: ref-union-find 20 -> 26. Composition: 1 valid + 3 defect + 2 guard.
use ref_union_find::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-union-find"))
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
fn valid_semantics_preserved_wave120() {
    let out = handle_op(
        "cluster",
        &json!({"n": 3, "pairs": [[0, 1, 0.5]], "threshold": 0.5}),
    )
    .unwrap();
    assert_eq!(out["pairs_used"], json!(1)); // >= threshold pinned
    let out = handle_op("components", &json!({"n": 3, "edges": [[0, 1]]})).unwrap();
    assert_eq!(out["sizes"], json!([2, 1]));
    let (ok, out, _) = run_bin(
        &[],
        br#"{"op":"components","input":{"n":2,"edges":[[0,1]]}}"#,
    );
    assert!(ok && out.contains("\"sizes\":[2]"), "{out}");
}

#[test]
fn defect_manifest_file_and_schema_items_wave120() {
    let path = format!(
        "{}/manifests/union-find.v1.json",
        env!("CARGO_MANIFEST_DIR")
    );
    let on_disk: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(
        on_disk,
        serde_json::to_value(manifest()).unwrap(),
        "manifest file stale vs code manifest"
    );
    let m = manifest();
    let cluster = &m.contracts[0].input_schema;
    assert_eq!(
        cluster["properties"]["pairs"]["items"]["type"],
        json!("array"),
        "{cluster}"
    );
    assert_eq!(
        cluster["properties"]["pairs"]["items"]["minItems"],
        json!(3)
    );
    assert_eq!(
        cluster["properties"]["pairs"]["items"]["maxItems"],
        json!(3)
    );
    // prefixItems is outside the manifest validator's supported subset
    // (refused, not ignored), so the pair schema declares the 3-array
    // shape and the handler types the elements.
    assert!(cluster["properties"]["pairs"]["items"]
        .get("prefixItems")
        .is_none());
    let comp = &m.contracts[1].input_schema;
    assert_eq!(
        comp["properties"]["edges"]["items"]["minItems"],
        json!(2),
        "{comp}"
    );
    assert_eq!(comp["properties"]["edges"]["items"]["maxItems"], json!(2));
    assert_eq!(
        comp["properties"]["edges"]["items"]["items"]["maximum"],
        json!(999999)
    );
}

#[test]
fn defect_main_envelope_cli_and_stdin_cap_wave120() {
    assert!(!run_bin(&["--bogus"], b"{}").0);
    assert!(!run_bin(&["--manifest", "extra"], b"").0);
    for bad in [
        &br#"{"op":"components","input":{"n":2,"edges":[[0,1]]},"extra":1}"#[..],
        br#"{"op":"components"}"#,
        br#"{"op":7,"input":{"n":2,"edges":[]}}"#,
        br#"["components"]"#,
    ] {
        assert!(!run_bin(&[], bad).0, "{}", String::from_utf8_lossy(bad));
    }
    let mut big = br#"{"op":"components","input":{"n":2,"edges":[[0,1]]}}"#.to_vec();
    big.resize(16 * 1024 * 1024 + 1, b' ');
    assert!(!run_bin(&[], &big).0);
}

#[test]
fn defect_bidi_invisible_error_echo_wave120() {
    let mut obj = serde_json::Map::new();
    obj.insert("n".into(), json!(2));
    obj.insert("edges".into(), json!([]));
    obj.insert("a\u{202e}b".into(), json!(1));
    let e = handle_op("components", &serde_json::Value::Object(obj)).unwrap_err();
    assert!(!e.message.contains('\u{202e}'), "{}", e.message);
    let e = handle_op("x\u{200b}y", &json!({})).unwrap_err();
    assert!(!e.message.contains('\u{200b}'), "{}", e.message);
    assert_eq!(e.code, "not_found");
}

#[test]
fn guard_huge_integer_no_truncation_wave120() {
    // u64 bounds checked before any usize cast (32-bit truncation class);
    // already rejected on this 64-bit host, hence guard, not defect.
    assert!(handle_op("components", &json!({"n": 4294967296u64, "edges": []})).is_err());
    assert!(handle_op(
        "components",
        &json!({"n": 2, "edges": [[0, 4294967296u64]]})
    )
    .is_err());
    assert!(handle_op(
        "cluster",
        &json!({"n": 2, "pairs": [[0, 4294967296u64, 5.0]], "threshold": 1})
    )
    .is_err());
}

#[test]
fn guard_exact_mixed_int_float_threshold_wave120() {
    // Exact int/float comparison around negative fractions (wave87 covered
    // the >2^53 integer branch; these pin the mixed branches).
    let used = |score: serde_json::Value, threshold: serde_json::Value| {
        handle_op(
            "cluster",
            &json!({"n": 2, "pairs": [[0, 1, score]], "threshold": threshold}),
        )
        .unwrap()["pairs_used"]
            .clone()
    };
    assert_eq!(used(json!(-1), json!(-1.5)), json!(1));
    assert_eq!(used(json!(-2), json!(-1.5)), json!(0));
    assert_eq!(used(json!(0), json!(-0.5)), json!(1));
    assert_eq!(used(json!(0.5), json!(1)), json!(0));
    assert_eq!(used(json!(1.0), json!(1)), json!(1));
    assert_eq!(used(json!(-0.5), json!(0)), json!(0));
    assert_eq!(used(json!(-0.0), json!(0.0)), json!(1));
}
