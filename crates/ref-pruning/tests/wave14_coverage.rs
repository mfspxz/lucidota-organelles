use ref_pruning::{handle_op, prune_probability};
use serde_json::json;
fn approx(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-12, "{a} != {b}");
}
#[test]
fn probability_exact() {
    approx(
        handle_op("probability", &json!({"t": 0})).unwrap()["probability"]
            .as_f64()
            .unwrap(),
        1.0,
    );
    approx(
        handle_op("probability", &json!({"t": 5})).unwrap()["probability"]
            .as_f64()
            .unwrap(),
        0.36787944117144233,
    );
    approx(
        handle_op("probability", &json!({"t": 2, "lam": 2, "alpha": 0.5})).unwrap()["probability"]
            .as_f64()
            .unwrap(),
        0.7357588823428847,
    );
    approx(
        handle_op("probability", &json!({"t": 0, "lam": 10})).unwrap()["probability"]
            .as_f64()
            .unwrap(),
        1.0,
    );
    approx(
        handle_op("probability", &json!({"t": 100, "lam": 0})).unwrap()["probability"]
            .as_f64()
            .unwrap(),
        0.0,
    );
    approx(
        prune_probability(5.0, 1.0, 0.2).unwrap(),
        0.36787944117144233,
    );
}
#[test]
fn prune_edges_seed_exact() {
    // CPython Random(0) draws: .8444 .7580 .4206 .2589 .5113; p = e^-1.
    let out = handle_op(
        "prune_edges",
        &json!({"edges": [0, 1, 2, 3, 4], "t": 5, "seed": 0}),
    )
    .unwrap();
    assert_eq!(out["kept"], json!([0, 1, 2, 4]));
    assert_eq!(out["n_in"], json!(5));
    assert_eq!(out["n_kept"], json!(4));
    approx(out["probability"].as_f64().unwrap(), 0.36787944117144233);
    // Deterministic replay, edge values verbatim.
    let again = handle_op(
        "prune_edges",
        &json!({"edges": ["a", "b", "c", "d", "e"], "t": 5, "seed": 0}),
    )
    .unwrap();
    assert_eq!(again["kept"], json!(["a", "b", "c", "e"]));
}
#[test]
fn prune_edges_bounds_exact() {
    let all = handle_op(
        "prune_edges",
        &json!({"edges": [1, 2, 3], "t": 1, "lam": 0, "seed": 42}),
    )
    .unwrap();
    assert_eq!(all["kept"], json!([1, 2, 3]));
    let none = handle_op(
        "prune_edges",
        &json!({"edges": [1, 2, 3], "t": 0, "lam": 5, "alpha": 0, "seed": 42}),
    )
    .unwrap();
    assert_eq!(none["kept"], json!([]));
    assert_eq!(none["n_kept"], json!(0));
    let empty = handle_op("prune_edges", &json!({"edges": [], "t": 5, "seed": 0})).unwrap();
    assert_eq!(empty["n_in"], json!(0));
}
#[test]
fn probability_malformed_rejected() {
    for bad in [
        json!({}),
        json!({"t": -1}),
        json!({"t": "5"}),
        json!({"t": null}),
        json!({"t": true}),
        json!({"t": 1, "lam": -1}),
        json!({"t": 1, "lam": null}),
        json!({"t": 1, "alpha": -0.1}),
        json!({"t": 1, "alpha": "0.2"}),
    ] {
        assert!(handle_op("probability", &bad).is_err(), "{bad}");
    }
    // Pub fn: NaN/inf must not collapse to probability 1.0 via f64::min.
    assert!(prune_probability(f64::NAN, 1.0, 0.2).is_err());
    assert!(prune_probability(1.0, f64::NAN, 0.2).is_err());
    assert!(prune_probability(1.0, 1.0, f64::NAN).is_err());
    assert!(prune_probability(f64::INFINITY, 1.0, 0.2).is_err());
    assert!(prune_probability(1.0, f64::INFINITY, 0.2).is_err());
    assert!(prune_probability(-1.0, 1.0, 0.2).is_err());
}
#[test]
fn prune_edges_malformed_rejected() {
    for bad in [
        json!({"t": 5, "seed": 0}),
        json!({"edges": "x", "t": 5, "seed": 0}),
        json!({"edges": [1], "t": 5}),
        json!({"edges": [1], "t": 5, "seed": 0.5}),
        json!({"edges": [1], "t": 5, "seed": "0"}),
        json!({"edges": [1], "t": 5, "seed": null}),
        json!({"edges": [1], "seed": 0}),
    ] {
        assert!(handle_op("prune_edges", &bad).is_err(), "{bad}");
    }
}
#[test]
fn unknown_op_rejected_without_t() {
    assert!(handle_op("nope", &json!({})).is_err());
    assert!(handle_op("nope", &json!({"t": 1})).is_err());
}
