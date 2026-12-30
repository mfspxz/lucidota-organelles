// Wave56: ref-koopman (8 tests / 783 LOC at wave start).
use ref_koopman::handle_op;
use serde_json::json;

#[test]
fn valid_semantics_preserved() {
    // degree absent defaults to 2; degree >= 3 warns and falls back to 2.
    let r = handle_op("lift", &json!({"x":[2.0,3.0]})).unwrap();
    assert_eq!(r["lifted"], json!([2.0, 3.0, 4.0, 9.0, 6.0]));
    let r = handle_op("lift", &json!({"x":[2.0],"degree":3})).unwrap();
    assert!(r["warning"].as_str().unwrap().contains("not implemented"));
    // rank absent defaults; rank above dims clamps and reports effective rank.
    let r = handle_op("fit", &json!({"trajectory":[[1.0],[2.0],[4.0]]})).unwrap();
    assert_eq!(r["rank"], json!(1));
    let r = handle_op(
        "forecast",
        &json!({"K":[[0.0,1.0],[1.0,0.0]],"x0":[1.0,2.0],"steps":0}),
    )
    .unwrap();
    assert_eq!(r["forecast"], json!([]));
    let r = handle_op(
        "reconstruction",
        &json!({"K":[[2.0]],"trajectory":[[1.0],[2.0],[4.0]]}),
    )
    .unwrap();
    assert_eq!(r["mse"], json!(0.0));
}

#[test]
fn unknown_fields_and_unknown_op_not_found() {
    for (op, bad) in [
        ("lift", json!({"x":[1.0],"degree":2,"degre":1})),
        ("lift", json!({"x":[1.0],"normalize":true})),
        (
            "dmd",
            json!({"X":[[1.0]],"X_prime":[[2.0]],"rank":1,"ranks":1}),
        ),
        ("fit", json!({"trajectory":[[1.0],[2.0]],"rank":1,"dt":0.1})),
        (
            "forecast",
            json!({"K":[[1.0]],"x0":[1.0],"steps":1,"horizon":1}),
        ),
        (
            "reconstruction",
            json!({"K":[[1.0]],"trajectory":[[1.0],[1.0]],"steps":1}),
        ),
    ] {
        assert!(handle_op(op, &bad).is_err(), "{op} {bad}");
    }
    assert!(handle_op("lift", &json!([1.0])).is_err());
    let e = handle_op("nope", &json!({})).unwrap_err();
    assert_eq!(e.code, "not_found");
}

#[test]
fn mistyped_degree_rank_steps_rejected() {
    for bad in [
        json!({"x":[1.0],"degree":"2"}),
        json!({"x":[1.0],"degree":2.0}),
        json!({"x":[1.0],"degree":null}),
        json!({"x":[1.0],"degree":0}),
        json!({"x":[1.0],"degree":-1}),
        json!({"x":[1.0],"degree":true}),
    ] {
        assert!(handle_op("lift", &bad).is_err(), "{bad}");
    }
    for bad in [
        json!({"trajectory":[[1.0],[2.0]],"rank":"1"}),
        json!({"trajectory":[[1.0],[2.0]],"rank":1.5}),
        json!({"trajectory":[[1.0],[2.0]],"rank":0}),
        json!({"trajectory":[[1.0],[2.0]],"rank":-1}),
        json!({"trajectory":[[1.0],[2.0]],"rank":null}),
    ] {
        assert!(handle_op("fit", &bad).is_err(), "{bad}");
    }
    // steps is required by the contract; absent/mistyped must not default to 0.
    for bad in [
        json!({"K":[[1.0]],"x0":[1.0]}),
        json!({"K":[[1.0]],"x0":[1.0],"steps":"2"}),
        json!({"K":[[1.0]],"x0":[1.0],"steps":1.5}),
        json!({"K":[[1.0]],"x0":[1.0],"steps":-1}),
        json!({"K":[[1.0]],"x0":[1.0],"steps":null}),
    ] {
        assert!(handle_op("forecast", &bad).is_err(), "{bad}");
    }
}

