use ref_path_signature::handle_op;
use serde_json::json;
#[test]
fn lead_lag_exact() {
    let o = handle_op("lead_lag", &json!({"path":[[0,1],[2,3]]})).unwrap();
    assert_eq!(
        o["path"],
        json!([[0.0, 1.0, 0.0, 1.0], [2.0, 3.0, 0.0, 1.0], [2.0, 3.0, 2.0, 3.0]])
    );
    let o = handle_op("lead_lag", &json!({"path":[[1,2]]})).unwrap();
    assert_eq!(o["path"], json!([[1.0, 2.0, 1.0, 2.0]]));
}
#[test]
fn signature_exact() {
    let p = json!({"path":[[1,2],[4,6],[4,10]],"depth":2});
    let o = handle_op("signature", &p).unwrap();
    assert_eq!(o["levels"], json!([[3.0, 8.0], [0.0, 12.0, 0.0, 16.0]]));
    assert_eq!(o["signature_level1"], json!([3.0, 8.0]));
    assert_eq!(
        o["signature_level2"],
        json!([[0.0, 12.0], [0.0, 16.0]])
    );
    let o = handle_op(
        "signature_flat",
        &json!({"path":[[1,2],[4,6],[4,10]],"depth":1}),
    )
    .unwrap();
    assert_eq!(o["flat"], json!([3.0, 8.0]));
    let o = handle_op(
        "signature",
        &json!({"path":[[1,2],[4,6],[4,10],[7,10]],"depth":3}),
    )
    .unwrap();
    assert_eq!(o["levels"][0], json!([6.0, 8.0]));
    assert_eq!(o["levels"][1], json!([9.0, 12.0, 24.0, 16.0]));
    assert_eq!(
        o["levels"][2],
        json!([0.0, 0.0, 36.0, 0.0, 0.0, 0.0, 48.0, 0.0])
    );
    let o = handle_op("signature", &json!({"path":[[0,0],[1,1]]})).unwrap();
    assert_eq!(o["levels"].as_array().unwrap().len(), 3);
}
#[test]
fn logsig_and_normalize_exact() {
    let o = handle_op(
        "logsig_level2",
        &json!({"path":[[1,2],[4,6],[4,10]]}),
    )
    .unwrap();
    assert_eq!(o["logsig"], json!([[0.0, 12.0], [-12.0, 0.0]]));
    let o = handle_op("normalize", &json!({"path":[[1,1],[4,5]]})).unwrap();
    assert_eq!(o["path"], json!([[0.0, 0.0], [0.6, 0.8]]));
    assert_eq!(o["total_variation"], json!(5.0));
    let o = handle_op("normalize", &json!({"path":[[5,5],[5,5]]})).unwrap();
    assert_eq!(o["path"], json!([[0.0, 0.0], [0.0, 0.0]]));
    assert_eq!(o["total_variation"], json!(0.0));
}
#[test]
fn single_point_exact() {
    let o = handle_op("normalize", &json!({"path":[[5,5]]})).unwrap();
    assert_eq!(o["path"], json!([[0.0, 0.0]]));
    assert_eq!(o["total_variation"], json!(0.0));
    let o = handle_op(
        "signature",
        &json!({"path":[[5,5]],"depth":2}),
    )
    .unwrap();
    assert_eq!(o["levels"], json!([[0.0, 0.0], [0.0, 0.0, 0.0, 0.0]]));
    assert_eq!(o["signature_level1"], json!([0.0, 0.0]));
}
#[test]
fn ragged_and_empty_path_rejected() {
    for op in [
        "lead_lag",
        "signature",
        "signature_flat",
        "logsig_level2",
        "normalize",
    ] {
        for path in [
            json!([]),
            json!([[]]),
            json!([[0, 0], [1]]),
            json!([[0], [1, 2]]),
            json!([[0, 0], []]),
        ] {
            assert!(
                handle_op(op, &json!({"path":path})).is_err(),
                "{op} {path}"
            );
        }
    }
}
#[test]
fn depth_malformed_rejected() {
    for depth in [
        json!(0),
        json!(-1),
        json!(2.5),
        json!("2"),
        json!(true),
        json!(100),
    ] {
        assert!(
            handle_op(
                "signature",
                &json!({"path":[[0,0],[1,1]],"depth":depth})
            )
            .is_err(),
            "depth={depth}"
        );
        assert!(
            handle_op(
                "lead_lag",
                &json!({"path":[[0,0],[1,1]],"depth":depth})
            )
            .is_err(),
            "lead_lag depth={depth}"
        );
    }
    assert!(handle_op("nope", &json!({"path":[[0,0]]})).is_err());
}
