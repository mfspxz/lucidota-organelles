//! Wave94 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_dempster_shafer::{handle_op, manifest};
use serde_json::json;

fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-dempster-shafer"))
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

fn run(s: serde_json::Value) -> Result<serde_json::Value, organelle_host::OrganelleError> {
    handle_op("combine", &s)
}

#[test]
fn valid_combine_preserved() {
    let o = run(json!({"frame":["A","B"],"sources":[{"A":0.6,"theta":0.4},{"A":0.5,"B":0.5}]}))
        .unwrap();
    assert!((o["masses"]["A"].as_f64().unwrap() - 0.5 / 0.7).abs() < 1e-12);
    assert!((o["conflict"][0].as_f64().unwrap() - 0.3).abs() < 1e-12);
}

#[test]
fn near_total_conflict_masses_still_sum_to_one() {
    // K = 1 - 4e-12 passes the total-conflict gate, but dividing by
    // (1 - K) computed by cancellation left masses summing to
    // 1.000022..., belief above the true value.
    let e = 2e-12f64;
    let o = run(json!({"frame":["A","B"],"sources":[
        {"A": 1.0 - e, "theta": e},
        {"B": 1.0 - e, "theta": e}
    ]}))
    .unwrap();
    let total: f64 = o["masses"]
        .as_object()
        .unwrap()
        .values()
        .map(|v| v.as_f64().unwrap())
        .sum();
    assert!((total - 1.0).abs() < 1e-9, "masses sum {total}: {o}");
    assert!(
        (o["masses"]["A"].as_f64().unwrap() - 0.5).abs() < 1e-6,
        "{o}"
    );
    assert!(o["belief"]["A"].as_f64().unwrap() <= 1.0);
}

#[test]
fn error_echoes_bounded_and_subset_keys_capped() {
    let big = "x".repeat(100_000) + "\u{202e}";
    let e = handle_op(&big, &json!({})).unwrap_err();
    assert!(e.message.len() <= 200, "op echo {} chars", e.message.len());
    assert!(!e.message.contains('\u{202e}'));
    // Unknown-hypothesis echo carried the whole subset key, and the key
    // itself was unbounded (split/clone/sort of arbitrary length).
    let key = "Z".repeat(100_000);
    let e = run(json!({"frame":["A","B"],"sources":[{key: 1.0}]})).unwrap_err();
    assert!(
        e.message.len() <= 200,
        "subset echo {} chars",
        e.message.len()
    );
    let many = vec!["A"; 100_000].join(",");
    let e = run(json!({"frame":["A","B"],"sources":[{many: 1.0}]})).unwrap_err();
    assert!(
        e.message.len() <= 200,
        "many-parts echo {} chars",
        e.message.len()
    );
    // The cap itself, not just the bounded echo: a 1000-part key must be
    // refused as too large before split/clone/sort (mutation spot check
    // showed the echo bound alone masked a raised cap).
    let many = vec!["A"; 1000].join(",");
    let e = run(json!({"frame":["A","B"],"sources":[{many: 1.0}]})).unwrap_err();
    assert!(e.message.contains("too large"), "{}", e.message);
}

#[test]
fn invisible_frame_names_and_char_cap() {
    // ZWSP/BOM/bidi names minted lookalike hypotheses subset keys
    // could not distinguish visually.
    for name in ["A\u{200b}", "\u{feff}A", "A\u{202e}", "A\u{2060}"] {
        assert!(
            run(json!({"frame":[name,"B"],"sources":[{"B":1.0}]})).is_err(),
            "invisible name {name:?} accepted"
        );
    }
    // 64-char cap was bytes: a 40-char multibyte name (80 bytes) was
    // refused though the declared cap is chars.
    let name = "\u{e9}".repeat(40);
    let o = run(json!({"frame":[name.clone(),"B"],"sources":[{name.clone():1.0}]})).unwrap();
    assert_eq!(o["belief"][&name], 1.0);
}

#[test]
fn manifest_file_regenerated_and_schemas_bounded() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/manifests/dempster-shafer.v1.json"
    );
    let file: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(
        file,
        serde_json::to_value(manifest()).unwrap(),
        "checked-in manifest stale"
    );
    let s = &manifest().contracts[0].input_schema;
    assert_eq!(s["properties"]["frame"]["items"]["maxLength"], json!(64));
    assert_eq!(
        s["properties"]["sources"]["items"]["additionalProperties"]["type"],
        json!("number")
    );
    assert_eq!(
        s["properties"]["sources"]["items"]["additionalProperties"]["minimum"],
        json!(0)
    );
}

#[test]
fn stdin_bounded_and_envelope_strict() {
    let mut input = vec![b' '; 17 * 1024 * 1024];
    input.extend_from_slice(
        br#"{"op":"combine","input":{"frame":["A","B"],"sources":[{"A":1.0}]}}"#,
    );
    let (ok, _o, err) = run_bin(&input);
    assert!(!ok && err.contains("stdin"), "unbounded stdin: {err}");
    let (ok, _o, _e) =
        run_bin(br#"{"op":"combine","input":{"frame":["A","B"],"sources":[{"A":1.0}]},"evil":1}"#);
    assert!(!ok, "extra envelope field accepted");
    let (ok, _o, err) = run_bin(br#"{"op":42,"input":{}}"#);
    assert!(!ok && err.contains("envelope"), "{err}");
    let (ok, out, _e) =
        run_bin(br#"{"op":"combine","input":{"frame":["A","B"],"sources":[{"A":1.0}]}}"#);
    assert!(ok && out.contains("belief"), "{out}");
}
