// Wave120: ref-pagerank 20 -> 26. Composition: 1 valid + 3 defect + 2 guard.
use ref_pagerank::{handle_op, manifest, pagerank_teleport, top_k};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-pagerank"))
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
    let out = handle_op("pagerank", &json!({"n": 2, "edges": [[0, 1]]})).unwrap();
    assert_eq!(out["top_k"][0]["node"], json!(1));
    // Duplicate seeds accepted and deduped (pinned wave26/87); self-loop ok.
    assert!(handle_op(
        "ppr",
        &json!({"n": 2, "edges": [[0, 0], [0, 1]], "seeds": [0, 0]})
    )
    .is_ok());
    let (ok, out, _) = run_bin(&[], br#"{"op":"pagerank","input":{"n":2,"edges":[[0,1]]}}"#);
    assert!(ok && out.contains("\"scores\""), "{out}");
}

#[test]
fn defect_manifest_file_and_schema_items_wave120() {
    let path = format!("{}/manifests/pagerank.v1.json", env!("CARGO_MANIFEST_DIR"));
    let on_disk: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(
        on_disk,
        serde_json::to_value(manifest()).unwrap(),
        "manifest file stale vs code manifest"
    );
    let m = manifest();
    for c in &m.contracts {
        let s = &c.input_schema;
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
            s["properties"]["edges"]["items"]["items"]["maximum"],
            json!(999999)
        );
    }
    let ppr = &m.contracts[1].input_schema;
    assert_eq!(ppr["properties"]["seeds"]["minItems"], json!(1), "{ppr}");
    assert_eq!(
        ppr["properties"]["seeds"]["items"]["type"],
        json!("integer")
    );
    assert_eq!(
        ppr["properties"]["seeds"]["items"]["maximum"],
        json!(999999)
    );
}

#[test]
fn defect_main_envelope_cli_and_stdin_cap_wave120() {
    assert!(!run_bin(&["--bogus"], b"{}").0);
    assert!(!run_bin(&["--manifest", "extra"], b"").0);
    for bad in [
        &br#"{"op":"pagerank","input":{"n":2,"edges":[[0,1]]},"extra":1}"#[..],
        br#"{"op":"pagerank"}"#,
        br#"{"op":7,"input":{"n":2,"edges":[]}}"#,
        br#"["pagerank"]"#,
    ] {
        assert!(!run_bin(&[], bad).0, "{}", String::from_utf8_lossy(bad));
    }
    let mut big = br#"{"op":"pagerank","input":{"n":2,"edges":[[0,1]]}}"#.to_vec();
    big.resize(16 * 1024 * 1024 + 1, b' ');
    assert!(!run_bin(&[], &big).0);
}

#[test]
fn defect_bidi_invisible_error_echo_wave120() {
    let mut obj = serde_json::Map::new();
    obj.insert("n".into(), json!(2));
    obj.insert("edges".into(), json!([]));
    obj.insert("a\u{202e}b".into(), json!(1));
    let e = handle_op("pagerank", &serde_json::Value::Object(obj)).unwrap_err();
    assert!(!e.message.contains('\u{202e}'), "{}", e.message);
    let e = handle_op("x\u{200b}y", &json!({})).unwrap_err();
    assert!(!e.message.contains('\u{200b}'), "{}", e.message);
    assert_eq!(e.code, "not_found");
}

#[test]
fn guard_huge_integer_no_truncation_wave120() {
    // u64 bounds checked before any usize cast (32-bit truncation class);
    // already rejected on this 64-bit host, hence guard, not defect.
    assert!(handle_op("pagerank", &json!({"n": 4294967296u64, "edges": []})).is_err());
    assert!(handle_op("pagerank", &json!({"n": 2, "edges": [[0, 4294967296u64]]})).is_err());
    assert!(handle_op(
        "ppr",
        &json!({"n": 2, "edges": [], "seeds": [4294967296u64]})
    )
    .is_err());
}

#[test]
fn guard_damping_extremes_and_subnormal_teleport_wave120() {
    // Damping 0: scores are the teleport. Damping 1, all dangling: mass
    // returns via teleport, sum preserved.
    let r = pagerank_teleport(2, &[(0, 1)], &[1.0, 0.0], 0.0);
    assert_eq!(r.scores, vec![1.0, 0.0]);
    let r = pagerank_teleport(2, &[], &[1.0, 0.0], 1.0);
    assert_eq!(r.scores, vec![1.0, 0.0]);
    // Subnormal teleport rescaled by max, ratio preserved.
    let r = pagerank_teleport(2, &[], &[5e-324, 0.0], 0.0);
    assert_eq!(r.scores, vec![1.0, 0.0]);
    // top_k: -0.0 canonicalizes to +0.0, ties by node id.
    let t = top_k(&[-0.0, 0.0], 2);
    assert_eq!(t, vec![(0, 0.0), (1, 0.0)]);
    assert!(t.iter().all(|(_, s)| s.is_sign_positive()));
}
