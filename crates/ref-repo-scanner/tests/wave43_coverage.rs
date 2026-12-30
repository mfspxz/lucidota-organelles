use ref_repo_scanner::handle_op;
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    let o = handle_op("sliding_window", &json!({"text":"","window":4,"step":2})).unwrap();
    assert_eq!(o["chunks"], json!([]));
    let o = handle_op("skip_filter", &json!({"paths":[]})).unwrap();
    assert_eq!(o["kept"], json!([]));
    // duplicate paths preserved; geometry gap is unknown
    let o = handle_op(
        "skip_filter",
        &json!({"paths":["src/main.rs","src/main.rs"]}),
    )
    .unwrap();
    assert_eq!(o["kept"], json!(["src/main.rs", "src/main.rs"]));
    let o = handle_op(
        "char_to_file_line",
        &json!({"char_pos":50,"geometry":[
        {"file":"a.rs","char_start":0,"char_end":10,"line_count":2},
        {"file":"a.rs","char_start":100,"char_end":110,"line_count":2}]}),
    )
    .unwrap();
    assert_eq!(o, json!({"file":"unknown","line":0}));
}
#[test]
fn unknown_fields_and_op_rejected() {
    assert!(handle_op(
        "sliding_window",
        &json!({"text":"abc","window":2,"step":1,"windw":9})
    )
    .is_err());
    assert!(handle_op("defaults", &json!({"text":"abc"})).is_err());
    assert!(handle_op("defaults", &json!("x")).is_err());
    assert!(handle_op(
        "char_to_file_line",
        &json!({"char_pos":0,"geometry":[
        {"file":"a.rs","char_start":0,"char_end":10,"line_count":2,"lines":2}]})
    )
    .is_err());
    assert!(handle_op("skip_filter", &json!({"paths":[],"exts":[".png"]})).is_err());
    let e = handle_op("nope", &json!({})).unwrap_err();
    assert_eq!(e.code, "not_found");
}
#[test]
fn padded_path_identity_rejected() {
    // trailing space evaded the extension filter; padded dir evaded dir filter
    for p in ["a.png ", " a.rs", "node_modules /x.js", "src/main.rs "] {
        assert!(
            handle_op("skip_filter", &json!({"paths":[p]})).is_err(),
            "{p:?}"
        );
    }
    assert!(handle_op(
        "char_to_file_line",
        &json!({"char_pos":0,"geometry":[
        {"file":" a.rs","char_start":0,"char_end":10,"line_count":2}]})
    )
    .is_err());
}
#[test]
fn unbounded_inputs_capped() {
    let text = "a".repeat(1_000_001);
    assert!(handle_op(
        "sliding_window",
        &json!({"text":text,"window":2000000,"step":2000000})
    )
    .is_err());
    let paths: Vec<_> = (0..100_001).map(|i| format!("src/f{i}.rs")).collect();
    assert!(handle_op("skip_filter", &json!({"paths":paths})).is_err());
    let geo: Vec<_> = (0..100_001)
        .map(|i| json!({"file":"a.rs","char_start":i*10,"char_end":i*10+5,"line_count":1}))
        .collect();
    assert!(handle_op("char_to_file_line", &json!({"char_pos":0,"geometry":geo})).is_err());
}
#[test]
fn chunk_count_and_work_capped() {
    let text = "a".repeat(100_001);
    assert!(handle_op("sliding_window", &json!({"text":text,"window":1,"step":1})).is_err());
}
#[test]
fn line_calc_no_overflow() {
    // f64 ratio rounded to 1.0, *i64::MAX as f64 = 2^63, cast saturated, +1 overflowed
    let end: u64 = 1 << 62;
    let lines: i64 = i64::MAX;
    let o = handle_op(
        "char_to_file_line",
        &json!({"char_pos":end-1,"geometry":[
        {"file":"a.rs","char_start":0,"char_end":end,"line_count":lines}]}),
    )
    .unwrap();
    let expect = ((end - 1) as u128 * lines as u128 / end as u128 + 1) as u64;
    assert_eq!(o["line"], json!(expect));
}
