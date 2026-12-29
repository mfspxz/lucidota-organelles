use ref_dense_assoc::handle_op;
use serde_json::json;

fn approx(v: &serde_json::Value, want: f64) {
    assert!((v.as_f64().unwrap() - want).abs() < 1e-12, "{v} vs {want}");
}
const ID2: [[i32; 2]; 2] = [[1, 0], [0, 1]];

#[test]
fn energy_update_exact() {
    let out = handle_op("energy", &json!({"xi": [1, 0], "M": ID2})).unwrap();
    approx(&out["energy"], -0.8132616875182228);
    let out = handle_op("update", &json!({"xi": [1, 0], "M": ID2})).unwrap();
    approx(&out["xi"][0], 0.7310585786300049);
    approx(&out["xi"][1], 0.2689414213699951);
}

#[test]
fn retrieve_capacity_exact() {
    let out = handle_op(
        "retrieve",
        &json!({"xi": [1, 0], "M": ID2, "steps": 100, "tol": 1e-9}),
    )
    .unwrap();
    assert_eq!(out["converged"], json!(true));
    assert!(out["steps"].as_i64().unwrap() < 100);
    assert!((out["xi"][0].as_f64().unwrap() - 0.5).abs() < 1e-8);
    assert!((out["xi"][1].as_f64().unwrap() - 0.5).abs() < 1e-8);
    approx(
        &handle_op("capacity", &json!({"d": 4})).unwrap()["capacity"],
        7.38905609893065,
    );
    // Absent steps/tol/beta defaults preserved.
    assert!(handle_op("retrieve", &json!({"xi": [1, 0], "M": ID2})).is_ok());
}

#[test]
fn attention_store_exact() {
    let out = handle_op(
        "attention",
        &json!({"Q": [[1, 0]], "K": ID2, "V": [[1, 2], [3, 4]], "beta": 1}),
    )
    .unwrap();
    approx(&out["output"][0][0], 1.5378828427399902);
    approx(&out["output"][0][1], 2.5378828427399904);
    let out = handle_op(
        "store_patterns",
        &json!({"patterns": [[1, 2], [3, 4]], "noise": [[0.5, -1], [1, 1]]}),
    )
    .unwrap();
    assert_eq!(out["patterns"], json!([[1.5, 1.0], [4.0, 5.0]]));
}

#[test]
fn reject_beta_tol_steps() {
    for bad in [
        json!({"xi": [1, 0], "M": ID2, "beta": 0}),
        json!({"xi": [1, 0], "M": ID2, "beta": -1}),
        json!({"xi": [1, 0], "M": ID2, "beta": "1"}),
        json!({"xi": [1, 0], "M": ID2, "beta": 1e308}),
    ] {
        assert!(handle_op("energy", &bad).is_err(), "{bad}");
    }
    for bad in [
        json!({"xi": [1, 0], "M": ID2, "steps": "5"}),
        json!({"xi": [1, 0], "M": ID2, "steps": 2.5}),
        json!({"xi": [1, 0], "M": ID2, "steps": 0}),
        json!({"xi": [1, 0], "M": ID2, "steps": -3}),
        json!({"xi": [1, 0], "M": ID2, "steps": 100000000}),
        json!({"xi": [1, 0], "M": ID2, "tol": 0}),
        json!({"xi": [1, 0], "M": ID2, "tol": -1e-6}),
    ] {
        assert!(handle_op("retrieve", &bad).is_err(), "{bad}");
    }
}

#[test]
fn reject_shapes() {
    assert!(handle_op("energy", &json!({"xi": [], "M": []})).is_err());
    assert!(
        handle_op("energy", &json!({"xi": [1, 0], "M": [[1], [0, 1]]})).is_err(),
        "ragged M"
    );
    assert!(
        handle_op("update", &json!({"xi": [1, 0, 0], "M": ID2})).is_err(),
        "row shorter than xi (panic class)"
    );
    assert!(
        handle_op("update", &json!({"xi": [1, 0], "M": []})).is_err(),
        "empty M vacuous zeros"
    );
    assert!(handle_op("attention", &json!({"Q": [[1, 0]], "K": [], "V": []})).is_err());
    assert!(
        handle_op(
            "attention",
            &json!({"Q": [[1, 0]], "K": ID2, "V": [[1], [3, 4]]})
        )
        .is_err(),
        "ragged V (panic class)"
    );
    assert!(
        handle_op(
            "attention",
            &json!({"Q": [[1, 0, 0]], "K": ID2, "V": [[1, 2], [3, 4]]})
        )
        .is_err(),
        "Q/K dim mismatch"
    );
    assert!(
        handle_op(
            "attention",
            &json!({"Q": [[1, 0]], "K": ID2, "V": [[1, 2]]})
        )
        .is_err(),
        "K/V count mismatch"
    );
    assert!(
        handle_op("attention", &json!({"Q": [[]], "K": [[]], "V": [[1]]})).is_err(),
        "zero-dim Q"
    );
    assert!(handle_op(
        "store_patterns",
        &json!({"patterns": [[1, 2]], "noise": [[1], [2]]})
    )
    .is_err());
    assert!(handle_op("store_patterns", &json!({"patterns": [], "noise": []})).is_err());
}

#[test]
fn reject_overflow_capacity() {
    for bad in [
        json!({"d": 10000}),
        json!({"d": 2.5}),
        json!({"d": -2}),
        json!({"d": 0}),
        json!({"d": "4"}),
    ] {
        assert!(handle_op("capacity", &bad).is_err(), "{bad}");
    }
    assert!(
        handle_op("energy", &json!({"xi": [1e308, 1e308], "M": ID2})).is_err(),
        "dot overflow"
    );
    assert!(
        handle_op(
            "store_patterns",
            &json!({"patterns": [[1e308]], "noise": [[1e308]]})
        )
        .is_err(),
        "sum overflow to JSON null"
    );
}
