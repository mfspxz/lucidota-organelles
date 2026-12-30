use ref_algebra::handle_op;
use serde_json::json;
#[test]
fn valid_defaults_and_provenance_preserved() {
    // absent thresholds keep the file-example decision; absent provenance/scenario keep defaults
    let r = handle_op("risk", &json!({"l":5,"s":5,"e":1,"m":0})).unwrap();
    assert_eq!(r["band"], json!("stop"));
    let r=handle_op("risk",&json!({"l":1,"s":1,"e":0.5,"m":0,"scenario":"s1","provenance":{"state":"proven","source":"lab","detail":"d"}})).unwrap();
    assert_eq!(r["band"], json!("accept"));
    let r = handle_op("contracts", &json!({})).unwrap();
    assert_eq!(r["formula_version"], json!("algebra-primitives-v1"));
}
#[test]
fn unknown_fields_and_unknown_op_code() {
    assert!(handle_op("risk", &json!({"l":1,"s":1,"e":0.5,"m":0,"admin":true})).is_err());
    assert!(handle_op("contracts", &json!({"junk":1})).is_err());
    assert!(handle_op(
        "val_op",
        &json!({"a":1,"b":2,"op":"add","unit":"u","junk":1})
    )
    .is_err());
    assert!(handle_op("base_viability",&json!({"rides":1,"fare":1,"rent_day":0,"licence_day":0,"labour_day":0,"energy_day":0,"faree":9})).is_err());
    let e = handle_op("nope", &json!({})).unwrap_err();
    assert_eq!(e.code, "not_found");
}
#[test]
fn mistyped_provenance_not_silently_defaulted() {
    for p in [
        json!({"state":"provenn","source":"lab"}),
        json!({"state":123,"source":"lab"}),
        json!({"state":"proven","source":123}),
        json!({"state":"proven","source":"lab","detail":[]}),
        json!("lab"),
        json!({"state":"proven","source":"  "}),
        json!({"state":"proven","source":" lab"}),
        json!({"state":"proven","source":"lab","admin":true}),
    ] {
        assert!(
            handle_op(
                "risk",
                &json!({"l":1,"s":1,"e":0.5,"m":0,"provenance":p.clone()})
            )
            .is_err(),
            "provenance {p}"
        );
    }
}
#[test]
fn partial_or_mistyped_thresholds_and_scenario_rejected() {
    for extra in [
        json!({"stop_at":15}),
        json!({"mitigate_at":8}),
        json!({"stop_at":"15","mitigate_at":8}),
        json!({"stop_at":15,"mitigate_at":null}),
        json!({"scenario":123}),
        json!({"scenario":"  "}),
        json!({"scenario":"x".repeat(257)}),
    ] {
        let mut i = json!({"l":1,"s":1,"e":0.5,"m":0});
        i.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        assert!(handle_op("risk", &i).is_err(), "{i}");
    }
    // both thresholds present and valid still work
    assert!(handle_op(
        "risk",
        &json!({"l":5,"s":5,"e":1,"m":0,"stop_at":30,"mitigate_at":8})
    )
    .is_ok());
}
#[test]
fn overflow_is_not_known_never_json_null() {
    for (a, b, op) in [
        (1e308, 10.0, "mul"),
        (1e308, 1e308, "add"),
        (1e308, 1e-308, "div"),
        (-1e308, 1e308, "sub"),
    ] {
        let r = handle_op("val_op", &json!({"a":a,"b":b,"op":op,"unit":"u"})).unwrap();
        assert_eq!(
            r["result"]["kind"],
            json!("not_known"),
            "{a} {op} {b} -> {}",
            r["result"]
        );
        assert_eq!(r["result"]["absence"], json!("false"));
    }
    let r=handle_op("base_viability",&json!({"rides":1e308,"fare":10,"rent_day":0,"licence_day":0,"labour_day":0,"energy_day":0})).unwrap();
    assert_eq!(r["v_day"]["kind"], json!("not_known"), "{}", r["v_day"]);
    // finite arithmetic untouched, -0.0 stays known
    let r = handle_op("val_op", &json!({"a":-0.0,"b":0,"op":"add","unit":"u"})).unwrap();
    assert_eq!(r["result"]["kind"], json!("known"));
}
#[test]
fn unbounded_or_duplicate_collections_and_units_rejected() {
    let mut terms: Vec<_> = (0..10_001)
        .map(|i| json!({"name":format!("t{i}"),"weight":0,"x":0}))
        .collect();
    terms[0]["weight"] = json!(1.0);
    assert!(
        handle_op("tour_score", &json!({"terms":terms})).is_err(),
        "10001 terms"
    );
    assert!(
        handle_op(
            "tour_score",
            &json!({"terms":[{"name":"a","weight":0.5,"x":1},{"name":"a","weight":0.5,"x":0}]})
        )
        .is_err(),
        "duplicate names"
    );
    assert!(
        handle_op(
            "tour_score",
            &json!({"terms":[{"name":" a","weight":1,"x":1}]})
        )
        .is_err(),
        "padded name"
    );
    assert!(
        handle_op(
            "tour_score",
            &json!({"terms":[{"name":"a","weight":1,"x":1,"admin":true}]})
        )
        .is_err(),
        "unknown term field"
    );
    let gains: Vec<_> = (0..10_001).map(|_| json!(1)).collect();
    assert!(
        handle_op(
            "accumulation",
            &json!({"gains":gains,"cap_stat":1000000000,"cap_total":1000000000,"ev_unit":"events"})
        )
        .is_err(),
        "10001 gains"
    );
    assert!(
        handle_op(
            "accumulation",
            &json!({"gains":[1],"cap_stat":10,"cap_total":10,"ev_unit":" events"})
        )
        .is_err(),
        "padded ev_unit"
    );
    assert!(
        handle_op("val_op", &json!({"a":1,"b":2,"op":"add","unit":" u"})).is_err(),
        "padded unit"
    );
    assert!(handle_op("val_op",&json!({"a":{"kind":"known","value":1,"unit":"u","admin":true},"b":2,"op":"add","unit":"u"})).is_err(),"unknown Val field");
    assert!(
        handle_op(
            "val_op",
            &json!({"a":{"kind":"known","value":1,"unit":" "},"b":2,"op":"add","unit":"u"})
        )
        .is_err(),
        "blank Val unit"
    );
}
