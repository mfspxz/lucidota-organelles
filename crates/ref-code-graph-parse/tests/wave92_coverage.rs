use ref_code_graph_parse::{enclosing_functions, parse_files, Layer, ParseConfig, SourceFile};
use std::collections::BTreeSet;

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
fn call_states(g: &ref_code_graph_parse::CodeGraph) -> Vec<String> {
    g.assertions
        .iter()
        .filter(|a| a.predicate == "calls")
        .map(|a| format!("{:?}", a.state))
        .collect()
}

#[test]
fn valid_parse_and_enclosing_preserved() {
    let g = parse_files(
        &cfg(),
        &file("fn helper() {}\npub fn compute() { helper(); }\n"),
    )
    .unwrap();
    assert!(g.nodes.iter().any(|n| n.name == "compute"));
    assert_eq!(call_states(&g), vec!["Proven".to_string()]);
    assert_eq!(
        enclosing_functions("fn alpha() {\n    let x = 1;\n}\n", &[(2, 2)]),
        vec!["alpha"]
    );
}

#[test]
fn generic_impl_owner_extracted() {
    // Owner extraction split the type text and took the last fragment:
    // impl<T> Foo<T> methods were owned by ">" and collided.
    let src = "pub struct Foo<T>(pub T);\nimpl<T> Foo<T> {\n    pub fn get(&self) {}\n}\npub struct Bar;\nimpl Bar {\n    pub fn get(&self) {}\n}\n";
    let g = parse_files(&cfg(), &file(src)).unwrap();
    let qualified: Vec<&str> = g
        .nodes
        .iter()
        .filter(|n| n.kind == "method")
        .map(|n| n.qualified.as_str())
        .collect();
    assert!(qualified.contains(&"demo::Foo::get"), "{qualified:?}");
    assert!(qualified.contains(&"demo::Bar::get"), "{qualified:?}");
    let ids: std::collections::HashSet<&str> = g.nodes.iter().map(|n| n.id.as_str()).collect();
    assert_eq!(ids.len(), g.nodes.len(), "node ids must be unique");
}

#[test]
fn type_value_namespace_collision_resolves_fn() {
    // by_qualified held every kind; a struct defined after a same-named
    // fn overwrote it, so Foo() resolved Proven to the struct node.
    let src = "pub fn Foo() {}\npub struct Foo;\npub fn caller() { Foo(); }\n";
    let g = parse_files(&cfg(), &file(src)).unwrap();
    let foo_fn = g
        .nodes
        .iter()
        .find(|n| n.kind == "function" && n.name == "Foo")
        .unwrap();
    let calls: Vec<_> = g
        .assertions
        .iter()
        .filter(|a| a.predicate == "calls")
        .collect();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].object.as_node(), Some(foo_fn.id.as_str()));
    assert_eq!(format!("{:?}", calls[0].state), "Proven");
}

#[test]
fn crate_self_super_paths_resolve_proven() {
    // crate::/self::/super:: exact paths never matched by_qualified,
    // so exact resolution degraded to bare-name Claimed.
    let src = "pub fn top() {}\npub mod inner {\n    pub fn target() {}\n    pub fn caller() {\n        crate::inner::target();\n        self::target();\n        super::top();\n    }\n}\n";
    let g = parse_files(&cfg(), &file(src)).unwrap();
    let states = call_states(&g);
    assert_eq!(states.len(), 3, "{states:?}");
    assert!(states.iter().all(|s| s == "Proven"), "{states:?}");
}

#[test]
fn total_budget_and_handler_bounds_first() {
    // Per-file cap only: 68 x 1MB files parsed with no total budget,
    // and a syntax error in file 1 masked the aggregate size.
    let big = "x".repeat(1_000_000);
    let files: Vec<SourceFile> = (0..68)
        .map(|i| SourceFile {
            path: format!("src/f{i}.rs"),
            crate_name: "demo".into(),
            source: big.clone(),
        })
        .collect();
    let e = parse_files(&cfg(), &files).unwrap_err();
    assert!(e.to_string().contains("total"), "{e}");
    // Handler cloned+deserialized the whole files array before the
    // count cap, and duplicate layers were silently deduped.
    use organelle_host::{CallContext, Host};
    use serde_json::json;
    let h = Host::new();
    let o = ref_code_graph_parse::organelle();
    let call = |input| o.handle(&CallContext::new("t", vec![]), &*h, "parse", input);
    let many: Vec<_> = (0..10_001).map(|_| json!({})).collect();
    let e = call(json!({
        "config": {"layers": ["call_graph"], "max_file_bytes": 1000, "cross_file_resolution": true},
        "files": many
    }))
    .unwrap_err();
    assert!(
        e.message.contains("files") && e.message.contains("cap"),
        "{}",
        e.message
    );
    let e = call(json!({
        "config": {"layers": ["call_graph", "call_graph"], "max_file_bytes": 1000, "cross_file_resolution": true},
        "files": [{"path": "src/lib.rs", "crate_name": "demo", "source": "fn a() {}"}]
    }))
    .unwrap_err();
    assert!(e.message.contains("duplicate"), "{}", e.message);
    // Unknown op/field echoes were unbounded.
    let long = format!("{}\u{202e}", "x".repeat(5000));
    let e = o
        .handle(&CallContext::new("t", vec![]), &*h, &long, json!({}))
        .unwrap_err();
    assert!(e.message.len() <= 160 && !e.message.contains('\u{202e}'));
}

#[test]
fn enclosing_spans_and_inverted_ranges() {
    // Inverted range matched any function spanning both bounds.
    let mut src = String::from("fn big() {\n");
    for _ in 0..18 {
        src.push_str("    let _x = 1;\n");
    }
    src.push_str("}\n");
    assert!(enclosing_functions(&src, &[(15, 5)]).is_empty());
    assert_eq!(enclosing_functions(&src, &[(5, 15)]), vec!["big"]);
    // Attribute / visibility lines are part of the function item.
    let src2 = "#[inline]\npub fn marked() {}\n";
    assert_eq!(enclosing_functions(src2, &[(1, 1)]), vec!["marked"]);
    // Trait default-method bodies were truncated to the fn token line.
    let src3 = "trait T {\n    fn d(&self) {\n        let _y = 2;\n    }\n}\n";
    assert_eq!(enclosing_functions(src3, &[(3, 3)]), vec!["d"]);
}
