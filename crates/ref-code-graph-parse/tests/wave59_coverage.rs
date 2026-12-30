use organelle_host::{CallContext, Host, Organelle};
use ref_code_graph_parse::{
    enclosing_functions, organelle, parse_files, Layer, ParseConfig, SourceFile,
};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::sync::Arc;

fn call(op: &str, input: Value) -> Result<Value, organelle_host::OrganelleError> {
    let h = Host::new();
    let o: Arc<dyn Organelle> = organelle();
    o.handle(&CallContext::new("t", vec![]), &*h, op, input)
}
fn cfg() -> ParseConfig {
    ParseConfig::new(
        [Layer::CallGraph, Layer::DataFlow, Layer::Ownership]
            .into_iter()
            .collect(),
        1_000_000,
        true,
    )
    .unwrap()
}
fn file(path: &str, crate_name: &str, source: &str) -> SourceFile {
    SourceFile {
        path: path.into(),
        crate_name: crate_name.into(),
        source: source.into(),
    }
}
const SRC: &str = "fn alpha() {\n    let x = 1;\n}\n\nfn beta() {\n    let y = 2;\n}\n";

#[test]
fn valid_semantics_preserved() {
    assert_eq!(enclosing_functions(SRC, &[(5, 7)]), vec!["beta"]);
    assert!(enclosing_functions("fn broken((", &[(1, 1)]).is_empty());
    let out = call(
        "enclosing_functions",
        json!({"source":SRC,"ranges":[[1,3],[5,7]]}),
    )
    .unwrap();
    assert_eq!(out["functions"], json!(["alpha", "beta"]));
    let out = call(
        "parse",
        json!({"config":{"layers":["call_graph"],"max_file_bytes":1000000,
                          "cross_file_resolution":true},
               "files":[{"path":"src/lib.rs","crate_name":"demo",
                          "source":"fn helper() {}\nfn main2() { helper(); }\n"}]}),
    )
    .unwrap();
    assert!(out["nodes"].as_array().unwrap().len() >= 2);
    // Empty source file is a valid parse (no symbols).
    let g = parse_files(&cfg(), &[file("src/empty.rs", "demo", "")]).unwrap();
    assert!(g.nodes.is_empty());
}

#[test]
fn enclosing_mistyped_input_rejected_not_dropped() {
    for input in [
        json!({"source":42,"ranges":[[1,3]]}),
        json!({"source":SRC,"ranges":"1-3"}),
        json!({"source":SRC,"ranges":[[1,"3"]]}),
        json!({"source":SRC,"ranges":[[true,3]]}),
        json!({"source":SRC,"ranges":[[1]]}),
        json!({"source":SRC,"ranges":[[1,3,5]]}),
        json!({"source":SRC,"ranges":[[-1,3]]}),
        json!({"source":SRC,"ranges":[[0,3]]}),
        json!({"source":SRC,"ranges":[[3,1]]}),
        json!({"source":SRC,"ranges":[[1.5,3]]}),
        // 2^32+1 must not truncate to line 1 and match alpha.
        json!({"source":SRC,"ranges":[[4294967297u64,4294967297u64]]}),
        json!({"ranges":[[1,3]]}),
        json!({"source":SRC}),
    ] {
        assert!(
            call("enclosing_functions", input.clone()).is_err(),
            "{input}"
        );
    }
    // Integral floats are valid JSON Schema integers (the host gate
    // accepts them); they must not be silently dropped either.
    let out = call(
        "enclosing_functions",
        json!({"source":SRC,"ranges":[[5.0,7.0]]}),
    )
    .unwrap();
    assert_eq!(out["functions"], json!(["beta"]));
}

