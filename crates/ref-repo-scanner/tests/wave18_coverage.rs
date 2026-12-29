use ref_repo_scanner::handle_op;
use serde_json::json;

#[test]
fn sliding_window_exact() {
    let out = handle_op(
        "sliding_window",
        &json!({"text": "abcdefghij", "window": 4, "step": 4}),
    )
    .unwrap();
    assert_eq!(out["skipped_duplicates"], json!(0));
    let chunks = out["chunks"].as_array().unwrap();
    assert_eq!(chunks.len(), 3);
    assert_eq!(
        chunks[0],
        json!({"chunk_id": 0, "char_start": 0, "text": "abcd"})
    );
    assert_eq!(
        chunks[1],
        json!({"chunk_id": 1, "char_start": 4, "text": "efgh"})
    );
    assert_eq!(
        chunks[2],
        json!({"chunk_id": 2, "char_start": 8, "text": "ij"})
    );
    let dup = handle_op(
        "sliding_window",
        &json!({"text": "abcdabcd", "window": 4, "step": 4}),
    )
    .unwrap();
    assert_eq!(dup["chunks"].as_array().unwrap().len(), 1);
    assert_eq!(dup["skipped_duplicates"], json!(1));
    // Whitespace-normalized dedup: "a b " and "a  b" normalize identically.
    let ws = handle_op(
        "sliding_window",
        &json!({"text": "a b a  b", "window": 4, "step": 4}),
    )
    .unwrap();
    assert_eq!(ws["chunks"].as_array().unwrap().len(), 1);
    assert_eq!(ws["skipped_duplicates"], json!(1));
}

#[test]
fn char_to_file_line_exact() {
    let geometry = json!([
        {"file": "a.rs", "char_start": 0, "char_end": 100, "line_count": 10},
        {"file": "b.rs", "char_start": 100, "char_end": 200, "line_count": 20}
    ]);
    for (pos, file, line) in [
        (0, "a.rs", 1),
        (50, "a.rs", 6),
        (99, "a.rs", 10),
        // Boundary belongs to the span starting there, not the previous span.
        (100, "b.rs", 1),
        (150, "b.rs", 11),
        (200, "unknown", 0),
        (999, "unknown", 0),
    ] {
        let out = handle_op(
            "char_to_file_line",
            &json!({"char_pos": pos, "geometry": geometry}),
        )
        .unwrap();
        assert_eq!(out, json!({"file": file, "line": line}), "pos {pos}");
    }
}

#[test]
fn skip_filter_and_defaults_exact() {
    let out = handle_op(
        "skip_filter",
        &json!({"paths": ["src/main.rs", "target/x.png", "node_modules/pkg/index.js",
                          "a/b.PDF", ".git/config", "src/lib.py"]}),
    )
    .unwrap();
    assert_eq!(out["kept"], json!(["src/main.rs", "src/lib.py"]));
    assert_eq!(out["skipped"], json!(4));
    let defaults = handle_op("defaults", &json!({})).unwrap();
    assert_eq!(defaults["default_model"], json!("llama-3.3-70b-versatile"));
    assert_eq!(defaults["default_window"], json!(12000));
    assert_eq!(defaults["default_step"], json!(8000));
    assert_eq!(defaults["default_concurrent"], json!(40));
    assert_eq!(
        defaults["modes"],
        json!(["security", "review", "algo", "custom"])
    );
}

#[test]
fn sliding_malformed_rejected() {
    // Manifest requires text/window/step; mistyped used to silently default/clamp.
    assert!(handle_op("sliding_window", &json!({"text": "abc", "step": 2})).is_err());
    assert!(handle_op("sliding_window", &json!({"text": "abc", "window": 2})).is_err());
    for window in [json!("4"), json!(0), json!(-1), json!(2.5)] {
        assert!(
            handle_op(
                "sliding_window",
                &json!({"text": "abc", "window": window, "step": 2})
            )
            .is_err(),
            "window {window}"
        );
    }
    for step in [json!("2"), json!(0), json!(-1), json!(1.5)] {
        assert!(
            handle_op(
                "sliding_window",
                &json!({"text": "abc", "window": 2, "step": step})
            )
            .is_err(),
            "step {step}"
        );
    }
    assert!(handle_op("sliding_window", &json!({"window": 2, "step": 1})).is_err());
}

#[test]
fn char_line_malformed_rejected() {
    let geometry = json!([{"file": "a.rs", "char_start": 0, "char_end": 100, "line_count": 10}]);
    assert!(handle_op("char_to_file_line", &json!({"geometry": geometry})).is_err());
    for pos in [json!(-1), json!(1.5), json!("10")] {
        assert!(
            handle_op(
                "char_to_file_line",
                &json!({"char_pos": pos, "geometry": geometry})
            )
            .is_err(),
            "pos {pos}"
        );
    }
    assert!(handle_op("char_to_file_line", &json!({"char_pos": 0})).is_err());
    assert!(handle_op(
        "char_to_file_line",
        &json!({"char_pos": 0, "geometry": "x"})
    )
    .is_err());
    for geo in [
        json!([{"char_start": 0, "char_end": 100, "line_count": 10}]),
        json!([{"file": "", "char_start": 0, "char_end": 100, "line_count": 10}]),
        json!([{"file": "a.rs", "char_start": 0, "char_end": 100, "line_count": 0}]),
        json!([{"file": "a.rs", "char_start": 0, "char_end": 100, "line_count": "10"}]),
        json!([{"file": "a.rs", "char_start": 100, "char_end": 100, "line_count": 10}]),
        json!([{"file": "a.rs", "char_start": -5, "char_end": 100, "line_count": 10}]),
        // Unsorted / overlapping geometry breaks the binary search silently.
        json!([
            {"file": "b.rs", "char_start": 100, "char_end": 200, "line_count": 10},
            {"file": "a.rs", "char_start": 0, "char_end": 100, "line_count": 10}
        ]),
        json!([
            {"file": "a.rs", "char_start": 0, "char_end": 100, "line_count": 10},
            {"file": "b.rs", "char_start": 50, "char_end": 150, "line_count": 10}
        ]),
    ] {
        assert!(
            handle_op(
                "char_to_file_line",
                &json!({"char_pos": 10, "geometry": geo})
            )
            .is_err(),
            "geometry {geo}"
        );
    }
}

#[test]
fn skip_filter_windows_and_case() {
    let out = handle_op(
        "skip_filter",
        &json!({"paths": ["node_modules\\pkg\\index.js", ".GIT/config",
                          "src\\main.rs", "BUILD/out.rs", "src/main.rs"]}),
    )
    .unwrap();
    assert_eq!(out["kept"], json!(["src\\main.rs", "src/main.rs"]));
    assert_eq!(out["skipped"], json!(3));
    assert!(handle_op("skip_filter", &json!({"paths": [""]})).is_err());
    assert!(handle_op("skip_filter", &json!({"paths": ["  "]})).is_err());
}
