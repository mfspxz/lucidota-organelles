use ref_omni_sprint::{handle_op, manifest};
use serde_json::json;
fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-omni-sprint"))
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
    let missing = ["{\"op\":\"", op, "\"}"].concat();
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
fn valid_semantics_preserved_wave110() {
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
        &json!({"events":[
        {"voronoi_cell_id":"c","epistemic_flag":"POSSIBLE"}]}),
    )
    .unwrap();
    assert_eq!(o["pressure_cells"], json!({"c":2}));
}
#[test]
fn manifest_file_and_schema_bounds_current_wave110() {
    manifest_file_current("omni-sprint.v1.json");
    let c = manifest().contracts;
    assert_eq!(
        c[0].input_schema["properties"]["rows"]["items"]["additionalProperties"],
        json!(false)
    );
    assert_eq!(
        c[0].input_schema["properties"]["root"]["minLength"],
        json!(1)
    );
    assert_eq!(
        c[0].input_schema["properties"]["table_missing"]["default"],
        json!(false)
    );
    assert_eq!(
        c[1].input_schema["properties"]["events"]["items"]["properties"]["epistemic_flag"]["enum"]
            [0],
        json!("FACT")
    );
    assert_eq!(
        c[2].input_schema["properties"]["claims"]["items"]["properties"]["trust_weight"]["maximum"],
        json!(1.0)
    );
}
#[test]
fn binary_surface_bounded_wave110() {
    binary_bundle(br#"{"op":"triage","input":{"events":[]}}"#, "triage");
}
#[test]
fn identity_lookalikes_and_flag_enum_wave110() {
    for bad in ["c\u{202e}x", "c\u{0085}x", "c\u{feff}x"] {
        assert!(
            handle_op(
                "triage",
                &json!({"events":[
            {"voronoi_cell_id":bad,"epistemic_flag":"BULLSHIT"}]})
            )
            .is_err(),
            "{bad:?} cell accepted"
        );
    }
    // Unknown/lowercase flags silently scored as the default class.
    for bad in ["fact", "BOGUS", "Fact"] {
        assert!(
            handle_op(
                "triage",
                &json!({"events":[
            {"voronoi_cell_id":"c","epistemic_flag":bad}]})
            )
            .is_err(),
            "{bad} flag accepted"
        );
        assert!(handle_op(
            "seismic",
            &json!({"root":"r","rows":[
            {"item_uuid":"a","parent_uuid":"r","detail":{"epistemic_flag":bad}}]})
        )
        .is_err());
    }
}
#[test]
fn seismic_truncation_disclosed_and_self_parent_wave110() {
    // Chain of 10001 nodes hit the 10000-link cap and reported a plain
    // FACT_SEISMIC_PROPAGATED with partial velocities, no truncation mark.
    let mut rows = Vec::new();
    for i in 1..=10000 {
        rows.push(
            json!({"item_uuid":format!("n{i}"),"parent_uuid":format!("n{}", i-1),
            "detail":{"epistemic_flag":"FACT"}}),
        );
    }
    let o = handle_op("seismic", &json!({"root":"n0","rows":rows})).unwrap();
    assert_eq!(o["links_evaluated"], json!(10000));
    assert_eq!(o["truncated"], json!(true), "{o}");
    assert!(
        handle_op(
            "seismic",
            &json!({"root":"a","rows":[
        {"item_uuid":"a","parent_uuid":"a"}]})
        )
        .is_err(),
        "self-parent accepted"
    );
}
#[test]
fn triad_raw_evidence_identity_wave110() {
    // Control/bidi bytes and blank evidence embedded verbatim in lines.
    for bad in ["alpha\u{001b}[31m", "alpha\u{202e}x", "   ", ""] {
        assert!(
            handle_op(
                "triad",
                &json!({"compiled_at":"t","claims":[
            {"candidate_timestamp":"t1","evidence_source":"s","trust_weight":0.5,
             "raw_evidence":bad}]})
            )
            .is_err(),
            "{bad:?} raw accepted"
        );
    }
}
