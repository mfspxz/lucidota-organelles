use organelle_host::{CallContext, Host, Organelle};
use ref_code_graph_parse::*;
use serde_json::json;
use std::sync::Arc;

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
fn call(op: &str, input: serde_json::Value) -> Result<serde_json::Value, String> {
    let h = Host::new();
    let o: Arc<dyn Organelle> = organelle();
    o.handle(&CallContext::new("t", vec![]), &*h, op, input)
        .map_err(|e| e.to_string())
}

#[test]
fn valid_parse_enclosing_manifest_preserved_wave163() {
    let g = parse_files(
        &cfg(),
        &[file(
            "src/lib.rs",
            "demo",
            "pub fn a() { b(); }\nfn b() {}\n",
        )],
    )
    .unwrap();
    assert!(g.nodes.iter().any(|n| n.name == "a"));
    assert_eq!(
        enclosing_functions("fn a() {}\nfn b() {}\n", &[(2, 2)]),
        vec!["b"]
    );
    let m = call(
        "enclosing_functions",
        json!({"source": "fn a() {}\n", "ranges": [[1, 1]]}),
    )
    .unwrap();
    assert_eq!(m["functions"], json!(["a"]));
}

#[test]
fn extended_invisibles_rejected_and_masked() {
    let desc = organelle().manifest().description;
    assert!(
        desc.contains("strict"),
        "manifest must declare strict handling: {desc}"
    );
    // U+E0100 (variation selectors supplement) in identities.
    for bad in ["src/lib.rs\u{e0100}", "src/\u{e01ef}lib.rs"] {
        let e = parse_files(&cfg(), &[file(bad, "demo", "fn a() {}")]).unwrap_err();
        assert!(!e.to_string().contains('\u{e0100}'), "echo leaked: {e}");
        assert!(!e.to_string().contains('\u{e01ef}'), "echo leaked: {e}");
    }
    assert!(parse_files(&cfg(), &[file("src/lib.rs", "demo\u{e0100}", "fn a() {}")]).is_err());
    // Unknown op / field echoes mask it too.
    let e = call("parse\u{e0100}", json!({})).unwrap_err();
    assert!(!e.contains('\u{e0100}'), "op echo leaked: {e}");
}

#[test]
fn missing_null_mistyped_unknown_distinct_with_shapes() {
    let cases: Vec<(serde_json::Value, &str)> = vec![
        (json!({"ranges": []}), "missing field \"source\""),
        (
            json!({"source": null, "ranges": []}),
            "null field \"source\"",
        ),
        (
            json!({"source": 7, "ranges": []}),
            "mistyped field \"source\": must be a string, got number",
        ),
        (
            json!({"source": "fn a(){}", "ranges": null}),
            "null field \"ranges\"",
        ),
        (
            json!({"source": "fn a(){}", "ranges": {}}),
            "mistyped field \"ranges\": must be an array, got object",
        ),
        (
            json!({"source": "fn a(){}", "ranges": [], "bogus": [1]}),
            "unknown field \"bogus\" (array)",
        ),
        (json!([1, 2]), "input must be object, got array"),
        (json!(null), "input must be object, got null"),
    ];
    for (input, want) in cases {
        let e = call("enclosing_functions", input).unwrap_err();
        assert!(e.contains(want), "want {want:?} in {e:?}");
    }
    let e = call("parse", json!({"config": null, "files": []})).unwrap_err();
    assert!(e.contains("null field \"config\""), "{e}");
    let e = call("parse", json!({"config": [], "files": []})).unwrap_err();
    assert!(
        e.contains("mistyped field \"config\": must be an object, got array"),
        "{e}"
    );
}

#[test]
fn duplicate_method_identities_rejected() {
    // Two inherent impls of one type with the same method (and the
    // same trait impl twice) collide on node id; dedup kept one.
    let src = "struct S;\nimpl S { fn m(&self) {} }\nimpl S { fn m(&self) {} }\n";
    assert!(
        parse_files(&cfg(), &[file("src/lib.rs", "demo", src)]).is_err(),
        "duplicate inherent method accepted"
    );
    let src2 = "trait T { fn m(&self); }\nstruct S;\nimpl T for S { fn m(&self) {} }\nimpl T for S { fn m(&self) {} }\n";
    assert!(
        parse_files(&cfg(), &[file("src/lib.rs", "demo", src2)]).is_err(),
        "duplicate trait method accepted"
    );
}

#[test]
fn enclosing_zero_ranges_and_super_past_root() {
    // Ranges are 1-indexed: a 0 bound is malformed, not line 1.
    assert!(enclosing_functions("fn a() {}\n", &[(0, 0)]).is_empty());
    assert!(enclosing_functions("fn a() {}\n", &[(0, 1)]).is_empty());
    // super:: past the crate root must not resolve Proven at root.
    let src = "fn target() {}\nmod inner { pub fn caller() { super::super::target(); } }\n";
    let g = parse_files(&cfg(), &[file("src/lib.rs", "demo", src)]).unwrap();
    let target = g.nodes.iter().find(|n| n.name == "target").unwrap();
    let caller = g.nodes.iter().find(|n| n.name == "caller").unwrap();
    assert!(
        !g.assertions.iter().any(|a| a.predicate == "calls"
            && a.subject.as_node() == Some(caller.id.as_str())
            && a.object.as_node() == Some(target.id.as_str())
            && format!("{:?}", a.state) == "Proven"),
        "super past root resolved Proven: {:?}",
        g.assertions
    );
}

#[test]
fn crate_and_path_identities_canonical() {
    for (path, krate) in [
        ("src/lib.rs", "a::b"),
        ("src/lib.rs", "demo crate"),
        ("../escape.rs", "demo"),
        ("/abs/lib.rs", "demo"),
        ("src\\lib.rs", "demo"),
        ("src//lib.rs", "demo"),
        ("src/./lib.rs", "demo"),
        ("C:/lib.rs", "demo"),
    ] {
        assert!(
            parse_files(&cfg(), &[file(path, krate, "fn a() {}")]).is_err(),
            "accepted path={path:?} crate={krate:?}"
        );
    }
}
