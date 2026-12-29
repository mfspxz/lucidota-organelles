use ref_label_foundry::handle_op;
use serde_json::json;
fn approx(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-12, "{a} != {b}");
}

#[test]
fn aggregate_exact() {
    let out = handle_op(
        "aggregate",
        &json!({"batches": [
            [{"doc_id": "d1", "label": 1}, {"doc_id": "d2", "label": 0},
             {"doc_id": "d1", "label": 1}],
            [{"doc_id": "d1", "label": 0}, {"doc_id": "d2", "label": 0},
             {"doc_id": "d3", "label": 1}]
        ]}),
    )
    .unwrap();
    let labels = out["labels"].as_array().unwrap();
    assert_eq!(labels.len(), 3);
    assert_eq!(labels[0]["doc_id"], json!("d1"));
    assert_eq!(labels[0]["label"], json!(1));
    approx(labels[0]["confidence"].as_f64().unwrap(), 2.0 / 3.0);
    assert_eq!(labels[1]["doc_id"], json!("d2"));
    assert_eq!(labels[1]["label"], json!(0));
    approx(labels[1]["confidence"].as_f64().unwrap(), 1.0);
    assert_eq!(labels[2]["doc_id"], json!("d3"));
    assert_eq!(labels[2]["label"], json!(1));
    approx(labels[2]["confidence"].as_f64().unwrap(), 1.0);
}

#[test]
fn aggregate_tie_abstain_exact() {
    // Tie ones == zeros resolves to label 1 at confidence 0.5;
    // -1 abstains are ignored; an abstain-only doc gets no label.
    let out = handle_op(
        "aggregate",
        &json!({"batches": [[
            {"doc_id": "d1", "label": 1}, {"doc_id": "d1", "label": 0},
            {"doc_id": "d2", "label": -1}, {"doc_id": "d2", "label": -1},
            {"doc_id": "d2", "label": 0},
            {"doc_id": "d3", "label": -1}
        ]]}),
    )
    .unwrap();
    let labels = out["labels"].as_array().unwrap();
    assert_eq!(labels.len(), 2);
    assert_eq!(labels[0]["label"], json!(1));
    approx(labels[0]["confidence"].as_f64().unwrap(), 0.5);
    assert_eq!(labels[1]["doc_id"], json!("d2"));
    assert_eq!(labels[1]["label"], json!(0));
    approx(labels[1]["confidence"].as_f64().unwrap(), 1.0);
    let empty = handle_op("aggregate", &json!({"batches": []})).unwrap();
    assert_eq!(empty["labels"], json!([]));
}

#[test]
fn errors_exact() {
    // given 1 p=0.1 -> err 0.9; given 0 p=0.8 -> 0.8; given 0 p=0.65
    // -> 0.65 boundary included (>= threshold); given 1 p=0.9 -> 0.1 out.
    let out = handle_op(
        "errors",
        &json!({
            "docs": [{"id": "a"}, {"id": "b"}, {"id": "c"}, {"id": "d"}],
            "given": [1, 0, 0, 1],
            "probs": [0.1, 0.8, 0.65, 0.9]
        }),
    )
    .unwrap();
    let errs = out["errors"].as_array().unwrap();
    assert_eq!(errs.len(), 3);
    assert_eq!(errs[0]["doc_id"], json!("a"));
    assert_eq!(errs[0]["given_label"], json!(1));
    assert_eq!(errs[0]["suggested_label"], json!(0));
    approx(errs[0]["error_probability"].as_f64().unwrap(), 0.9);
    assert_eq!(errs[1]["doc_id"], json!("b"));
    assert_eq!(errs[1]["suggested_label"], json!(1));
    approx(errs[1]["error_probability"].as_f64().unwrap(), 0.8);
    assert_eq!(errs[2]["doc_id"], json!("c"));
    approx(errs[2]["error_probability"].as_f64().unwrap(), 0.65);
    // Threshold boundaries 0 and 1 are valid.
    let all = handle_op(
        "errors",
        &json!({"docs": [{"id": "a"}], "given": [0], "probs": [0.0],
                "threshold": 0.0}),
    )
    .unwrap();
    assert_eq!(all["errors"].as_array().unwrap().len(), 1);
    let top = handle_op(
        "errors",
        &json!({"docs": [{"id": "a"}], "given": [0], "probs": [1.0],
                "threshold": 1.0}),
    )
    .unwrap();
    assert_eq!(top["errors"].as_array().unwrap().len(), 1);
}

