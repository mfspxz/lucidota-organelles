//! Wave160: babel 27 -> 33. 1 valid + 5 defect (HOLD Jan1).
//! Organelle assertions need --features membrane scoped (workspace unifies).
#[cfg(feature = "membrane")]
use serde_json::{json, Value};
#[cfg(feature = "membrane")]
fn call(op: &str, input: Value) -> Result<Value, organelle_host::OrganelleError> {
    babel::organelle::handle_op(op, &input)
}
#[test]
fn valid_semantics_preserved_wave160() {
    assert_eq!(babel::runner::gate_verdict(10, &[], 0, 0), "PASS");
    assert_eq!(babel::runner::batch_exit_code(10, 0, 0, 0), 0);
    #[cfg(feature = "membrane")]
    {
        let ok = call(
            "check",
            json!({"graph":"karate","subject":"pagerank","transform":"graph_isomorphism","seed":7}),
        )
        .unwrap();
        assert_eq!(ok["verdict"], "PASS");
        let o = call("oracle_cycle", json!({"n":3,"arcs":[[0,1],[1,2],[2,0]]})).unwrap();
        assert_eq!(o["agree"], true);
    }
}
#[test]
fn extended_invisibles_echo_and_rejection() {
    #[cfg(feature = "membrane")]
    {
        // Lookalike graph/subject/transform names echoed whole/unbounded.
        for (k, v) in [
            ("graph", format!("karate\u{2800}{}", "x".repeat(200))),
            ("subject", format!("pagerank\u{2028}{}", "x".repeat(200))),
            (
                "transform",
                format!("graph_isomorphism\u{e0001}{}", "x".repeat(200)),
            ),
        ] {
            let mut input =
                json!({"graph":"karate","subject":"pagerank","transform":"graph_isomorphism"});
            input[k] = json!(v);
            let e = call("check", input).unwrap_err();
            assert!(
                !e.message.contains('\u{2800}')
                    && !e.message.contains('\u{2028}')
                    && !e.message.contains('\u{e0001}')
                    && e.message.contains('\u{2026}'),
                "{k} {:?}",
                e.message
            );
        }
        // Unknown field rejected, echo masked, value shape named.
        let mut input =
            json!({"graph":"karate","subject":"pagerank","transform":"graph_isomorphism"});
        input[format!("admin\u{2800}{}", "x".repeat(200))] = json!(true);
        let e = call("check", input).unwrap_err();
        assert!(
            !e.message.contains('\u{2800}')
                && e.message.contains('\u{2026}')
                && e.message.contains("boolean"),
            "{:?}",
            e.message
        );
        let e = call(&format!("nope\u{2800}{}", "x".repeat(200)), json!({})).unwrap_err();
        assert!(
            !e.message.contains('\u{2800}') && e.message.contains('\u{2026}'),
            "{:?}",
            e.message
        );
    }
    #[cfg(not(feature = "membrane"))]
    assert!(babel::graph::builder("karate\u{2800}").is_none());
}
#[test]
fn missing_null_mistyped_distinct() {
    #[cfg(feature = "membrane")]
    {
        let m = call(
            "check",
            json!({"subject":"pagerank","transform":"graph_isomorphism"}),
        )
        .unwrap_err()
        .message;
        assert!(m.contains("graph") && m.contains("missing"), "{m}");
        let m = call(
            "check",
            json!({"graph":null,"subject":"pagerank","transform":"graph_isomorphism"}),
        )
        .unwrap_err()
        .message;
        assert!(m.contains("graph") && m.contains("null"), "{m}");
        let m = call(
            "check",
            json!({"graph":3,"subject":"pagerank","transform":"graph_isomorphism"}),
        )
        .unwrap_err()
        .message;
        assert!(m.contains("graph") && m.contains("number"), "{m}");
        // seed present-null/mistyped silently became 1.
        for bad in [json!(null), json!("7"), json!(-1), json!(1.5)] {
            let m = call(
                "check",
                json!({"graph":"karate","subject":"pagerank","transform":"graph_isomorphism","seed":bad}),
            )
            .unwrap_err()
            .message;
            assert!(m.contains("seed"), "{m}");
        }
        let m = call("gate_verdict", json!({})).unwrap_err().message;
        assert!(m.contains("total_tests") && m.contains("missing"), "{m}");
        let m = call("gate_verdict", json!({"total_tests":null}))
            .unwrap_err()
            .message;
        assert!(m.contains("total_tests") && m.contains("null"), "{m}");
    }
    #[cfg(not(feature = "membrane"))]
    assert_eq!(
        babel::runner::gate_verdict(0, &[], 0, 0).starts_with("FAIL"),
        true
    );
}
#[test]
fn non_object_and_core_arc_truncation() {
    #[cfg(feature = "membrane")]
    {
        for (v, word) in [
            (json!([]), "array"),
            (json!(null), "null"),
            (json!("x"), "string"),
            (json!(1), "number"),
        ] {
            let m = call("catalog", v).unwrap_err().message;
            assert!(m.contains(word), "{m} vs {word}");
        }
        assert!(call("catalog", json!({"admin":true})).is_err());
        // Arc endpoints truncated modulo 2^32: 4294967296 became node 0.
        assert!(call("oracle_cycle", json!({"n":3,"arcs":[[0,4294967296u64]]})).is_err());
        // n truncated the same way.
        assert!(call("oracle_cycle", json!({"n":4294967299u64,"arcs":[]})).is_err());
        // Arc rows with extra/missing elements silently read [0]/[1].
        assert!(call("oracle_cycle", json!({"n":3,"arcs":[[0,1,2]]})).is_err());
        assert!(call("oracle_cycle", json!({"n":3,"arcs":[[0]]})).is_err());
        assert!(call("oracle_cycle", json!({"n":3,"arcs":["01"]})).is_err());
    }
    #[cfg(not(feature = "membrane"))]
    assert!(!babel::checker::oracle_has_cycle(&[(0, 1)], 3));
}
#[test]
fn defect_gate_mistyped_defaults() {
    #[cfg(feature = "membrane")]
    {
        // gate_missing mistyped silently became [] (gate PASSed incomplete).
        for bad in [json!("graph_isomorphism"), json!([42]), json!(null)] {
            assert!(
                call("gate_verdict", json!({"total_tests":10,"gate_missing":bad})).is_err(),
                "gate_missing {bad}"
            );
        }
        // gate_fails/total_vacuous/total_fails mistyped silently became 0.
        for k in ["gate_fails", "total_vacuous", "total_fails"] {
            let mut input = json!({"total_tests":10,"gate_missing":[]});
            input[k] = json!("1");
            assert!(call("gate_verdict", input).is_err(), "{k}");
        }
        // Inconsistent counts: fails exceed total, vacuous exceed total.
        assert!(call(
            "gate_verdict",
            json!({"total_tests":2,"gate_missing":[],"gate_fails":3})
        )
        .is_err());
        assert!(call(
            "gate_verdict",
            json!({"total_tests":2,"gate_missing":[],"total_vacuous":3})
        )
        .is_err());
        // Duplicate gate_missing entries double-counted in exit code path.
        assert!(call(
            "gate_verdict",
            json!({"total_tests":10,"gate_missing":["a","a"]})
        )
        .is_err());
    }
    #[cfg(not(feature = "membrane"))]
    assert_eq!(babel::runner::batch_exit_code(10, 0, 1, 0), 1);
}
#[test]
fn defect_manifest_schemas_and_descriptions() {
    #[cfg(feature = "membrane")]
    {
        let m = serde_json::to_value(babel::organelle::manifest()).unwrap();
        for c in m["contracts"].as_array().unwrap() {
            assert_eq!(c["mutation_class"], json!("read_only"), "{c}");
            assert_eq!(
                c["input_schema"]["additionalProperties"],
                json!(false),
                "{c}"
            );
            assert!(
                c["description"]
                    .as_str()
                    .unwrap_or("")
                    .contains("invisible"),
                "{c}"
            );
        }
    }
    #[cfg(not(feature = "membrane"))]
    assert!(!babel::graph::GRAPH_NAMES.is_empty());
}
