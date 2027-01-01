// Wave120: ref-rank-fusion 20 -> 26. Composition: 1 valid + 4 defect + 1 guard.
use ref_rank_fusion::{dedup_ranking, handle_op, manifest, rrf_fuse};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-rank-fusion"))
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
    let out = handle_op("rrf", &json!({"lists": [["x", "y"], ["y", "z"]], "k": 60})).unwrap();
    assert_eq!(out["fused"][0]["id"], json!("y"));
    let d = handle_op(
        "dedup",
        &json!({"ranking": ["a1", "a2", "b1"], "groups": {"a1": "a", "a2": "a"}}),
    )
    .unwrap();
    assert_eq!(d["ranking"], json!(["a1", "b1"]));
    assert_eq!(
        dedup_ranking(&["a1".into(), "a2".into()], |id| id[..1].to_string()),
        vec!["a1"]
    );
    let (ok, out, _) = run_bin(&[], br#"{"op":"rrf","input":{"lists":[["x"]]}}"#);
    assert!(ok && out.contains("\"x\""), "{out}");
}

#[test]
fn defect_manifest_file_and_schema_items_wave120() {
    let path = format!(
        "{}/manifests/rank-fusion.v1.json",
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
    let rrf = &m.contracts[0].input_schema;
    assert_eq!(
        rrf["properties"]["lists"]["items"]["type"],
        json!("array"),
        "{rrf}"
    );
    assert_eq!(
        rrf["properties"]["lists"]["items"]["items"]["type"],
        json!("string")
    );
    assert_eq!(
        rrf["properties"]["lists"]["items"]["items"]["minLength"],
        json!(1)
    );
    assert_eq!(
        rrf["properties"]["lists"]["items"]["items"]["maxLength"],
        json!(4096)
    );
    assert_eq!(
        rrf["properties"]["k"]["maximum"],
        json!(9007199254740992u64)
    );
    let dedup = &m.contracts[1].input_schema;
    assert_eq!(
        dedup["properties"]["ranking"]["items"]["type"],
        json!("string"),
        "{dedup}"
    );
    assert_eq!(
        dedup["properties"]["groups"]["additionalProperties"]["type"],
        json!("string")
    );
    assert_eq!(
        dedup["properties"]["groups"]["additionalProperties"]["maxLength"],
        json!(4096)
    );
}

#[test]
fn defect_main_envelope_cli_and_stdin_cap_wave120() {
    assert!(!run_bin(&["--bogus"], b"{}").0);
    assert!(!run_bin(&["--manifest", "extra"], b"").0);
    for bad in [
        &br#"{"op":"rrf","input":{"lists":[["x"]]},"extra":1}"#[..],
        br#"{"op":"rrf"}"#,
        br#"{"op":7,"input":{"lists":[]}}"#,
        br#"["rrf"]"#,
    ] {
        assert!(!run_bin(&[], bad).0, "{}", String::from_utf8_lossy(bad));
    }
    let mut big = br#"{"op":"rrf","input":{"lists":[["x"]]}}"#.to_vec();
    big.resize(16 * 1024 * 1024 + 1, b' ');
    assert!(!run_bin(&[], &big).0);
}

#[test]
fn defect_invisible_identities_and_echo_wave120() {
    // valid_id rejected controls/padding but accepted bidi/invisible
    // lookalike identities; error echo also carried them raw.
    for bad in [
        json!({"lists": [["a\u{202e}b"]]}),
        json!({"lists": [["a\u{200b}b"]]}),
        json!({"lists": [["a\u{feff}b"]]}),
    ] {
        assert!(handle_op("rrf", &bad).is_err(), "{bad}");
    }
    assert!(handle_op("dedup", &json!({"ranking": ["a\u{2060}1"], "groups": {}})).is_err());
    assert!(handle_op(
        "dedup",
        &json!({"ranking": ["a1"], "groups": {"a1": "g\u{202e}1"}})
    )
    .is_err());
    let e = handle_op("x\u{200b}y", &json!({})).unwrap_err();
    assert!(!e.message.contains('\u{200b}'), "{}", e.message);
}

#[test]
fn defect_direct_rrf_duplicate_in_list_wave120() {
    // handle_op rejects duplicate ids within one list, but the direct API
    // double-counted them (rank 1 + rank 3 for x below).
    let f = rrf_fuse(&[vec!["x".into(), "y".into(), "x".into()]], 60.0);
    assert_eq!(f.len(), 2);
    assert_eq!(f[0].0, "x");
    assert!((f[0].1 - 1.0 / 61.0).abs() < 1e-15, "{f:?}");
    assert_eq!(f[1].0, "y");
    assert!((f[1].1 - 1.0 / 62.0).abs() < 1e-15, "{f:?}");
    // First occurrence keeps its rank even when the duplicate is earlier
    // in a later list position than a competitor.
    let f = rrf_fuse(
        &[vec!["a".into(), "b".into(), "a".into()], vec!["b".into()]],
        0.0,
    );
    assert_eq!(f[0], ("b".to_string(), 0.5 + 1.0));
    assert_eq!(f[1], ("a".to_string(), 1.0));
}

#[test]
fn guard_tie_order_and_huge_k_wave120() {
    // Exact ties keep first-seen order (pinned wave26, rechecked at scale).
    let t = rrf_fuse(
        &[
            vec!["a".into(), "b".into(), "c".into()],
            vec!["c".into(), "b".into(), "a".into()],
        ],
        60.0,
    );
    // a and c tie exactly (1/61+1/63), ahead of b (2/62); a seen first.
    assert_eq!(t[0].0, "a");
    assert_eq!(t[1].0, "c");
    assert_eq!(t[2].0, "b");
    assert_eq!(t[0].1, t[1].1);
    // Huge finite k: rank terms collapse to one f64, order stays first-seen
    // and scores stay finite (never JSON null).
    let f = rrf_fuse(&[vec!["a".into(), "b".into()]], 1e308);
    assert_eq!(f[0].0, "a");
    assert!(f.iter().all(|(_, s)| s.is_finite() && *s > 0.0), "{f:?}");
    assert_eq!(f[0].1, f[1].1);
}
