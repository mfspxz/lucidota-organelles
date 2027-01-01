// Wave128: ref-template-engine 23 -> 29. Composition: 1 guard + 5 defect.
#![cfg(feature = "organelle")]

use organelle_host::{CallContext, Host, Organelle};
use organelle_manifest::MutationClass;
use ref_template_engine::{organelle, Renderer, Value};
use serde_json::json;
use std::path::PathBuf;
use std::sync::Arc;

fn tmpdir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("tj128-{tag}-{}", std::process::id()));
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

fn call(
    o: &Arc<dyn Organelle>,
    input: serde_json::Value,
) -> Result<serde_json::Value, organelle_host::OrganelleError> {
    let h = Host::new();
    o.handle(&CallContext::new("t", vec![]), &*h, "render", input)
}

#[test]
fn guard_valid_semantics_preserved() {
    assert_eq!(
        render(
            "guard",
            "{% for x in items %}{{ loop.index }}={{ x }};{% endfor %}{{ missing }}",
            ctx(vec![(
                "items",
                Value::List(vec![Value::str("a"), Value::str("b")])
            )])
        )
        .unwrap(),
        "1=a;2=b;"
    );
    // A close delimiter inside a quoted string is not a tag end.
    assert_eq!(
        render("guard2", "{{ 'a}}b' }}", ctx(vec![])).unwrap(),
        "a}}b"
    );
}

#[test]
fn unterminated_tags_rejected_not_literal_text() {
    // The lexer treated an unterminated tag as plain text, so a
    // truncated template rendered its own markup silently.
    for (tag, template) in [
        ("unterm-out", "hello {{ name"),
        ("unterm-tag", "{% if x %}yes"),
        ("unterm-comment", "hello {# note"),
        ("unterm-quote", "{{ 'abc }}"),
        ("unterm-else", "{% if x %}a{% else %}b"),
    ] {
        assert!(
            render(
                tag,
                template,
                ctx(vec![("name", Value::str("n")), ("x", Value::Bool(true))])
            )
            .is_err(),
            "unterminated template {template:?} rendered"
        );
    }
}

#[test]
fn output_cap_checked_after_final_node() {
    // The cap was checked at node start only: one huge final
    // output sailed past 1_000_000 bytes and returned Ok.
    let big = "x".repeat(1_000_001);
    assert!(
        render("cap", "{{ big }}", ctx(vec![("big", Value::Str(big))])).is_err(),
        "oversize final output returned"
    );
    let exact = "x".repeat(1_000_000);
    assert_eq!(
        render("cap2", "{{ big }}", ctx(vec![("big", Value::Str(exact))]))
            .unwrap()
            .len(),
        1_000_000
    );
}

#[test]
fn dict_literal_duplicate_keys_last_wins() {
    // Duplicate dict-literal keys were kept and lookup took the
    // first; Python/Jinja dicts keep the last value.
    assert_eq!(
        render("dictdup", "{{ {'a': 1, 'a': 2}.a }}", ctx(vec![])).unwrap(),
        "2"
    );
    assert_eq!(
        render(
            "dictdup2",
            "{{ {'a': 1, 'b': 9, 'a': 2} | length }}",
            ctx(vec![])
        )
        .unwrap(),
        "2"
    );
}

#[test]
fn filter_and_method_arguments_strict() {
    // Extra/missing filter and method arguments were silently
    // dropped or defaulted; strip(chars) ignored its argument.
    for (tag, template) in [
        ("f1", "{{ 'abc' | length(1) }}"),
        ("f2", "{{ 'abc' | upper(1) }}"),
        ("f3", "{{ 'abc' | replace('a') }}"),
        ("f4", "{{ 'abc' | replace('a', 'b', 1, 2) }}"),
        ("f5", "{{ missing | default }}"),
        ("f6", "{{ 'a,b' | join(',', 'x') }}"),
        ("m1", "{{ d.get() }}"),
        ("m2", "{{ d.items(1) }}"),
        ("m3", "{{ 'abc'.replace('a') }}"),
    ] {
        assert!(
            render(
                tag,
                template,
                ctx(vec![("d", ctx(vec![("a", Value::Int(1))]))])
            )
            .is_err(),
            "template {template:?} accepted bad arguments"
        );
    }
    // Jinja argument semantics that do exist keep working.
    assert_eq!(
        render("strip", "{{ 'xyhelloxy'.strip('xy') }}", ctx(vec![])).unwrap(),
        "hello"
    );
    assert_eq!(
        render(
            "replcount",
            "{{ 'aaa' | replace('a', 'b', 2) }}",
            ctx(vec![])
        )
        .unwrap(),
        "bba"
    );
    assert_eq!(
        render(
            "defbool",
            "{{ '' | default('fallback', true) }}",
            ctx(vec![])
        )
        .unwrap(),
        "fallback"
    );
    assert_eq!(
        render("defbool2", "{{ '' | default('fallback') }}", ctx(vec![])).unwrap(),
        ""
    );
}

#[test]
fn organelle_distinct_fields_echoes_and_manifest() {
    let org = organelle();
    let missing = call(&org, json!({"template": "t.j2", "context": {}})).unwrap_err();
    let mistyped = call(
        &org,
        json!({"templates_dir": 42, "template": "t.j2", "context": {}}),
    )
    .unwrap_err();
    let empty = call(
        &org,
        json!({"templates_dir": "", "template": "t.j2", "context": {}}),
    )
    .unwrap_err();
    assert!(missing.message.contains("missing"), "{}", missing.message);
    assert!(
        mistyped.message.contains("mistyped"),
        "{}",
        mistyped.message
    );
    assert_ne!(empty.message, missing.message);
    assert_ne!(empty.message, mistyped.message);
    let ctx_missing = call(&org, json!({"templates_dir": "/tmp", "template": "t.j2"})).unwrap_err();
    let ctx_mistyped = call(
        &org,
        json!({"templates_dir": "/tmp", "template": "t.j2", "context": []}),
    )
    .unwrap_err();
    assert!(
        ctx_missing.message.contains("missing"),
        "{}",
        ctx_missing.message
    );
    assert!(
        ctx_mistyped.message.contains("mistyped"),
        "{}",
        ctx_mistyped.message
    );
    // Unknown-field echoes sanitize extended invisibles.
    let err = call(
        &org,
        json!({"templates_dir": "/tmp", "template": "t.j2", "context": {}, "x\u{fe0f}\u{3164}": 1}),
    )
    .unwrap_err();
    assert!(
        !err.message.contains('\u{fe0f}') && !err.message.contains('\u{3164}'),
        "echo leaked invisibles: {}",
        err.message
    );
    let m = org.manifest();
    assert_eq!(m.contracts[0].mutation_class, Some(MutationClass::ReadOnly));
}
