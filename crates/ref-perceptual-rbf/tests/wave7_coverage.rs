// Wave7 thin-coverage: ref-perceptual-rbf had 1 manifest test / 295 src LOC.
use ref_perceptual_rbf::handle_op;
use serde_json::json;

fn approx(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-12, "{a} != {b}");
}

#[test]
fn signal_scores_exact_good_bad_mid() {
    // Independently computed from the bonus formula (python math.log1p).
    let good = handle_op(
        "signal_scores",
        &json!({"size": 100000, "status_code": 200, "mime": "text/html",
                "keyword_hits": 10, "structural_links": 100}),
    )
    .unwrap();
    approx(good["signal"].as_f64().unwrap(), 1.0); // clamped
    approx(good["noise"].as_f64().unwrap(), 0.22);
    let bad = handle_op(
        "signal_scores",
        &json!({"size": 10, "status_code": 500,
                "mime": "application/octet-stream"}),
    )
    .unwrap();
    approx(bad["signal"].as_f64().unwrap(), 0.1599649212133062);
    approx(bad["noise"].as_f64().unwrap(), 0.7);
    let mid = handle_op(
        "signal_scores",
        &json!({"size": 1000, "status_code": 404, "mime": "application/json",
                "keyword_hits": 2, "structural_links": 5}),
    )
    .unwrap();
    approx(mid["signal"].as_f64().unwrap(), 0.48514591298858695);
    approx(mid["noise"].as_f64().unwrap(), 0.43);
}

#[test]
fn phash_and_hamming_exact() {
    // avg 2.5: bits 0011 = 3; reversed 1100 = 12; ties count as 1.
    assert_eq!(
        handle_op("phash", &json!({"values": [1, 2, 3, 4]})).unwrap()["phash"],
        "3"
    );
    assert_eq!(
        handle_op("phash", &json!({"values": [4, 3, 2, 1]})).unwrap()["phash"],
        "12"
    );
    assert_eq!(
        handle_op("phash", &json!({"values": [5, 5]})).unwrap()["phash"],
        "3"
    );
    assert_eq!(
        handle_op("phash", &json!({"values": []})).unwrap()["phash"],
        "0"
    );
    // 10 ^ 9 = 3, popcount 2. String form accepted too.
    assert_eq!(
        handle_op("hamming", &json!({"a": 10, "b": 9})).unwrap()["distance"],
        2
    );
    assert_eq!(
        handle_op("hamming", &json!({"a": "255", "b": 0})).unwrap()["distance"],
        8
    );
}

#[test]
fn euclidean_and_kernel_exact() {
    assert_eq!(
        handle_op("euclidean", &json!({"a": [0, 0], "b": [3, 4]})).unwrap()["distance"],
        5.0
    );
    assert!(handle_op("euclidean", &json!({"a": [0], "b": [3, 4]})).is_err());
    let k = handle_op(
        "kernel",
        &json!({"xs": [[0.0], [1.0]], "hs": [0, 0],
                "epsilon_e": 1.0, "epsilon_h": 1.0}),
    )
    .unwrap();
    approx(k["kernel"][0][0].as_f64().unwrap(), 1.0);
    approx(k["kernel"][0][1].as_f64().unwrap(), 0.36787944117144233); // e^-1
    approx(k["kernel"][1][0].as_f64().unwrap(), 0.36787944117144233);
    approx(k["kernel"][1][1].as_f64().unwrap(), 1.0);
}

#[test]
fn solve_linear_exact_and_singular() {
    // 2x + y = 5, x + 3y = 10 -> x=1, y=3.
    let out = handle_op(
        "solve_linear",
        &json!({"A": [[2, 1], [1, 3]], "b": [5, 10]}),
    )
    .unwrap();
    approx(out["x"][0].as_f64().unwrap(), 1.0);
    approx(out["x"][1].as_f64().unwrap(), 3.0);
    assert!(handle_op("solve_linear", &json!({"A": [[1, 2], [2, 4]], "b": [3, 6]})).is_err());
}

#[test]
fn fit_predict_interpolates_training_points() {
    let out = handle_op(
        "fit_predict",
        &json!({"points": [[0.0], [2.0]], "values": [1.0, 3.0], "x": [0.0]}),
    )
    .unwrap();
    assert_eq!(out["hashes"].as_array().unwrap().len(), 2);
    let pred = out["prediction"].as_f64().unwrap();
    assert!((pred - 1.0).abs() < 1e-6, "{pred}");
    let out2 = handle_op(
        "fit_predict",
        &json!({"points": [[0.0], [2.0]], "values": [1.0, 3.0], "x": [2.0]}),
    )
    .unwrap();
    let pred2 = out2["prediction"].as_f64().unwrap();
    assert!((pred2 - 3.0).abs() < 1e-6, "{pred2}");
    assert!(handle_op(
        "fit_predict",
        &json!({"points": [], "values": [], "x": [0.0]})
    )
    .is_err());
}

#[test]
fn cluster_hashes_and_decide_burst() {
    // phash [0,10]=01b=1, [10,0]=10b=2, [0,9]=1; max_distance 0.
    let out = handle_op(
        "cluster_hashes",
        &json!({"items": [[0, 10], [10, 0], [0, 9]], "max_distance": 0}),
    )
    .unwrap();
    assert_eq!(out["clusters"], json!([[0, 2], [1]]));
    assert_eq!(out["hashes"], json!(["1", "2", "1"]));
    let d = handle_op(
        "decide",
        &json!({"size": 100000, "status_code": 200, "mime": "text/html",
                "keyword_hits": 10, "structural_links": 100}),
    )
    .unwrap();
    assert_eq!(d["decision"], "burst");
    assert!(d["prediction"].as_f64().unwrap() > 0.6);
    assert!(handle_op("nope", &json!({})).is_err());
}
