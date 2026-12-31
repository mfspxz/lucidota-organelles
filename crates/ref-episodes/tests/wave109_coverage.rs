use ref_episodes::{handle_op, manifest, mine_episodes, type_counts, EpisodeConfig, Event};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-episodes"))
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

#[test]
fn valid_semantics_preserved_wave109() {
    let v = handle_op("mine", &json!({"events":[[0,0],[1,1]],"type_names":["A","B"],"window_days":1,"min_support":1,"max_len":2})).unwrap();
    assert_eq!(v["episodes"].as_array().unwrap().len(), 3);
    assert_eq!(v["total_windows"], json!(1));
    assert_eq!(v["n_events"], json!(2));
}
#[test]
fn manifest_file_and_schema_bounds_current_wave109() {
    manifest_file_current("episodes.v1.json");
    let c = manifest().contracts;
    let p = &c[0].input_schema["properties"];
    assert_eq!(p["events"]["items"]["type"], json!("array"));
    assert_eq!(p["events"]["items"]["minItems"], json!(2));
    assert_eq!(p["events"]["items"]["maxItems"], json!(2));
    assert_eq!(p["events"]["items"]["items"]["type"], json!("integer"));
    assert_eq!(p["type_names"]["minItems"], json!(1));
    assert_eq!(p["type_names"]["items"]["minLength"], json!(1));
    assert_eq!(p["window_days"]["default"], json!(7));
    assert_eq!(p["min_support"]["default"], json!(20));
    assert_eq!(p["min_support"]["maximum"], json!(9007199254740991u64));
    assert_eq!(p["max_len"]["default"], json!(3));
}
#[test]
fn binary_surface_bounded_wave109() {
    binary_bundle(
        br#"{"op":"mine","input":{"events":[[0,0]],"type_names":["A"],"min_support":1}}"#,
        "mine",
    );
}
#[test]
fn identity_lookalikes_and_exact_min_support_wave109() {
    // Type-name check covered only C0/DEL control: C1 and bidi/invisible
    // lookalikes were distinct types.
    for name in ["A\u{202e}", "A\u{200b}", "A\u{0085}", "A\u{feff}"] {
        assert!(
            handle_op("mine", &json!({"events":[],"type_names":[name]})).is_err(),
            "{name:?}"
        );
    }
    assert!(handle_op(
        "mine",
        &json!({"events":[],"type_names":["A"],"min_support":9007199254740993u64})
    )
    .is_err());
}
#[test]
fn scan_and_output_work_caps_wave109() {
    // Candidate-space and window-entry caps were separate: 66429 candidates
    // each scanning a 2000-event window is ~133M subsequence steps.
    let names: Vec<String> = (0..9).map(|i| format!("T{i}")).collect();
    let mut events: Vec<serde_json::Value> = (0..1992).map(|_| json!([0, 0])).collect();
    for t in 1..9 {
        events.push(json!([0, t]));
    }
    assert!(handle_op(
        "mine",
        &json!({"events":events,"type_names":names,"window_days":1,"min_support":1,"max_len":5})
    )
    .is_err());
    // Output amplification: 4096-char type names cloned into every episode.
    let names: Vec<String> = (0..32)
        .map(|i| format!("{i:02}{}", "x".repeat(4094)))
        .collect();
    let events: Vec<serde_json::Value> = (0..32).map(|i| json!([i, i])).collect();
    assert!(handle_op(
        "mine",
        &json!({"events":events,"type_names":names,"window_days":1,"min_support":1,"max_len":3})
    )
    .is_err());
}
#[test]
fn direct_api_guards_wave109() {
    let cfg = EpisodeConfig {
        window_days: 1,
        min_support: 1,
        max_len: 1,
    };
    // Huge day span allocated one window Vec per day.
    let ev = [
        Event {
            epoch_secs: 0,
            type_idx: 0,
            tz_unknown: false,
        },
        Event {
            epoch_secs: 86_400 * 1_000_000,
            type_idx: 0,
            tz_unknown: false,
        },
    ];
    let (eps, total) = mine_episodes(&ev, &["A".to_string()], &cfg);
    assert!(eps.is_empty() && total == 0);
    // Candidate explosion through the direct API (32 types, max_len 10).
    let names: Vec<String> = (0..32).map(|i| format!("T{i}")).collect();
    let ev: Vec<Event> = (0..32)
        .map(|i| Event {
            epoch_secs: i,
            type_idx: i as usize,
            tz_unknown: false,
        })
        .collect();
    let cfg10 = EpisodeConfig {
        window_days: 1,
        min_support: 1,
        max_len: 10,
    };
    let (eps, total) = mine_episodes(&ev, &names, &cfg10);
    assert!(eps.is_empty() && total == 0);
    // Oversized direct inputs / type-count allocation.
    let ev: Vec<Event> = (0..100_001)
        .map(|_| Event {
            epoch_secs: 0,
            type_idx: 0,
            tz_unknown: false,
        })
        .collect();
    let (eps, total) = mine_episodes(&ev, &["A".to_string()], &cfg);
    assert!(eps.is_empty() && total == 0);
    assert!(type_counts(&[], 100_001).is_empty());
}