#[test]
fn ragged_and_shape_mismatch_rejected_not_panic_or_truncate() {
    // Ragged matrices previously panicked in transpose/matmul indexing.
    assert!(handle_op(
        "dmd",
        &json!({"X":[[1.0,2.0],[3.0]],"X_prime":[[2.0,4.0],[6.0,8.0]]})
    )
    .is_err());
    assert!(handle_op("fit", &json!({"trajectory":[[1.0,2.0],[3.0],[4.0,5.0]]})).is_err());
    // X / X_prime shape mismatch.
    assert!(handle_op("dmd", &json!({"X":[[1.0,2.0]],"X_prime":[[2.0],[4.0]]})).is_err());
    assert!(handle_op("dmd", &json!({"X":[[1.0,2.0]],"X_prime":[[2.0,4.0,8.0]]})).is_err());
    // Forecast: K must be square, x0 must match (no silent zip truncation).
    assert!(handle_op(
        "forecast",
        &json!({"K":[[1.0,0.0]],"x0":[1.0,2.0],"steps":1})
    )
    .is_err());
    assert!(handle_op(
        "forecast",
        &json!({"K":[[1.0,0.0],[0.0]],"x0":[1.0,2.0],"steps":1})
    )
    .is_err());
    assert!(handle_op(
        "forecast",
        &json!({"K":[[1.0,0.0],[0.0,1.0]],"x0":[1.0],"steps":1})
    )
    .is_err());
    assert!(handle_op("forecast", &json!({"K":[[1.0]],"x0":[1.0,2.0],"steps":1})).is_err());
    // Reconstruction: trajectory width must match K, rows uniform.
    assert!(handle_op(
        "reconstruction",
        &json!({"K":[[1.0]],"trajectory":[[1.0,2.0],[1.0,2.0]]})
    )
    .is_err());
    assert!(handle_op(
        "reconstruction",
        &json!({"K":[[1.0,0.0],[0.0,1.0]],"trajectory":[[1.0,2.0],[1.0]]})
    )
    .is_err());
}

#[test]
fn unbounded_and_nonfinite_output_rejected() {
    // Quadratic lift blowup is capped.
    let big: Vec<f64> = vec![1.0; 10_000];
    assert!(handle_op("lift", &json!({"x":big,"degree":2})).is_err());
    // Overflow to inf would serialize as JSON null; refuse instead.
    assert!(handle_op("lift", &json!({"x":[1e308],"degree":2})).is_err());
    assert!(handle_op("forecast", &json!({"K":[[1e308]],"x0":[10.0],"steps":1})).is_err());
    assert!(handle_op(
        "reconstruction",
        &json!({"K":[[1e308]],"trajectory":[[10.0],[0.0]]})
    )
    .is_err());
    // Unbounded forecast horizon / work.
    assert!(handle_op(
        "forecast",
        &json!({"K":[[1.0]],"x0":[1.0],"steps":1_000_000_000u64})
    )
    .is_err());
    let k: Vec<Vec<f64>> = (0..200)
        .map(|i| (0..200).map(|j| if i == j { 1.0 } else { 0.0 }).collect())
        .collect();
    assert!(handle_op(
        "forecast",
        &json!({"K":k,"x0":vec![1.0;200],"steps":100_000})
    )
    .is_err());
}

#[test]
fn empty_and_vacuous_inputs_rejected() {
    assert!(handle_op("lift", &json!({"x":[],"degree":2})).is_err());
    assert!(handle_op("lift", &json!({"x":[],"degree":1})).is_err());
    assert!(handle_op("dmd", &json!({"X":[],"X_prime":[]})).is_err());
    assert!(handle_op("dmd", &json!({"X":[[]],"X_prime":[[]]})).is_err());
    assert!(handle_op("fit", &json!({"trajectory":[[],[]]})).is_err());
    assert!(handle_op("forecast", &json!({"K":[],"x0":[],"steps":1})).is_err());
    assert!(handle_op("forecast", &json!({"K":[[]],"x0":[],"steps":1})).is_err());
    assert!(handle_op("reconstruction", &json!({"K":[[1.0]],"trajectory":[[],[]]})).is_err());
    assert!(handle_op("reconstruction", &json!({"K":[],"trajectory":[[],[]]})).is_err());
}
