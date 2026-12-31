//! Wave99 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_infotaxis::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-infotaxis"))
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
    let o = handle_op("entropy", &json!({"probabilities":[1,1]})).unwrap();
    assert!((o["entropy"].as_f64().unwrap() - std::f64::consts::LN_2).abs() < 1e-12);
    let o = handle_op(
        "best_action",
        &json!({"actions":{"b":[0.5,[1,1],[1,1]],"a":[0.5,[1,1],[1,1]]}}),
    )
    .unwrap();
    assert_eq!(o["action"], json!("a"));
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
    let mut v = json!({"probabilities":[1]});
    v[big.clone()] = json!(1);
    let e = handle_op("entropy", &v).unwrap_err();
    assert!(
        e.message.len() <= 200 && !e.message.contains('\u{202e}'),
        "field echo unbounded/unmasked"
    );
}

#[test]
fn manifest_file_and_schema_bounds_current_wave99() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/manifests/infotaxis.v1.json");
    let file: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(
        file,
        serde_json::to_value(manifest()).unwrap(),
        "manifest file stale"
    );

    // Schema admitted empty/negative masses the handler refuses, and
    // actions values were untyped (handler requires [p_hit,hit,miss]).
    let c = manifest().contracts;
    for (i, k) in [(0, "probabilities"), (1, "hit_state"), (1, "miss_state")] {
        let p = &c[i].input_schema["properties"][k];
        assert_eq!(p["minItems"], json!(1), "{k} empty admitted");
        assert_eq!(p["items"]["minimum"], json!(0), "{k} negative admitted");
    }
    let ap = &c[2].input_schema["properties"]["actions"]["additionalProperties"];
    assert_eq!(ap["type"], json!("array"), "actions values untyped");
    assert_eq!(ap["minItems"], json!(3));
    assert_eq!(ap["maxItems"], json!(3));
}

#[test]
fn action_identity_canonical_wave99() {
    // Padded/invisible/bidi/unbounded action names minted lookalike
    // identities and were echoed into output.
    for name in [" a ", "a\u{200b}", "a\u{202e}"] {
        let mut actions = serde_json::Map::new();
        actions.insert(name.to_string(), json!([0, [1], [1]]));
        assert!(
            handle_op("best_action", &json!({"actions": actions})).is_err(),
            "lookalike action name accepted: {name:?}"
        );
    }
    let mut actions = serde_json::Map::new();
    actions.insert("x".repeat(4097), json!([0, [1], [1]]));
    assert!(handle_op("best_action", &json!({"actions": actions})).is_err());
}

#[test]
fn best_action_total_work_budget_wave99() {
    // Actions capped at 100000 and each state at 1000000, but total
    // state elements across actions were unbounded work.
    let state = vec![1; 600];
    let mut actions = serde_json::Map::new();
    for i in 0..20_000 {
        actions.insert(format!("a{i}"), json!([0, state, state]));
    }
    let e = handle_op("best_action", &json!({"actions": actions})).unwrap_err();
    assert!(e.message.contains("work budget"), "{}", e.message);
}

#[test]
fn binary_surface_wave99() {
    // Binary read stdin unbounded before parsing.
    let mut big = vec![b' '; 17 * 1024 * 1024];
    big.extend_from_slice(br#"{"op":"entropy","input":{"probabilities":[1,1]}}"#);
    let (ok, _o, err) = run_bin(&[], &big);
    assert!(!ok && err.contains("stdin"), "unbounded stdin accepted");
    // Mistyped op became "", missing input became null, extra envelope
    // fields and unknown CLI args were ignored, --manifest accepted
    // trailing junk.
    let (ok, _o, err) = run_bin(&[], br#"{"op":42,"input":{}}"#);
    assert!(!ok && err.contains("envelope"), "mistyped op: {err}");
    let (ok, _o, err) = run_bin(&[], br#"{"op":"entropy"}"#);
    assert!(!ok && err.contains("envelope"), "missing input: {err}");
    let mut extra = br#"{"op":"entropy","input":{"probabilities":[1,1]}}"#.to_vec();
    extra.pop();
    extra.extend_from_slice(br#","evil":1}"#);
    let (ok, _o, _e) = run_bin(&[], &extra);
    assert!(!ok, "extra envelope field accepted");
    let (ok, _o, _e) = run_bin(
        &["--bogus"],
        br#"{"op":"entropy","input":{"probabilities":[1,1]}}"#,
    );
    assert!(!ok, "unknown CLI arg ignored");
    let (ok, _o, _e) = run_bin(&["--manifest", "extra"], b"");
    assert!(!ok, "--manifest with extra arg accepted");
    let (ok, out, _e) = run_bin(&["--manifest"], b"");
    assert!(ok && out.contains("\"name\""), "{out}");
    let (ok, out, _e) = run_bin(&[], br#"{"op":"entropy","input":{"probabilities":[1,1]}}"#);
    assert!(ok && out.contains("entropy"), "{out}");
}
