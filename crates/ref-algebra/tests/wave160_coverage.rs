//! Wave160: ref-algebra 27 -> 33. 1 valid + 5 defect (HOLD Jan1).
use ref_algebra::handle_op;
use serde_json::json;
fn known(v: f64, unit: &str) -> serde_json::Value {
    json!({"kind":"known","value":v,"unit":unit})
}
#[test]
fn valid_semantics_preserved_wave160() {
    let out = handle_op(
        "base_viability",
        &json!({"rides":10,"fare":5,"rent_day":10,"licence_day":5,"labour_day":10,"energy_day":5}),
    )
    .unwrap();
    assert_eq!(out["v_day"]["value"], json!(20.0));
    let out = handle_op(
        "val_op",
        &json!({"a":known(2.0,"CAD"),"b":known(3.0,"CAD"),"op":"mul","unit":"CAD"}),
    )
    .unwrap();
    assert_eq!(out["result"]["value"], json!(6.0));
}
#[test]
fn extended_invisibles_echo_and_rejection() {
    // U+2800/U+2028/U+2065/U+E0001 lookalikes were canonical identities.
    for bad in [
        "s\u{2800}",
        "s\u{2028}x",
        "s\u{2065}",
        "s\u{e0001}",
        "s\u{2029}",
    ] {
        assert!(
            handle_op("risk", &json!({"l":2,"s":3,"e":0.5,"m":0.1,"scenario":bad})).is_err(),
            "scenario {bad:?}"
        );
        assert!(
            handle_op("val_op", &json!({"a":1,"b":2,"op":"add","unit":bad})).is_err(),
            "unit {bad:?}"
        );
        assert!(
            handle_op(
                "tour_score",
                &json!({"terms":[{"name":bad,"weight":1.0,"x":0.5}]})
            )
            .is_err(),
            "term {bad:?}"
        );
    }
    // Unknown-field echo masked (incl. braille blank) + U+2026 marker.
    let mut input = json!({"a":1,"b":2,"op":"add","unit":"u"});
    input[format!("admin\u{2800}{}", "x".repeat(200))] = json!(true);
    let e = handle_op("val_op", &input).unwrap_err();
    assert!(
        !e.message.contains('\u{2800}') && e.message.contains('\u{2026}'),
        "{:?}",
        e.message
    );
    assert!(e.message.contains("boolean"), "value shape {:?}", e.message);
}
#[test]
fn missing_null_mistyped_distinct() {
    let base = json!({"fare":5,"rent_day":10,"licence_day":5,"labour_day":10,"energy_day":5});
    let m = handle_op("base_viability", &base).unwrap_err().message;
    assert!(m.contains("rides") && m.contains("missing"), "{m}");
    let mut v = base.clone();
    v["rides"] = json!(null);
    let m = handle_op("base_viability", &v).unwrap_err().message;
    assert!(m.contains("rides") && m.contains("null"), "{m}");
    let mut v = base;
    v["rides"] = json!("10");
    let m = handle_op("base_viability", &v).unwrap_err().message;
    assert!(m.contains("rides") && m.contains("string"), "{m}");
    // Optional fields: present-null is not absent.
    let m = handle_op(
        "risk",
        &json!({"l":2,"s":3,"e":0.5,"m":0.1,"scenario":null}),
    )
    .unwrap_err()
    .message;
    assert!(m.contains("scenario") && m.contains("null"), "{m}");
    let m = handle_op(
        "risk",
        &json!({"l":2,"s":3,"e":0.5,"m":0.1,"provenance":null}),
    )
    .unwrap_err()
    .message;
    assert!(m.contains("provenance") && m.contains("null"), "{m}");
    let m = handle_op("tour_score", &json!({"terms":null}))
        .unwrap_err()
        .message;
    assert!(m.contains("terms") && m.contains("null"), "{m}");
    let m = handle_op("tour_score", &json!({})).unwrap_err().message;
    assert!(m.contains("terms") && m.contains("missing"), "{m}");
}
#[test]
fn non_object_and_core_unit_relabel() {
    for (v, word) in [
        (json!([]), "array"),
        (json!(null), "null"),
        (json!("x"), "string"),
        (json!(1), "number"),
    ] {
        let m = handle_op("contracts", &v).unwrap_err().message;
        assert!(m.contains(word), "{m} vs {word}");
    }
    // mul/div silently relabelled explicit operand units to the stated unit.
    assert!(handle_op(
        "val_op",
        &json!({"a":known(2.0,"CAD"),"b":known(3.0,"USD"),"op":"mul","unit":"CAD"})
    )
    .is_err());
    assert!(handle_op(
        "val_op",
        &json!({"a":known(6.0,"CAD"),"b":known(3.0,"USD"),"op":"div","unit":"CAD"})
    )
    .is_err());
    // Plain numbers still adopt the stated unit.
    assert!(handle_op("val_op", &json!({"a":2,"b":3,"op":"mul","unit":"CAD"})).is_ok());
}
#[test]
fn defect_manifest_mutation_and_descriptions() {
    let m = serde_json::to_value(ref_algebra::manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        assert_eq!(c["mutation_class"], json!("read_only"), "{c}");
        assert!(
            c["description"]
                .as_str()
                .unwrap_or("")
                .contains("invisible"),
            "{c}"
        );
    }
}
#[test]
fn defect_term_and_threshold_shapes() {
    // Term missing x / weight collapsed into generic errors.
    let m = handle_op("tour_score", &json!({"terms":[{"name":"a","weight":1.0}]}))
        .unwrap_err()
        .message;
    assert!(m.contains("x") && m.contains("missing"), "{m}");
    let m = handle_op(
        "tour_score",
        &json!({"terms":[{"name":"a","weight":null,"x":0.5}]}),
    )
    .unwrap_err()
    .message;
    assert!(m.contains("weight") && m.contains("null"), "{m}");
    // Threshold present-null named, not "supplied together" only.
    let m = handle_op(
        "risk",
        &json!({"l":2,"s":3,"e":0.5,"m":0.1,"stop_at":null,"mitigate_at":1.0}),
    )
    .unwrap_err()
    .message;
    assert!(m.contains("stop_at") && m.contains("null"), "{m}");
    // Unknown op echo masked + marked.
    let e = handle_op(&format!("nope\u{2800}{}", "x".repeat(200)), &json!({})).unwrap_err();
    assert!(
        !e.message.contains('\u{2800}') && e.message.contains('\u{2026}'),
        "{:?}",
        e.message
    );
}