#[test]
fn errors_sort_fallback_exact() {
    // Missing id falls back to the doc index (1), not the error count (0):
    // doc 0 is not an error, doc 1 (no id) is the top error.
    let out = handle_op(
        "errors",
        &json!({
            "docs": [{"id": "skip"}, {}, {"id": "z"}],
            "given": [0, 0, 0],
            "probs": [0.1, 0.95, 0.8]
        }),
    )
    .unwrap();
    let errs = out["errors"].as_array().unwrap();
    assert_eq!(errs.len(), 2);
    assert_eq!(errs[0]["doc_id"], json!("1"));
    approx(errs[0]["error_probability"].as_f64().unwrap(), 0.95);
    assert_eq!(errs[1]["doc_id"], json!("z"));
    approx(errs[1]["error_probability"].as_f64().unwrap(), 0.8);
}

#[test]
fn aggregate_malformed_rejected() {
    for bad in [
        json!({"batches": [[{"doc_id": "d1", "label": 2}]]}),
        json!({"batches": [[{"doc_id": "d1", "label": -2}]]}),
        json!({"batches": [[{"doc_id": "d1", "label": 1.5}]]}),
        json!({"batches": [[{"doc_id": "d1", "label": "1"}]]}),
        json!({"batches": [[{"doc_id": "d1"}]]}),
        json!({"batches": [[{"doc_id": "", "label": 1}]]}),
        json!({"batches": [[{"doc_id": 7, "label": 1}]]}),
        json!({"batches": [[{"label": 1}]]}),
        json!({"batches": [[{"label": -1}]]}),
        json!({"batches": [[7]]}),
        json!({"batches": [{}]}),
        json!({"batches": {}}),
        json!({}),
    ] {
        assert!(handle_op("aggregate", &bad).is_err(), "{bad}");
    }
}

#[test]
fn errors_malformed_rejected() {
    for bad in [
        json!({"docs": [{"id": "a"}], "given": [2], "probs": [0.1]}),
        json!({"docs": [{"id": "a"}], "given": [-1], "probs": [0.1]}),
        json!({"docs": [{"id": "a"}], "given": [0.0], "probs": [0.1]}),
        json!({"docs": [{"id": "a"}], "given": [0], "probs": [-0.1]}),
        json!({"docs": [{"id": "a"}], "given": [0], "probs": [1.1]}),
        json!({"docs": [{"id": "a"}], "given": [0], "probs": ["0.5"]}),
        json!({"docs": [{"id": "a"}], "given": [0], "probs": [0.9], "threshold": -0.1}),
        json!({"docs": [{"id": "a"}], "given": [0], "probs": [0.9], "threshold": 1.1}),
        json!({"docs": [{"id": "a"}], "given": [0], "probs": [0.9], "threshold": "0.65"}),
        json!({"docs": [{"id": "a"}, {"id": "b"}], "given": [0], "probs": [0.9]}),
        json!({"docs": [{"id": 7}], "given": [0], "probs": [0.9]}),
        json!({"docs": [{"id": ""}], "given": [0], "probs": [0.9]}),
        json!({"docs": [{"id": null}], "given": [0], "probs": [0.9]}),
        json!({"docs": [7], "given": [0], "probs": [0.9]}),
        json!({"docs": {}, "given": [], "probs": []}),
        json!({}),
    ] {
        assert!(handle_op("errors", &bad).is_err(), "{bad}");
    }
    assert!(handle_op("nope", &json!({})).is_err());
}
