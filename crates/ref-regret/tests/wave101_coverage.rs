//! Wave101 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_regret::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-regret"))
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
    let acts = json!([{"id":"a","expected_value":10,"cost":1},
                      {"id":"b","expected_value":5,"risk":1}]);
    let r = handle_op("rank", &json!({"actions":acts})).unwrap();
    assert_eq!(r["ranking"][0]["id"], "a");
    assert_eq!(r["ranking"][0]["score"], json!(9.0));
    let s = handle_op("strategy", &json!({"actions":acts})).unwrap();
    assert_eq!(s["n_actions"], 2);
}
#[test]
fn error_echoes_bounded_and_masked_wave101() {
    echo_bundle("rank", json!({"actions":[]}));
    // Duplicate/unknown id echoes were unbounded too.
    let big = "x".repeat(100_000) + "\u{202e}";
    let e = handle_op(
        "rank",
        &json!({"actions":[{"id":big.clone(),"expected_value":1},
                           {"id":big,"expected_value":2}]}),
    )
    .unwrap_err();
    assert!(
        e.message.len() <= 200 && !e.message.contains('\u{202e}'),
        "duplicate id echo unbounded/unmasked"
    );
}
#[test]
fn manifest_file_and_schema_bounds_current_wave101() {
    manifest_file_current("regret.v1.json");
    let c = manifest().contracts;
    // id/action_id were bare strings in schema; handler requires
    // canonical identities of 1..=4096 chars.
    for contract in &c {
        let id = &contract.input_schema["properties"]["actions"]["items"]["properties"]["id"];
        assert_eq!(id["minLength"], json!(1));
        assert_eq!(id["maxLength"], json!(4096));
        let cf = &contract.input_schema["properties"]["counterfactuals"]["items"]["properties"]
            ["action_id"];
        assert_eq!(cf["minLength"], json!(1));
        assert_eq!(cf["maxLength"], json!(4096));
    }
}
#[test]
fn binary_surface_bounded_wave101() {
    binary_bundle(
        br#"{"op":"rank","input":{"actions":[{"id":"a","expected_value":1}]}}"#,
        "rank",
    );
}
#[test]
fn action_id_canonical_identity_wave101() {
    // Ids were non-empty/unpadded only: invisible/bidi lookalikes
    // evaded duplicate detection beside the plain id.
    for bad in ["a\u{200b}", "a\u{202e}b", &"i".repeat(4097)] {
        assert!(
            handle_op(
                "rank",
                &json!({"actions":[{"id":"a","expected_value":1},
                                   {"id":bad,"expected_value":2}]})
            )
            .is_err(),
            "action id lookalike accepted"
        );
    }
    assert!(
        handle_op(
            "strategy",
            &json!({"actions":[{"id":"a","expected_value":1}],
                    "counterfactuals":[{"action_id":"a\u{200b}","outcome_value":1}]})
        )
        .is_err(),
        "counterfactual id lookalike accepted"
    );
}
#[test]
fn action_id_text_budget_wave101() {
    // 100000 actions x unbounded ids were cloned into actions, the
    // seen-set, weights/ranking output with no total budget.
    let actions: Vec<serde_json::Value> = (0..3000)
        .map(|i| {
            json!({"id": format!("{i:04}{}", "x".repeat(4092)),
                   "expected_value": 1})
        })
        .collect();
    let e = handle_op("rank", &json!({"actions":actions})).unwrap_err();
    assert!(e.message.contains("budget"), "{}", e.message);
}