#[test]
fn unknown_fields_rejected_and_schemas_closed() {
    assert!(call(
        "enclosing_functions",
        json!({"source":SRC,"ranges":[[1,3]],"lang":"rust"})
    )
    .is_err());
    // Typo'd config knob must not be silently ignored.
    assert!(call(
        "parse",
        json!({"config":{"layers":["call_graph"],"max_file_bytes":1000,
                          "cross_file_resolution":true,"max_files":5},
               "files":[{"path":"a.rs","crate_name":"demo","source":"fn f() {}\n"}]})
    )
    .is_err());
    assert!(call(
        "parse",
        json!({"config":{"layers":["call_graph"],"max_file_bytes":1000,
                          "cross_file_resolution":true},
               "files":[{"path":"a.rs","crate_name":"demo","source":"fn f() {}\n",
                          "lang":"rust"}]})
    )
    .is_err());
    assert!(call(
        "parse",
        json!({"config":{"layers":["call_graph"],"max_file_bytes":1000,
                          "cross_file_resolution":true},
               "files":[{"path":"a.rs","crate_name":"demo","source":"fn f() {}\n"}],
               "recursive":true})
    )
    .is_err());
    let o: Arc<dyn Organelle> = organelle();
    let m = serde_json::to_value(o.manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        assert_eq!(
            c["input_schema"]["additionalProperties"],
            json!(false),
            "op {}",
            c["op"]
        );
    }
}

#[test]
fn parse_file_count_and_config_bounds() {
    // Struct-literal config bypassing ParseConfig::new must not parse.
    let bad = ParseConfig {
        layers: BTreeSet::new(),
        max_file_bytes: 0,
        cross_file_resolution: true,
    };
    assert!(parse_files(&bad, &[file("a.rs", "demo", "")]).is_err());
    // max_file_bytes itself is capped: a caller cannot declare an
    // unbounded per-file budget.
    assert!(ParseConfig::new([Layer::CallGraph].into_iter().collect(), usize::MAX, true).is_err());
    // File count is bounded even when every file is tiny.
    let many: Vec<SourceFile> = (0..10_001)
        .map(|i| file(&format!("src/f{i}.rs"), "demo", ""))
        .collect();
    assert!(parse_files(&cfg(), &many).is_err());
}

#[test]
fn parse_empty_and_duplicate_file_identity_rejected() {
    assert!(parse_files(&cfg(), &[]).is_err());
    for f in [
        file("", "demo", "fn f() {}\n"),
        file("  ", "demo", "fn f() {}\n"),
        file(" a.rs", "demo", "fn f() {}\n"),
        file("a.rs", "", "fn f() {}\n"),
        file("a.rs", " demo", "fn f() {}\n"),
        file("a.rs", "demo ", "fn f() {}\n"),
        file("a\nb.rs", "demo", "fn f() {}\n"),
    ] {
        assert!(parse_files(&cfg(), &[f]).is_err());
    }
    // Same path+crate twice: the second file silently shadowed the first.
    let dup = vec![
        file("src/lib.rs", "demo", "fn f() {}\n"),
        file("src/lib.rs", "demo", "fn g() {}\n"),
    ];
    assert!(parse_files(&cfg(), &dup).is_err());
    // Same path in different crates is a different identity.
    let ok = vec![
        file("src/lib.rs", "demo", "fn f() {}\n"),
        file("src/lib.rs", "other", "fn f() {}\n"),
    ];
    assert!(parse_files(&cfg(), &ok).is_ok());
}

#[test]
fn duplicate_symbol_identity_rejected() {
    // Two files in one crate defining the same root function: node ids
    // collide and dedup silently kept one location.
    let files = vec![
        file("src/a.rs", "demo", "fn helper() {}\n"),
        file(
            "src/b.rs",
            "demo",
            "fn helper() {}\nfn caller() { helper(); }\n",
        ),
    ];
    assert!(parse_files(&cfg(), &files).is_err());
    // Same name in different inline modules is distinct.
    let files = vec![file(
        "src/a.rs",
        "demo",
        "mod x { pub fn helper() {} }\nmod y { pub fn helper() {} }\n",
    )];
    assert!(parse_files(&cfg(), &files).is_ok());
}
