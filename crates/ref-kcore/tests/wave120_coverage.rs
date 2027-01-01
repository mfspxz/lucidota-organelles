// Wave120: ref-kcore 20 -> 26. Composition: 1 valid + 3 defect + 2 guard.
use ref_kcore::{handle_op, k_core, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-kcore"))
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
    let v = handle_op(
        "k_core",
        &json!({"n": 5, "edges": [[0,1],[1,2],[2,0],[0,3]]}),
    )
    .unwrap();
    assert_eq!(v["core"], json!([2, 2, 2, 1, 0]));
    assert_eq!(v["max_core"], json!(2));
    // Direct API dedup/self-loop/out-of-range filtering preserved (pinned).
    assert_eq!(
        k_core(2, &[(0, 1), (1, 0), (0, 0), (0, 9)]).core,
        vec![1, 1]
    );
    let (ok, out, _) = run_bin(&[], br#"{"op":"k_core","input":{"n":2,"edges":[[0,1]]}}"#);
    assert!(ok && out.contains("\"max_core\":1"), "{out}");
}

#[test]
fn defect_manifest_file_and_schema_items_wave120() {
    let path = format!("{}/manifests/kcore.v1.json", env!("CARGO_MANIFEST_DIR"));
    let on_disk: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(
        on_disk,
        serde_json::to_value(manifest()).unwrap(),
        "manifest file stale vs code manifest"
    );
    let s = &manifest().contracts[0].input_schema;
    assert_eq!(
        s["properties"]["edges"]["items"]["type"],
        json!("array"),
        "{s}"
    );
    assert_eq!(s["properties"]["edges"]["items"]["minItems"], json!(2));
    assert_eq!(s["properties"]["edges"]["items"]["maxItems"], json!(2));
    assert_eq!(
        s["properties"]["edges"]["items"]["items"]["type"],
        json!("integer")
    );
    assert_eq!(
        s["properties"]["edges"]["items"]["items"]["minimum"],
        json!(0)
    );
    assert_eq!(
        s["properties"]["edges"]["items"]["items"]["maximum"],
        json!(999999)
    );
}

#[test]
fn defect_main_envelope_cli_and_stdin_cap_wave120() {
    assert!(!run_bin(&["--bogus"], b"{}").0);
    assert!(!run_bin(&["--manifest", "extra"], b"").0);
    for bad in [
        &br#"{"op":"k_core","input":{"n":2,"edges":[[0,1]]},"extra":1}"#[..],
        br#"{"op":"k_core"}"#,
        br#"{"op":7,"input":{"n":2,"edges":[]}}"#,
        br#"["k_core"]"#,
    ] {
        assert!(!run_bin(&[], bad).0, "{}", String::from_utf8_lossy(bad));
    }
    let mut big = br#"{"op":"k_core","input":{"n":2,"edges":[[0,1]]}}"#.to_vec();
    big.resize(16 * 1024 * 1024 + 1, b' ');
    assert!(!run_bin(&[], &big).0);
}

#[test]
fn defect_bidi_invisible_error_echo_wave120() {
    let mut obj = serde_json::Map::new();
    obj.insert("n".into(), json!(2));
    obj.insert("edges".into(), json!([[0, 1]]));
    obj.insert("a\u{202e}b".into(), json!(1));
    let e = handle_op("k_core", &serde_json::Value::Object(obj)).unwrap_err();
    assert!(!e.message.contains('\u{202e}'), "{}", e.message);
    let e = handle_op("x\u{200b}y", &json!({})).unwrap_err();
    assert!(!e.message.contains('\u{200b}'), "{}", e.message);
    assert_eq!(e.code, "not_found");
}

#[test]
fn guard_huge_integer_no_truncation_wave120() {
    // u64 bounds checked before any usize cast (32-bit truncation class);
    // on this 64-bit host these already rejected, hence guard, not defect.
    assert!(handle_op("k_core", &json!({"n": 4294967296u64, "edges": []})).is_err());
    assert!(handle_op("k_core", &json!({"n": 2, "edges": [[0, 4294967296u64]]})).is_err());
    assert!(handle_op("k_core", &json!({"n": 1000000, "edges": []})).is_ok());
}

#[test]
fn guard_structured_graphs_wave120() {
    // Clique K10: every core 9. Star/path: every core 1.
    let clique: Vec<(usize, usize)> = (0..10)
        .flat_map(|a| ((a + 1)..10).map(move |b| (a, b)))
        .collect();
    let r = k_core(10, &clique);
    assert_eq!(r.core, vec![9; 10]);
    assert_eq!(r.hist, vec![(9, 10)]);
    let star: Vec<(usize, usize)> = (1..6).map(|i| (0, i)).collect();
    assert_eq!(k_core(6, &star).core, vec![1; 6]);
    let path: Vec<(usize, usize)> = (0..5).map(|i| (i, i + 1)).collect();
    assert_eq!(k_core(6, &path).core, vec![1; 6]);
    // Two triangles + isolate.
    let r = k_core(7, &[(0, 1), (1, 2), (2, 0), (3, 4), (4, 5), (5, 3)]);
    assert_eq!(r.core, vec![2, 2, 2, 2, 2, 2, 0]);
    assert_eq!(r.hist, vec![(0, 1), (2, 6)]);
}
