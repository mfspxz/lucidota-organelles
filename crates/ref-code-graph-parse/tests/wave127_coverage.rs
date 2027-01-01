use organelle_host::{CallContext, Host, Organelle};
use organelle_manifest::MutationClass;
use ref_code_graph_parse::{
    enclosing_functions, organelle, parse_files, CodeGraph, Layer, ParseConfig, SourceFile,
    SymbolNode,
};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::sync::Arc;

fn cfg() -> ParseConfig {
    ParseConfig::new(
        [Layer::CallGraph, Layer::DataFlow, Layer::Ownership]
            .into_iter()
            .collect::<BTreeSet<_>>(),
        1_000_000,
        true,
    )
    .unwrap()
}
fn file(source: &str) -> Vec<SourceFile> {
    vec![SourceFile {
        path: "src/lib.rs".into(),
        crate_name: "demo".into(),
        source: source.into(),
    }]
}
fn call(op: &str, input: Value) -> Result<Value, organelle_host::OrganelleError> {
    let h = Host::new();
    let o: Arc<dyn Organelle> = organelle();
    o.handle(&CallContext::new("t", vec![]), &*h, op, input)
}

#[test]
fn valid_parse_and_enclosing_preserved() {
    let g = parse_files(
        &cfg(),
        &file("fn helper() {}\npub fn compute() { helper(); }\n"),
    )
    .unwrap();
    assert!(g.nodes.iter().any(|n| n.name == "compute"));
    assert_eq!(
        enclosing_functions("fn alpha() {\n    let x = 1;\n}\n", &[(2, 2)]),
        vec!["alpha"]
    );
}

#[test]
fn manifest_read_only_and_schema_bounds() {
    let o: Arc<dyn Organelle> = organelle();
    let m = o.manifest();
    for c in &m.contracts {
        assert_eq!(c.mutation_class, Some(MutationClass::ReadOnly), "{}", c.op);
    }
    let enc = m
        .contracts
        .iter()
        .find(|c| c.op == "enclosing_functions")
        .unwrap();
    assert_eq!(
        enc.input_schema["properties"]["ranges"]["items"]["items"]["maximum"],
        json!(4294967295u64),
        "range bound maximum missing from schema"
    );
    let parse = m.contracts.iter().find(|c| c.op == "parse").unwrap();
    let layers = &parse.input_schema["properties"]["config"]["properties"]["layers"];
    assert_eq!(layers["maxItems"], json!(3));
    assert!(
        layers.get("uniqueItems").is_none(),
        "manifest validator refuses uniqueItems; handler rejects duplicate layers"
    );
}

#[test]
fn missing_vs_mistyped_and_extended_invisible_identities() {
    let missing = call("enclosing_functions", json!({"ranges": []})).unwrap_err();
    let mistyped = call("enclosing_functions", json!({"source": 42, "ranges": []})).unwrap_err();
    assert!(missing.message.contains("missing"), "{}", missing.message);
    assert!(
        mistyped.message.contains("mistyped"),
        "{}",
        mistyped.message
    );
    let missing = call("parse", json!({"files": []})).unwrap_err();
    let mistyped = call("parse", json!({"config": 42, "files": []})).unwrap_err();
    assert!(missing.message.contains("missing"), "{}", missing.message);
    assert!(
        mistyped.message.contains("mistyped"),
        "{}",
        mistyped.message
    );
    for bad_path in ["src/lib\u{fe0f}.rs", "src/lib\u{3164}.rs"] {
        let files = vec![SourceFile {
            path: bad_path.into(),
            crate_name: "demo".into(),
            source: "fn a() {}".into(),
        }];
        assert!(parse_files(&cfg(), &files).is_err(), "path {bad_path:?}");
    }
    let files = vec![SourceFile {
        path: "src/lib.rs".into(),
        crate_name: "demo\u{e0041}".into(),
        source: "fn a() {}".into(),
    }];
    assert!(parse_files(&cfg(), &files).is_err(), "tag-char crate_name");
}

#[test]
fn derived_output_types_reject_unknown_fields() {
    let node = json!({
        "id": "x", "kind": "function", "crate_name": "demo", "module_path": "",
        "name": "a", "qualified": "demo::a", "file": "src/lib.rs",
        "start_line": 1, "end_line": 1
    });
    assert!(serde_json::from_value::<SymbolNode>(node.clone()).is_ok());
    let mut bad = node.clone();
    bad["surprise"] = json!(1);
    assert!(
        serde_json::from_value::<SymbolNode>(bad).is_err(),
        "SymbolNode accepted unknown field"
    );
    assert!(
        serde_json::from_value::<CodeGraph>(json!({"nodes": [], "assertions": [], "x": 1}))
            .is_err(),
        "CodeGraph accepted unknown field"
    );
}

#[test]
fn import_assertion_subject_is_a_real_node() {
    let g = parse_files(
        &cfg(),
        &file("use std::collections::BTreeMap;\npub fn a() {}\n"),
    )
    .unwrap();
    let imports: Vec<_> = g
        .assertions
        .iter()
        .filter(|a| a.predicate == "imports")
        .collect();
    assert_eq!(imports.len(), 1);
    let subject = imports[0].subject.as_node().expect("node subject");
    assert!(
        g.nodes.iter().any(|n| n.id == subject),
        "imports assertion subject {subject} has no node"
    );
}

#[test]
fn duplicate_trait_methods_distinct_and_item_spans_whole() {
    // Lines: 1 trait A, 2-4 default m, 5 }, 6 trait B, 7 fn m, 8 },
    // 9 struct S, 10 impl A, 11 fn m, 12 }, 13 impl B, 14 fn m, 15 },
    // 16 struct Point {, 17 x, 18 y, 19 }
    let src = "pub trait A {\n    fn m(&self) {\n        let _ = 1;\n    }\n}\npub trait B {\n    fn m(&self);\n}\npub struct S;\nimpl A for S {\n    fn m(&self) {}\n}\nimpl B for S {\n    fn m(&self) {}\n}\npub struct Point {\n    pub x: i32,\n    pub y: i32,\n}\n";
    let g = parse_files(&cfg(), &file(src)).unwrap();
    let methods: Vec<_> = g
        .nodes
        .iter()
        .filter(|n| n.kind == "method" && n.name == "m")
        .collect();
    assert_eq!(methods.len(), 4, "methods collapsed: {methods:?}");
    let mut ids: Vec<&str> = methods.iter().map(|n| n.id.as_str()).collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), 4);
    let trait_a_m = methods
        .iter()
        .find(|n| n.qualified.contains("::A::m"))
        .expect("trait A method");
    assert_eq!(trait_a_m.end_line, 4, "default-body span: {trait_a_m:?}");
    let point = g.nodes.iter().find(|n| n.name == "Point").unwrap();
    assert_eq!(
        (point.start_line, point.end_line),
        (16, 19),
        "struct span was ident line only: {point:?}"
    );
}
