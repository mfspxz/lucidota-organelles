// Wave165: ref-template-engine 29 -> 35. Composition: 1 guard + 5 defect.
#![cfg(feature = "organelle")]

use organelle_host::{CallContext, Host, Organelle};
use ref_template_engine::{organelle, Renderer, Value};
use serde_json::json;
use std::path::PathBuf;
use std::sync::Arc;

fn tmpdir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("tj165-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn ctx(pairs: Vec<(&str, Value)>) -> Value {
    Value::Map(pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
}

fn render(tag: &str, template: &str, context: Value) -> Result<String, String> {
    let dir = tmpdir(tag);
    std::fs::write(dir.join("t.j2"), template).unwrap();
    let mut r = Renderer::new(&dir);
    let out = r.render("t.j2", context);
    let _ = std::fs::remove_dir_all(&dir);
    out
}

fn call_op(
    o: &Arc<dyn Organelle>,
    op: &str,
    input: serde_json::Value,
) -> Result<serde_json::Value, organelle_host::OrganelleError> {
    let h = Host::new();
    o.handle(&CallContext::new("t", vec![]), &*h, op, input)
}

#[test]
fn guard_valid_semantics_preserved() {
    assert_eq!(
        render(
            "guard",
            "{% for x in items %}{{ loop.index }}={{ x }};{% endfor %}{{ xs[1] }}{{ xs[0:2] | join(',') }}",
            ctx(vec![
                ("items", Value::List(vec![Value::str("a"), Value::str("b")])),
                (
                    "xs",
                    Value::List(vec![Value::Int(10), Value::Int(20), Value::Int(30)])
                ),
            ])
        )
        .unwrap(),
        "1=a;2=b;2010,20"
    );
    // Out-of-range integer index stays undefined (Jinja default).
    assert_eq!(
        render(
            "guard2",
            "[{{ xs[9] }}]",
            ctx(vec![("xs", Value::List(vec![Value::Int(1)]))])
        )
        .unwrap(),
        "[]"
    );
}

#[test]
fn extended_invisible_supplement_and_space_echoes_masked() {
    // U+E0100..U+E01EF and unicode space separators leaked through
    // bounded_echo (wave128 set stopped at U+E007F).
    let org = organelle();
    let err = call_op(
        &org,
        "render",
        json!({"templates_dir": "/tmp", "template": "t.j2", "context": {},
               "x\u{e0100}\u{a0}": 1}),
    )
    .unwrap_err();
    assert!(
        !err.message.contains('\u{e0100}') && !err.message.contains('\u{a0}'),
        "echo leaked invisibles: {}",
        err.message
    );
    let err = call_op(&org, "render\u{e01ef}", json!({})).unwrap_err();
    assert!(
        !err.message.contains('\u{e01ef}'),
        "op echo leaked: {}",
        err.message
    );
    assert_eq!(
        ref_template_engine::engine::bounded_echo("a\u{e0100}\u{2003}b"),
        "a??b"
    );
}

#[test]
fn field_shapes_named_and_null_distinct() {
    let org = organelle();
    let e = call_op(&org, "render", json!([])).unwrap_err();
    assert!(e.message.contains("array"), "{}", e.message);
    let e = call_op(
        &org,
        "render",
        json!({"templates_dir": "/tmp", "template": "t.j2", "context": {}, "bogus": [1]}),
    )
    .unwrap_err();
    assert!(
        e.message.contains("bogus") && e.message.contains("array"),
        "{}",
        e.message
    );
    let e = call_op(
        &org,
        "render",
        json!({"templates_dir": null, "template": "t.j2", "context": {}}),
    )
    .unwrap_err();
    assert!(e.message.contains("null"), "{}", e.message);
    let e = call_op(
        &org,
        "render",
        json!({"templates_dir": 42, "template": "t.j2", "context": {}}),
    )
    .unwrap_err();
    assert!(e.message.contains("number"), "{}", e.message);
    let e = call_op(
        &org,
        "render",
        json!({"templates_dir": "/tmp", "template": "t.j2", "context": null}),
    )
    .unwrap_err();
    assert!(e.message.contains("null"), "{}", e.message);
    let e = call_op(
        &org,
        "render",
        json!({"templates_dir": "/tmp", "template": "t.j2", "context": []}),
    )
    .unwrap_err();
    assert!(e.message.contains("array"), "{}", e.message);
    let m = org.manifest();
    assert!(m.description.contains("strict"), "{}", m.description);
    for c in &m.contracts {
        assert!(
            c.description.contains("strict"),
            "{}: {}",
            c.op,
            c.description
        );
    }
}

#[test]
fn slice_and_index_arguments_strict() {
    // Non-integer index/slice bounds silently coerced (floats
    // truncated, strings/undefined became 0, mistyped index became
    // undefined) instead of naming the defect.
    let context = || {
        ctx(vec![
            (
                "xs",
                Value::List(vec![Value::Int(10), Value::Int(20), Value::Int(30)]),
            ),
            ("d", ctx(vec![("a", Value::Int(1))])),
        ])
    };
    for (tag, template) in [
        ("ix1", "{{ xs[1.0] }}"),
        ("ix2", "{{ xs['a'] }}"),
        ("ix3", "{{ xs[true] }}"),
        ("ix4", "{{ d[1] }}"),
        ("sl1", "{{ xs['a':] }}"),
        ("sl2", "{{ xs[1.5:] }}"),
        ("sl3", "{{ xs[:missing] }}"),
        ("sl4", "{{ xs[true:] }}"),
    ] {
        assert!(
            render(tag, template, context()).is_err(),
            "template {template:?} silently coerced"
        );
    }
    assert_eq!(render("ixok", "{{ xs[-1] }}", context()).unwrap(), "30");
    assert_eq!(
        render("slok", "{{ xs[1:] | join(',') }}", context()).unwrap(),
        "20,30"
    );
}

#[test]
fn load_path_canonical_spelling_and_masked_echoes() {
    // Non-canonical spellings of the same template (a//t, a/./t,
    // trailing slash) loaded as distinct cache entries, and path
    // echoes carried invisibles verbatim.
    let dir = tmpdir("paths");
    std::fs::create_dir_all(dir.join("a")).unwrap();
    std::fs::write(dir.join("a/t.j2"), "hi").unwrap();
    let mut r = Renderer::new(&dir);
    assert_eq!(r.render("a/t.j2", ctx(vec![])).unwrap(), "hi");
    for path in ["a//t.j2", "a/./t.j2", "a/t.j2/", "./a/t.j2"] {
        assert!(
            r.render(path, ctx(vec![])).is_err(),
            "non-canonical path {path:?} loaded"
        );
    }
    let err = r.render("a/t\u{e0100}.j2", ctx(vec![])).unwrap_err();
    assert!(!err.contains('\u{e0100}'), "path echo leaked: {err}");
    let _ = std::fs::remove_dir_all(&dir);
    // templates_dir echo is bounded/masked too.
    let bad = PathBuf::from(format!("/nonexistent\u{e0100}/{}", "x".repeat(200)));
    let mut r = Renderer::new(&bad);
    let err = r.render("t.j2", ctx(vec![])).unwrap_err();
    assert!(
        !err.contains('\u{e0100}') && err.contains('\u{2026}'),
        "templates_dir echo leaked/unbounded: {err}"
    );
}

#[test]
fn context_nested_duplicates_and_invisible_keys_rejected() {
    // Top-level duplicate context keys were rejected (wave60) but
    // nested duplicates silently first-won (dict literals last-win,
    // wave128); invisible context keys were dead identities.
    let nested = ctx(vec![(
        "d",
        Value::Map(vec![
            ("a".to_string(), Value::Int(1)),
            ("a".to_string(), Value::Int(2)),
        ]),
    )]);
    assert!(
        render("nestdup", "{{ d.a }}", nested).is_err(),
        "nested duplicate context key silently resolved"
    );
    let in_list = ctx(vec![(
        "items",
        Value::List(vec![Value::Map(vec![
            ("a".to_string(), Value::Int(1)),
            ("a".to_string(), Value::Int(2)),
        ])]),
    )]);
    assert!(render("listdup", "{{ items[0].a }}", in_list).is_err());
    let org = organelle();
    let dir = tmpdir("ctxkey");
    std::fs::write(dir.join("t.j2"), "hi").unwrap();
    let err = call_op(
        &org,
        "render",
        json!({"templates_dir": dir.to_string_lossy(), "template": "t.j2",
               "context": {"x\u{e0100}": 1}}),
    )
    .unwrap_err();
    assert!(
        !err.message.contains('\u{e0100}'),
        "context key echo leaked: {}",
        err.message
    );
    let _ = std::fs::remove_dir_all(&dir);
}
