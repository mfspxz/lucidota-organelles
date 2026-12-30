use ref_repo_scanner::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_window_geometry_skip() {
    let o = handle_op(
        "sliding_window",
        &json!({"text":"abcdef","window":3,"step":3}),
    )
    .unwrap();
    assert_eq!(o["chunks"].as_array().unwrap().len(), 2);
    let o = handle_op("char_to_file_line", &json!({"char_pos":5,"geometry":[{"file":"a.py","char_start":0,"char_end":10,"line_count":2}]})).unwrap();
    assert_eq!(o["file"], json!("a.py"));
    let o = handle_op(
        "skip_filter",
        &json!({"paths":["a.py","b.png","node_modules/c.py"]}),
    )
    .unwrap();
    assert_eq!(o["kept"], json!(["a.py"]));
}
#[test]
fn defect_manifest_schemas_closed() {
    let m = serde_json::to_value(manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        assert_eq!(
            c["input_schema"]["additionalProperties"],
            json!(false),
            "{}",
            c["op"]
        );
        assert!(c["input_schema"]["properties"].is_object(), "{}", c["op"]);
    }
    let sw = &m["contracts"][0]["input_schema"]["properties"];
    assert!(sw.get("window").is_some() && sw.get("step").is_some());
    assert_eq!(m["contracts"][3]["input_schema"]["properties"], json!({}));
}
#[test]
fn defect_identity_bounds_and_control() {
    assert!(handle_op("skip_filter", &json!({"paths":["a\nb.py"]})).is_err());
    assert!(handle_op("skip_filter", &json!({"paths":["p".repeat(4097)]})).is_err());
    assert!(handle_op("char_to_file_line", &json!({"char_pos":0,"geometry":[{"file":"f".repeat(4097),"char_start":0,"char_end":1,"line_count":1}]})).is_err());
    assert!(handle_op("char_to_file_line", &json!({"char_pos":0,"geometry":[{"file":"a\nb","char_start":0,"char_end":1,"line_count":1}]})).is_err());
}
#[test]
fn defect_mistyped_scalars_not_masked() {
    let e = handle_op("sliding_window", &json!({"window":"x"})).unwrap_err();
    assert!(e.message.contains("window"), "{}", e.message);
    let e = handle_op("sliding_window", &json!({"text":7,"window":3,"step":"x"})).unwrap_err();
    assert!(e.message.contains("step"), "{}", e.message);
}
#[test]
fn defect_caps_from_shape_before_clone() {
    let mut paths: Vec<_> = (0..100_000).map(|i| json!(format!("p{i}.py"))).collect();
    paths.push(json!(7));
    let e = handle_op("skip_filter", &json!({"paths":paths})).unwrap_err();
    assert!(e.message.contains("cap"), "{}", e.message);
    let mut geo: Vec<_> = (0..100_000)
        .map(|i| json!({"file":"a.py","char_start":i*2,"char_end":i*2+1,"line_count":1}))
        .collect();
    geo.push(json!("x"));
    let e = handle_op("char_to_file_line", &json!({"char_pos":0,"geometry":geo})).unwrap_err();
    assert!(e.message.contains("cap"), "{}", e.message);
}
#[test]
fn guard_defaults_unknown_and_dedup() {
    let o = handle_op("defaults", &json!({})).unwrap();
    assert_eq!(o["default_window"], json!(12000));
    let o = handle_op("char_to_file_line", &json!({"char_pos":99,"geometry":[]})).unwrap();
    assert_eq!(o["file"], json!("unknown"));
    let o = handle_op(
        "sliding_window",
        &json!({"text":"ab ab","window":2,"step":3}),
    )
    .unwrap();
    assert_eq!(o["skipped_duplicates"], json!(1));
}
