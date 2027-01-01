//! Wave149 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_cpd_ensemble::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-cpd-ensemble"))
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
fn msg(op: &str, v: &serde_json::Value) -> String {
    handle_op(op, v).unwrap_err().message
}
fn has(m: &str, a: &str, b: &str) {
    assert!(m.contains(a) && m.contains(b), "{m}");
}
fn invisible_echo(good_op: &str, good: serde_json::Value) {
    let bad = format!("x\u{e0100}\u{3164}\u{2800}{}", "y".repeat(100));
    let e = handle_op(&bad, &json!({})).unwrap_err();
    assert!(
        !e.message.contains('\u{e0100}')
            && !e.message.contains('\u{3164}')
            && !e.message.contains('\u{2800}'),
        "leaked {:?}",
        e.message
    );
    assert!(e.message.contains('\u{2026}'), "no marker {}", e.message);
    assert!(e.message.contains("unknown op"), "{}", e.message);
    let mut v = good.clone();
    v.as_object_mut()
        .unwrap()
        .insert("bogus\u{e0100}".into(), json!(1));
    let m = msg(good_op, &v);
    assert!(!m.contains('\u{e0100}') && m.contains("bogus"), "{m}");
}
fn non_object(op: &str) {
    for (v, word) in [
        (json!([]), "array"),
        (json!(null), "null"),
        (json!("x"), "string"),
        (json!(1), "number"),
        (json!(true), "boolean"),
    ] {
        let e = handle_op(op, &v).unwrap_err();
        assert!(
            e.message.contains("object") && e.message.contains(word),
            "{word}: {}",
            e.message
        );
    }
}
fn manifest_check(needles: &[&str]) {
    let m = serde_json::to_value(manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        assert_eq!(c["mutation_class"], json!("read_only"), "{c}");
    }
    let s = m.to_string();
    for needle in needles {
        assert!(s.contains(needle), "missing {needle}: {s}");
    }
}
fn dup_check(valid: &str, dup_input: &str) {
    let p = [
        "{\"op\":\"",
        valid,
        "\",\"\\u006fp\":\"",
        valid,
        "\",\"input\":{}}",
    ]
    .concat();
    let (ok, _o, err) = run_bin(p.as_bytes());
    assert!(!ok && err.contains("duplicate"), "{err}");
    let (ok, _o, err) = run_bin(dup_input.as_bytes());
    assert!(!ok && err.contains("duplicate"), "{err}");
}

#[test]
fn valid_semantics_preserved_wave149() {
    let v = handle_op(
        "vote",
        &json!({"detectors":[
        {"detector":"d1","points":[10]},{"detector":"d2","points":[11]}]}),
    )
    .unwrap();
    assert_eq!(v["confirmed"], json!([11]));
    assert_eq!(v["boundaries"][0]["votes"], json!(2));
}
#[test]
fn extended_invisibles_echo_and_rejection() {
    invisible_echo("vote", json!({"detectors":[{"detector":"d","points":[1]}]}));
    for bad in ["d\u{e0100}", "d\u{3164}\u{2800}", "d\u{034f}"] {
        assert!(
            handle_op(
                "vote",
                &json!({"detectors":[{"detector":bad,"points":[1]}]})
            )
            .is_err(),
            "{bad:?} detector accepted"
        );
    }
}
#[test]
fn missing_null_mistyped_distinct() {
    has(&msg("vote", &json!({})), "detectors", "missing");
    has(
        &msg("vote", &json!({"detectors":null})),
        "detectors",
        "null",
    );
    has(
        &msg("vote", &json!({"detectors":[{"points":[1]}]})),
        "detector",
        "missing",
    );
    has(
        &msg("vote", &json!({"detectors":[{"detector":"d"}]})),
        "points",
        "missing",
    );
    has(
        &msg(
            "vote",
            &json!({"detectors":[{"detector":"d","points":[1,null]}]}),
        ),
        "points[1]",
        "null",
    );
    has(
        &msg(
            "vote",
            &json!({"detectors":[{"detector":"d","points":[1]}],"tolerance":null}),
        ),
        "tolerance",
        "null",
    );
    has(
        &msg(
            "vote",
            &json!({"detectors":[{"detector":"d","points":[1]}],"min_votes":"x"}),
        ),
        "min_votes",
        "string",
    );
    has(
        &msg(
            "vote",
            &json!({"detectors":[{"detector":"d","points":[1]}],"series":[1,null]}),
        ),
        "series[1]",
        "null",
    );
}
#[test]
fn non_object_and_core_duplicate_detector_merged() {
    non_object("vote");
    // Direct API: duplicate detector entries merged (one vote), points
    // not silently dropped with the second entry.
    let dets = vec![
        ref_cpd_ensemble::DetectorVotes {
            detector: "d1".into(),
            points: vec![10],
        },
        ref_cpd_ensemble::DetectorVotes {
            detector: "d1".into(),
            points: vec![50],
        },
        ref_cpd_ensemble::DetectorVotes {
            detector: "d2".into(),
            points: vec![51],
        },
    ];
    let b = ref_cpd_ensemble::ensemble_vote(&dets, &ref_cpd_ensemble::EnsembleConfig::default());
    assert_eq!(b.len(), 2, "{b:?}");
    assert_eq!(b[1].members, vec![50, 51]);
    assert_eq!(b[1].votes, 2);
    assert!(b[1].confirmed);
    assert_eq!(b[0].votes, 1);
}
#[test]
fn manifest_mutation_and_schema_declared() {
    manifest_check(&[
        "detectors 1..=100000 unique names; points unique per detector capped 100000 total",
        "tolerance default 7 in [0, 1000000]; min_votes default 2 positive",
        "series capped 1000000 finite; integers within 2^53",
        "diameter-bounded clusters; median representative",
    ]);
}
#[test]
fn cli_duplicate_keys_rejected() {
    dup_check(
        "vote",
        r#"{"op":"vote","input":{"detectors":[{"detector":"d","points":[1]}],"tolerance":7,"tolerance":8}}"#,
    );
}
