use ref_algebra::domains::{Fraction, NonNegative};
use ref_algebra::handle_op;
use ref_algebra::value::{Computation, Provenance, State, Val};
use serde_json::json;
fn known(v: f64, unit: &str) -> serde_json::Value {
    json!({"kind":"known","value":v,"unit":unit})
}
#[test]
fn valid_formulas_preserved() {
    let out = handle_op(
        "base_viability",
        &json!({"rides":10,"fare":5,"rent_day":10,"licence_day":5,"labour_day":10,"energy_day":5}),
    )
    .unwrap();
    assert_eq!(out["v_day"]["value"], json!(20.0));
    let out = handle_op(
        "val_op",
        &json!({"a":known(1.0,"CAD"),"b":known(2.0,"CAD"),"op":"add","unit":"CAD"}),
    )
    .unwrap();
    assert_eq!(out["result"]["value"], json!(3.0));
}
#[test]
fn defect_explicit_unit_mismatch_in_formulas() {
    // Rides stated in USD is not rides/day.
    assert!(handle_op(
        "base_viability",
        &json!({"rides":known(10.0,"USD"),"fare":5,"rent_day":10,"licence_day":5,"labour_day":10,"energy_day":5})
    )
    .is_err());
    assert!(handle_op(
        "tour_score",
        &json!({"terms":[{"name":"a","weight":1.0,"x":known(0.5,"CAD")}]})
    )
    .is_err());
    assert!(handle_op(
        "risk",
        &json!({"l":2,"s":3,"e":known(0.5,"percent"),"m":0.1})
    )
    .is_err());
    assert!(handle_op(
        "accumulation",
        &json!({"gains":[known(1.0,"USD")],"cap_stat":10,"cap_total":100,"ev_unit":"events"})
    )
    .is_err());
    assert!(handle_op(
        "accumulation",
        &json!({"gains":[1],"cap_stat":known(10.0,"kg"),"cap_total":100,"ev_unit":"events"})
    )
    .is_err());
    // Matching explicit units still compute.
    assert!(handle_op(
        "accumulation",
        &json!({"gains":[known(1.0,"events/day")],"cap_stat":known(10.0,"events"),"cap_total":known(100.0,"events"),"ev_unit":"events"})
    )
    .is_ok());
}
#[test]
fn defect_accumulation_total_overflow_cap_check_fails() {
    let out = handle_op(
        "accumulation",
        &json!({"gains":[1e308,1e308],"cap_stat":1e308,"cap_total":1e308,"ev_unit":"events"}),
    )
    .unwrap();
    assert_eq!(out["final_ev"]["value"], json!(1e308));
    assert_eq!(out["total"]["kind"], json!("not_known"));
    assert_eq!(
        out["cap_check"],
        json!("fail"),
        "total provably exceeds cap_total, not unknown: {out}"
    );
}
#[test]
fn defect_provenance_detail_chars_and_controls() {
    // 60k two-byte chars = 120k bytes: schema maxLength counts chars.
    let detail = "é".repeat(60_000);
    assert!(handle_op("val_op", &json!({"a":1,"b":2,"op":"add","unit":"u"})).is_ok());
    assert!(handle_op(
        "risk",
        &json!({"l":2,"s":3,"e":0.5,"m":0.1,
                "provenance":{"state":"claimed","source":"s","detail":detail}})
    )
    .is_ok());
    for detail in ["bad\u{202e}detail", "bad\u{7f}detail", "bad\u{200b}detail"] {
        assert!(
            handle_op(
                "risk",
                &json!({"l":2,"s":3,"e":0.5,"m":0.1,
                        "provenance":{"state":"claimed","source":"s","detail":detail}})
            )
            .is_err(),
            "detail {detail:?}"
        );
    }
    // Unknown-field echo masked + truncation marked.
    let mut input = json!({"a":1,"b":2,"op":"add","unit":"u"});
    input[format!("admin\u{202e}{}", "x".repeat(200))] = json!(true);
    let e = handle_op("val_op", &input).unwrap_err();
    assert!(
        !e.message.contains('\u{202e}') && e.message.contains('\u{2026}'),
        "{:?}",
        e.message
    );
}
#[test]
fn defect_val_reason_and_nonfinite_operand() {
    for reason in ["", "   ", "no\u{202e}record", " padded "] {
        assert!(
            handle_op(
                "val_op",
                &json!({"a":{"kind":"not_known","absence":"unknown","reason":reason},
                        "b":1,"op":"add","unit":"u"})
            )
            .is_err(),
            "reason {reason:?}"
        );
    }
    // Reason concatenation must not grow without bound.
    let a = Val::unknown(&"r".repeat(4000));
    let b = Val::unknown(&"s".repeat(4000));
    let out = a.add(&b, "u");
    assert!(
        out.reason().unwrap().chars().count() <= 4096,
        "reason grew to {}",
        out.reason().unwrap().chars().count()
    );
    // A manufactured non-finite Known must not min() into a Known.
    let out = Val::known(f64::INFINITY, "u").min_with(&Val::known(5.0, "u"), "u");
    assert!(out.is_not_known(), "{out:?}");
    let out = Val::known(f64::NAN, "u").add(&Val::known(1.0, "u"), "u");
    assert!(out.is_not_known(), "{out:?}");
}
#[test]
fn defect_computation_identity_and_provenance_deserialize() {
    let mk = |v: f64| {
        Computation {
            formula: "F".into(),
            formula_version: "v1".into(),
            form: "x".into(),
            applies_to: "a".into(),
            scenario: "s".into(),
            inputs: vec![],
            output: Val::known(v, "u"),
            derived: vec![],
            id: String::new(),
        }
        .finalise()
        .id
    };
    assert_eq!(mk(0.0), mk(-0.0), "-0 and 0 are the same computation");
    assert_eq!(
        NonNegative::new(-0.0, "n").unwrap().get().to_bits(),
        0.0f64.to_bits()
    );
    assert_eq!(
        Fraction::new(-0.0, "f").unwrap().get().to_bits(),
        0.0f64.to_bits()
    );
    for bad in [
        json!({"state":"claimed","source":"","detail":""}),
        json!({"state":"claimed","source":"  ","detail":""}),
        json!({"state":"claimed","source":"s","detail":"","admin":true}),
    ] {
        assert!(
            serde_json::from_value::<Provenance>(bad.clone()).is_err(),
            "{bad}"
        );
    }
    let ok: Provenance =
        serde_json::from_value(json!({"state":"claimed","source":"s","detail":"d"})).unwrap();
    assert_eq!(ok.state, State::Claimed);
}
