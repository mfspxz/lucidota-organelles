//! Wave148 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_omni_sprint::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-omni-sprint"))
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
fn shape_named(op: &str) {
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
fn manifest_readonly() {
    let m = serde_json::to_value(manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        assert_eq!(c["mutation_class"], json!("read_only"), "{c}");
    }
}
fn msg(op: &str, v: &serde_json::Value) -> String {
    handle_op(op, v).unwrap_err().message
}
fn echo_masked() {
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
}
fn schema_needles(needles: &[&str]) {
    manifest_readonly();
    let s = serde_json::to_value(manifest()).unwrap().to_string();
    for needle in needles {
        assert!(s.contains(needle), "missing {needle}: {s}");
    }
}
fn cli_dup(op: &str, input: &str) {
    let p = [
        "{\"op\":\"",
        op,
        "\",\"\\u006fp\":\"",
        op,
        "\",\"input\":",
        input,
        "}",
    ]
    .concat();
    let (ok, _o, err) = run_bin(p.as_bytes());
    assert!(!ok && err.contains("duplicate"), "{err}");
}
fn has(m: &str, a: &str, b: &str) {
    assert!(m.contains(a) && m.contains(b), "{m}");
}
fn claim() -> serde_json::Value {
    json!({"candidate_timestamp":"t1","evidence_source":"s","trust_weight":0.5,
           "raw_evidence":"alpha"})
}

#[test]
fn valid_semantics_preserved_wave148() {
    let o = handle_op(
        "seismic",
        &json!({"root":"r","rows":[
        {"item_uuid":"a","parent_uuid":"r","detail":{"epistemic_flag":"FACT"}},
        {"item_uuid":"b","parent_uuid":"a","detail":{"epistemic_flag":"FACT"}}]}),
    )
    .unwrap();
    assert_eq!(o["links_evaluated"], json!(3));
    assert_eq!(o["wavefront_velocities"]["b"], json!(0.5));
    let o = handle_op(
        "triage",
        &json!({"events":[{"voronoi_cell_id":"c","epistemic_flag":"POSSIBLE"}]}),
    )
    .unwrap();
    assert_eq!(o["pressure_cells"], json!({"c":2}));
    let o = handle_op("triad", &json!({"compiled_at":"t","claims":[claim()]})).unwrap();
    assert!(o["lines"][5]
        .as_str()
        .unwrap()
        .contains("EPISTEMIC_FLAG: POSSIBLE"));
}
#[test]
fn extended_invisibles_echo_and_identity() {
    echo_masked();
    let m = msg("triage", &json!({"events":[],"bogus\u{e0100}":1}));
    assert!(!m.contains('\u{e0100}') && m.contains("bogus"), "{m}");
    for bad in [
        "a\u{e0100}",
        "a\u{3164}\u{2800}",
        "a\u{034f}",
        "a\u{fe0f}",
        "a\u{00a0}b",
    ] {
        assert!(
            handle_op(
                "triage",
                &json!({"events":[{"voronoi_cell_id":bad,"epistemic_flag":"BULLSHIT"}]})
            )
            .is_err(),
            "{bad:?} cell"
        );
        assert!(
            handle_op(
                "seismic",
                &json!({"root":bad,"rows":[{"item_uuid":"a","parent_uuid":"r"}]})
            )
            .is_err(),
            "{bad:?} root"
        );
        assert!(
            handle_op(
                "seismic",
                &json!({"root":"r","rows":[{"item_uuid":bad,"parent_uuid":"r"}]})
            )
            .is_err(),
            "{bad:?} item"
        );
        let mut c = claim();
        c["evidence_source"] = json!(bad);
        assert!(
            handle_op("triad", &json!({"compiled_at":"t","claims":[c]})).is_err(),
            "{bad:?} source"
        );
        let mut c = claim();
        c["raw_evidence"] = json!(format!("alpha{bad}"));
        assert!(
            handle_op("triad", &json!({"compiled_at":"t","claims":[c]})).is_err(),
            "{bad:?} raw"
        );
    }
}
#[test]
fn missing_null_mistyped_distinct() {
    has(&msg("seismic", &json!({"root":"r"})), "rows", "missing");
    has(
        &msg("seismic", &json!({"root":"r","rows":null})),
        "rows",
        "null",
    );
    has(
        &msg("seismic", &json!({"root":"r","rows":"x"})),
        "rows",
        "string",
    );
    has(&msg("seismic", &json!({"rows":[]})), "root", "missing");
    has(
        &msg("seismic", &json!({"rows":[],"root":null})),
        "root",
        "null",
    );
    has(
        &msg("seismic", &json!({"rows":[],"root":42})),
        "root",
        "number",
    );
    has(
        &msg(
            "seismic",
            &json!({"rows":[],"root":"r","table_missing":null}),
        ),
        "table_missing",
        "null",
    );
    has(
        &msg(
            "seismic",
            &json!({"rows":[],"root":"r","table_missing":"x"}),
        ),
        "table_missing",
        "string",
    );
    has(
        &msg("seismic", &json!({"root":"r","rows":[null]})),
        "rows[0]",
        "null",
    );
    has(
        &msg("seismic", &json!({"root":"r","rows":["x"]})),
        "rows[0]",
        "string",
    );
    has(
        &msg("seismic", &json!({"root":"r","rows":[{}]})),
        "rows[0].item_uuid",
        "missing",
    );
    has(
        &msg("seismic", &json!({"root":"r","rows":[{"item_uuid":null}]})),
        "rows[0].item_uuid",
        "null",
    );
    has(
        &msg(
            "seismic",
            &json!({"root":"r","rows":[{"item_uuid":"a","parent_uuid":42}]}),
        ),
        "rows[0].parent_uuid",
        "number",
    );
    has(
        &msg(
            "seismic",
            &json!({"root":"r","rows":[{"item_uuid":"a","detail":null}]}),
        ),
        "rows[0].detail",
        "null",
    );
    has(
        &msg(
            "seismic",
            &json!({"root":"r","rows":[{"item_uuid":"a","detail":{"epistemic_flag":null}}]}),
        ),
        "rows[0].detail.epistemic_flag",
        "null",
    );
    has(&msg("triage", &json!({})), "events", "missing");
    has(&msg("triage", &json!({"events":null})), "events", "null");
    has(
        &msg("triage", &json!({"events":[null]})),
        "events[0]",
        "null",
    );
    has(
        &msg("triage", &json!({"events":[{}]})),
        "events[0].voronoi_cell_id",
        "missing",
    );
    has(
        &msg("triage", &json!({"events":[{"voronoi_cell_id":42}]})),
        "events[0].voronoi_cell_id",
        "number",
    );
    has(
        &msg(
            "triage",
            &json!({"events":[{"voronoi_cell_id":"c","epistemic_flag":null}]}),
        ),
        "events[0].epistemic_flag",
        "null",
    );
    has(
        &msg("triad", &json!({"compiled_at":"t"})),
        "claims",
        "missing",
    );
    has(
        &msg("triad", &json!({"compiled_at":"t","claims":null})),
        "claims",
        "null",
    );
    has(
        &msg("triad", &json!({"claims":[]})),
        "compiled_at",
        "missing",
    );
    has(
        &msg("triad", &json!({"claims":[],"compiled_at":null})),
        "compiled_at",
        "null",
    );
    has(
        &msg("triad", &json!({"claims":[],"compiled_at":42})),
        "compiled_at",
        "number",
    );
    has(
        &msg("triad", &json!({"compiled_at":"t","claims":[null]})),
        "claims[0]",
        "null",
    );
    let mut c = claim();
    c.as_object_mut().unwrap().remove("candidate_timestamp");
    has(
        &msg("triad", &json!({"compiled_at":"t","claims":[c]})),
        "claims[0].candidate_timestamp",
        "missing",
    );
    let mut c = claim();
    c["evidence_source"] = json!(null);
    has(
        &msg("triad", &json!({"compiled_at":"t","claims":[c]})),
        "claims[0].evidence_source",
        "null",
    );
    let mut c = claim();
    c["trust_weight"] = json!("x");
    has(
        &msg("triad", &json!({"compiled_at":"t","claims":[c]})),
        "claims[0].trust_weight",
        "string",
    );
    let mut c = claim();
    c.as_object_mut().unwrap().remove("raw_evidence");
    has(
        &msg("triad", &json!({"compiled_at":"t","claims":[c]})),
        "claims[0].raw_evidence",
        "missing",
    );
    let mut c = claim();
    c["raw_evidence"] = json!(42);
    has(
        &msg("triad", &json!({"compiled_at":"t","claims":[c]})),
        "claims[0].raw_evidence",
        "number",
    );
}
#[test]
fn non_object_and_core_disclosure() {
    shape_named("seismic");
    shape_named("triage");
    shape_named("triad");
    // Disconnected nodes were silently omitted from a plain
    // FACT_SEISMIC_PROPAGATED result.
    let o = handle_op(
        "seismic",
        &json!({"root":"r","rows":[
        {"item_uuid":"a","parent_uuid":"r","detail":{"epistemic_flag":"FACT"}},
        {"item_uuid":"z","parent_uuid":"y","detail":{"epistemic_flag":"FACT"}}]}),
    )
    .unwrap();
    assert_eq!(o["total_nodes_vibrated"], json!(2), "{o}");
    assert_eq!(o["unreachable_nodes"], json!(["y", "z"]), "{o}");
    // raw_evidence past 400 chars was silently cut in compiled lines.
    let mut c = claim();
    c["raw_evidence"] = json!("x".repeat(401));
    let o = handle_op("triad", &json!({"compiled_at":"t","claims":[c]})).unwrap();
    assert_eq!(o["raw_evidence_truncated_count"], json!(1), "{o}");
    assert!(o["lines"][5].as_str().unwrap().contains('\u{2026}'), "{o}");
    let o = handle_op("triad", &json!({"compiled_at":"t","claims":[claim()]})).unwrap();
    assert_eq!(o["raw_evidence_truncated_count"], json!(0), "{o}");
}
#[test]
fn manifest_mutation_and_schema_declared() {
    schema_needles(&[
        "unreachable_nodes disclosed",
        "10000 link cap",
        "parent_uuid must differ from item_uuid",
        "high pressure > 50",
        "raw_evidence truncated at 400 chars disclosed",
        "no invisible/format characters",
    ]);
}
#[test]
fn cli_duplicate_keys_rejected() {
    cli_dup("triage", "{\"events\":[]}");
    let (ok, _o, err) =
        run_bin(br#"{"op":"triage","input":{"events":[],"events":[{"voronoi_cell_id":"c"}]}}"#);
    assert!(!ok && err.contains("duplicate"), "{err}");
    let (ok, _o, err) = run_bin(
        br#"{"op":"triage","input":{"events":[{"voronoi_cell_id":"c","voronoi_cell_id":"d"}]}}"#,
    );
    assert!(!ok && err.contains("duplicate"), "{err}");
}
