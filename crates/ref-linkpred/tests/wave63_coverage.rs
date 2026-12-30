//! Wave63 coverage: unknown/cross-op fields, optionals before parse,
//! integral floats, identity uniqueness, candidate work budget (HOLD Jan1).
use ref_linkpred::{handle_op, manifest};
use serde_json::json;

#[test]
fn valid_semantics_preserved() {
    let inp = json!({"n":3,"edges":[[0,1],[1,2]],"pairs":[[0,2]]});
    let r = handle_op("scores", &inp).unwrap();
    assert_eq!(r["scores"][0]["cn"], 1.0);
    assert_eq!(r["scores"][0]["resource_allocation"], 0.5);
    let p = handle_op("predict", &json!({"n":3,"edges":[[0,1],[1,2]]})).unwrap();
    assert_eq!(p["predictions"][0]["date"], "unspecified");
    assert_eq!(p["predictions"][0]["subject"], "0");
    assert_eq!(p["predictions"][0]["object"], "2");
}

#[test]
fn unknown_and_cross_op_fields_rejected() {
    // Cross-op fields were ignored (pairs on candidates, sample_cap on
    // predict, date on evaluate, seed on scores); schemas were open.
    for (op, v) in [
        (
            "candidates",
            json!({"n":3,"edges":[[0,1],[1,2]],"pairs":[[0,2]]}),
        ),
        (
            "predict",
            json!({"n":3,"edges":[[0,1],[1,2]],"sample_cap":5}),
        ),
        (
            "evaluate",
            json!({"n":3,"edges":[[0,1],[1,2]],"date":"2026-12-29"}),
        ),
        (
            "scores",
            json!({"n":3,"edges":[[0,1],[1,2]],"pairs":[[0,2]],"seed":7}),
        ),
        (
            "candidates",
            json!({"n":3,"edges":[[0,1],[1,2]],"samplecap":5}),
        ),
    ] {
        assert!(handle_op(op, &v).is_err(), "{op} {v}");
    }
    for c in manifest().contracts {
        assert_eq!(c.input_schema["additionalProperties"], false, "{}", c.op);
        assert!(c.input_schema["properties"].is_object(), "{}", c.op);
    }
}

#[test]
fn optionals_validated_before_graph_parse() {
    // seed/sample_cap/date were checked only after converting the graph
    // (sample_cap after generating candidates), so graph errors masked
    // a bad optional.
    let e = handle_op("candidates", &json!({"n":2,"edges":[[0,99]],"seed":"x"})).unwrap_err();
    assert!(e.message.contains("seed"), "{}", e.message);
    let e = handle_op(
        "candidates",
        &json!({"n":2,"edges":[[0,99]],"sample_cap":"x"}),
    )
    .unwrap_err();
    assert!(e.message.contains("sample_cap"), "{}", e.message);
    let e = handle_op("predict", &json!({"n":2,"edges":[[0,99]],"date":7})).unwrap_err();
    assert!(e.message.contains("date"), "{}", e.message);
    let e = handle_op(
        "scores",
        &json!({"n":2,"edges":[[0,99]],"pairs":[[0,1]],"bogus":1}),
    )
    .unwrap_err();
    assert!(e.message.contains("unknown field"), "{}", e.message);
}

#[test]
fn integral_floats_accepted_non_integral_rejected() {
    let inp = json!({"n":3.0,"edges":[[0.0,1.0,4.0],[1,2]],"pairs":[[0.0,2.0]]});
    assert_eq!(handle_op("scores", &inp).unwrap()["scores"][0]["cn"], 1.0);
    let r = handle_op(
        "candidates",
        &json!({"n":3,"edges":[[0,1],[1,2]],"seed":7.0,"sample_cap":1.0}),
    )
    .unwrap();
    assert_eq!(r["sample"], json!([[0, 2]]));
    for bad in [json!(3.5), json!(-1.0)] {
        let mut v = json!({"n":3,"edges":[[0,1],[1,2]],"pairs":[[0,2]]});
        v["n"] = bad.clone();
        assert!(handle_op("scores", &v).is_err(), "{bad}");
    }
}

#[test]
fn identities_unique_canonical_and_pairs_not_duplicated() {
    // Duplicate/padded/blank node_ids made predict rows and their
    // edge_stable_id indistinguishable; type_id beyond supplied
    // type_names silently resolved to "?"; duplicate score pairs
    // (either order) duplicated rows.
    for ids in [
        json!(["a", "a", "b"]),
        json!(["a", " a", "b"]),
        json!(["a", "", "b"]),
    ] {
        let v = json!({"n":3,"edges":[[0,1],[1,2]],"node_ids":ids});
        assert!(handle_op("predict", &v).is_err(), "{ids}");
    }
    assert!(handle_op(
        "predict",
        &json!({"n":3,"edges":[[0,1],[1,2]],"node_types":[0,0,2],"type_names":["a","b"]})
    )
    .is_err());
    // Internal spaces remain legitimate identities.
    assert!(handle_op(
        "predict",
        &json!({"n":3,"edges":[[0,1],[1,2]],"node_ids":["my node","b","c"]})
    )
    .is_ok());
    assert!(handle_op(
        "scores",
        &json!({"n":3,"edges":[[0,1],[1,2]],"pairs":[[0,2],[2,0]]})
    )
    .is_err());
}

#[test]
fn candidate_work_budget_truncates_honestly() {
    // K_{400,100}: 40k edges but sum of squared degrees = 20M inner
    // iterations; the degree/total caps alone admitted far worse
    // (K_{2000,500} at the edge cap is ~2.5B). Over-budget generation
    // must stop and say truncated=true, not grind unbounded.
    let mut edges = Vec::new();
    for a in 0..400 {
        for b in 0..100 {
            edges.push(json!([a, 400 + b]));
        }
    }
    let r = handle_op("candidates", &json!({"n":500,"edges":edges})).unwrap();
    assert_eq!(r["truncated"], true);
}
