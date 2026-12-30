use ref_epistemic::{handle_op, manifest};
use serde_json::json;
fn sha() -> String {
    "a".repeat(64)
}
#[test]
fn valid_semantics_preserved76() {
    let o = handle_op("abductive_hypothesis", &json!({})).unwrap();
    assert_eq!(o["label"], json!("POSSIBLE"));
    assert_eq!(o["generated_at"], json!(""));
    assert_eq!(o["evidence_refs"], json!([]));
    // pinned truncations: rationale 512 chars, refs 256 chars / 32 entries
    let o = handle_op(
        "certainty",
        &json!({"label":"FACT","confidence_bps":9000,
        "authority_class":"x","rationale":"r".repeat(600),
        "evidence_refs":vec!["e".repeat(300);40]}),
    )
    .unwrap();
    assert_eq!(o["rationale"].as_str().unwrap().chars().count(), 512);
    assert_eq!(o["evidence_refs"].as_array().unwrap().len(), 32);
    assert_eq!(o["evidence_refs"][0].as_str().unwrap().chars().count(), 256);
    let o = handle_op("normalize_flag", &json!({})).unwrap();
    assert_eq!(o["label"], json!("SURE_MAYBE"));
}
#[test]
fn manifest_schemas_closed76() {
    let m = serde_json::to_value(manifest()).unwrap();
    let want: Vec<(&str, Vec<&str>)> = vec![
        (
            "certainty",
            vec![
                "label",
                "confidence_bps",
                "authority_class",
                "rationale",
                "evidence_refs",
                "generated_at",
            ],
        ),
        (
            "filesystem_observation",
            vec!["sha256", "path", "mtime_utc", "generated_at"],
        ),
        (
            "parser_extraction",
            vec![
                "sha256",
                "extract_method",
                "injection_detected",
                "generated_at",
            ],
        ),
        (
            "abductive_hypothesis",
            vec!["rationale", "evidence_refs", "generated_at"],
        ),
        (
            "comment_prior",
            vec!["rationale", "evidence_refs", "generated_at"],
        ),
        (
            "contradiction",
            vec!["rationale", "evidence_refs", "generated_at"],
        ),
        ("normalize_flag", vec!["value", "default"]),
    ];
    for c in m["contracts"].as_array().unwrap() {
        let s = &c["input_schema"];
        assert_eq!(s["additionalProperties"], json!(false), "{}", c["op"]);
        let (_, keys) = want
            .iter()
            .find(|(op, _)| *op == c["op"].as_str().unwrap())
            .unwrap();
        for k in keys {
            assert!(s["properties"].get(k).is_some(), "{} {k}", c["op"]);
        }
    }
}
#[test]
fn identity_and_echo_bounds76() {
    let base = |patch: serde_json::Value| {
        let mut i =
            json!({"label":"FACT","confidence_bps":1,"authority_class":"x","rationale":"r"});
        i.as_object_mut()
            .unwrap()
            .extend(patch.as_object().unwrap().clone());
        i
    };
    assert!(handle_op(
        "certainty",
        &base(json!({"authority_class":"x".repeat(4097)}))
    )
    .is_err());
    assert!(handle_op("certainty", &base(json!({"authority_class":"a\nb"}))).is_err());
    assert!(handle_op("certainty", &base(json!({"generated_at":"x".repeat(4097)}))).is_err());
    assert!(handle_op(
        "certainty",
        &base(json!({"evidence_refs":["e".repeat(4097)]}))
    )
    .is_err());
    assert!(handle_op(
        "filesystem_observation",
        &json!({"sha256":sha(),"path":"p".repeat(4097)})
    )
    .is_err());
    assert!(handle_op(
        "filesystem_observation",
        &json!({"sha256":sha(),"path":"/x","mtime_utc":"m".repeat(4097)})
    )
    .is_err());
    assert!(handle_op(
        "parser_extraction",
        &json!({"sha256":sha(),"extract_method":"a\nb"})
    )
    .is_err());
    assert!(handle_op("normalize_flag", &json!({"value":"x".repeat(4097)})).is_err());
    let e = handle_op("certainty", &base(json!({"label":"x".repeat(5000)}))).unwrap_err();
    assert!(e.message.len() < 200, "{}", e.message.len());
    let e = handle_op("normalize_flag", &json!({"default":"x".repeat(5000)})).unwrap_err();
    assert!(e.message.len() < 200, "{}", e.message.len());
    let mut i = json!({});
    i["z".repeat(5000)] = json!(1);
    assert!(handle_op("contradiction", &i).unwrap_err().message.len() < 200);
    assert!(
        handle_op(&"z".repeat(5000), &json!({}))
            .unwrap_err()
            .message
            .len()
            < 200
    );
}
#[test]
fn optional_first76() {
    let e = handle_op("certainty", &json!({"evidence_refs":"x"})).unwrap_err();
    assert!(e.message.contains("evidence_refs"), "{}", e.message);
    let e = handle_op("certainty", &json!({"generated_at":42})).unwrap_err();
    assert!(e.message.contains("generated_at"), "{}", e.message);
    let e = handle_op("filesystem_observation", &json!({"mtime_utc":42})).unwrap_err();
    assert!(e.message.contains("mtime_utc"), "{}", e.message);
    let e = handle_op("parser_extraction", &json!({"injection_detected":"x"})).unwrap_err();
    assert!(e.message.contains("injection_detected"), "{}", e.message);
    let e = handle_op(
        "abductive_hypothesis",
        &json!({"rationale":42,"generated_at":42}),
    )
    .unwrap_err();
    assert!(e.message.contains("generated_at"), "{}", e.message);
}
#[test]
fn refs_shape_cap_before_clone76() {
    // refs were cloned via str_list before the 100000 cap was checked:
    // a mistyped first entry masked the cap error
    let mut refs: Vec<serde_json::Value> = vec![json!(7)];
    refs.extend((0..100_000).map(|_| json!("e")));
    let e = handle_op("abductive_hypothesis", &json!({"evidence_refs":refs})).unwrap_err();
    assert!(e.message.contains("evidence_refs exceeds"), "{}", e.message);
}
#[test]
fn guard_property76() {
    for op in ["abductive_hypothesis", "comment_prior", "contradiction"] {
        let o = handle_op(op, &json!({})).unwrap();
        let bps = o["confidence_bps"].as_i64().unwrap();
        assert!((0..=10000).contains(&bps));
    }
    let o = handle_op("normalize_flag", &json!({"value":" fact "})).unwrap();
    assert_eq!(o["label"], json!("FACT"));
    let o = handle_op("normalize_flag", &json!({"value":o["label"]})).unwrap();
    assert_eq!(o["label"], json!("FACT"));
}
