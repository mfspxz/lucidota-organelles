//! Wave94 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use organelle_host::{CallContext, Host, Organelle};
use ref_template_engine::{organelle, Renderer, Value};
use serde_json::json;
use std::path::PathBuf;
use std::sync::Arc;

fn tmpdir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("tj94-{tag}-{}", std::process::id()));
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

#[test]
fn valid_semantics_preserved() {
    assert_eq!(
        render(
            "valid",
            "{% macro m(a) %}[{{ a }}]{% endmacro %}{{ m(1) }} {{ x ~ y }} {{ 1.5 }}",
            ctx(vec![("x", Value::str("a")), ("y", Value::str("b"))])
        )
        .unwrap(),
        "[1] ab 1.5"
    );
    assert_eq!(
        render(
            "valid2",
            "{% if x > 1 %}big{% else %}small{% endif %}",
            ctx(vec![("x", Value::Int(2))])
        )
        .unwrap(),
        "big"
    );
}

#[test]
fn exact_integer_comparison_not_through_f64() {
    // 9007199254740993 == 9007199254740992.0 through f64, and
    // i64::MAX compared equal to i64::MAX-1.
    let out = render(
        "exactcmp",
        "{{ a == b }} {{ a > b }} {{ m > n }} {{ m == n }}",
        ctx(vec![
            ("a", Value::Int(9_007_199_254_740_993)),
            ("b", Value::Float(9_007_199_254_740_992.0)),
            ("m", Value::Int(i64::MAX)),
            ("n", Value::Int(i64::MAX - 1)),
        ]),
    )
    .unwrap();
    assert_eq!(out, "False True True False");
}

#[test]
fn string_expansion_bounded() {
    // ~ concatenation had no cap (string + was capped): doubling via
    // set reached gigabytes within the step budget. join/replace
    // expansion was likewise unbounded.
    let mut template = "{% set x = 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa' %}".to_string();
    for _ in 0..25 {
        template.push_str("{% set x = x ~ x %}");
    }
    template.push_str("{{ x | length }}");
    assert!(
        render("concat", &template, ctx(vec![])).is_err(),
        "concat doubling unbounded"
    );
    let items: Vec<Value> = (0..10_000).map(|_| Value::str("x".repeat(100))).collect();
    assert!(
        render(
            "join",
            "{{ items | join(sep) | length }}",
            ctx(vec![
                ("items", Value::List(items)),
                ("sep", Value::str("y".repeat(1000)))
            ])
        )
        .is_err(),
        "join expansion unbounded"
    );
    assert!(
        render(
            "replace",
            "{{ s | replace('a', big) | length }}",
            ctx(vec![
                ("s", Value::str("a".repeat(10_000))),
                ("big", Value::str("y".repeat(1000)))
            ])
        )
        .is_err(),
        "replace expansion unbounded"
    );
}

#[test]
fn deep_nesting_errors_not_stack_overflow() {
    // Nested blocks and nested expressions recursed without a depth
    // bound: parse/eval/drop stack-overflowed (abort, not error).
    let mut template = String::new();
    for _ in 0..20_000 {
        template.push_str("{% if true %}");
    }
    template.push('x');
    for _ in 0..20_000 {
        template.push_str("{% endif %}");
    }
    assert!(
        render("deepif", &template, ctx(vec![])).is_err(),
        "deep if nesting accepted"
    );
    let template = format!("{{{{ {}1{} }}}}", "(".repeat(20_000), ")".repeat(20_000));
    assert!(
        render("deepparen", &template, ctx(vec![])).is_err(),
        "deep parens accepted"
    );
    let template = format!("{{{{ {}true }}}}", "not ".repeat(20_000));
    assert!(
        render("deepnot", &template, ctx(vec![])).is_err(),
        "deep not accepted"
    );
    // Long left-associative chain: eval/drop recursion depth = chain.
    let template = format!("{{{{ {} }}}}", vec!["1"; 50_000].join(" + "));
    assert!(
        render("deepchain", &template, ctx(vec![])).is_err(),
        "deep chain accepted"
    );
}

#[test]
fn organelle_context_byte_bound_and_echoes() {
    let dir = tmpdir("org");
    std::fs::write(dir.join("t.j2"), "{{ x }}").unwrap();
    let d = dir.to_str().unwrap().to_string();
    let h = Host::new();
    let o: Arc<dyn Organelle> = organelle();
    let c = CallContext::new("t", vec![]);
    // A single huge string bypassed the byte bound: bytes were checked
    // at node start, before the string's own length was added, and no
    // node followed it.
    let big = "a".repeat(10_000_000);
    assert!(
        o.handle(
            &c,
            &*h,
            "render",
            json!({"templates_dir": d, "template": "t.j2", "context": {"x": big}})
        )
        .is_err(),
        "single huge context string bypassed byte bound"
    );
    // Unknown op/field echoes were unbounded with bidi.
    let big_op = "x".repeat(100_000) + "\u{202e}";
    let e = o.handle(&c, &*h, &big_op, json!({})).unwrap_err();
    assert!(e.message.len() <= 200, "op echo {} chars", e.message.len());
    assert!(!e.message.contains('\u{202e}'));
    let e = o
        .handle(
            &c,
            &*h,
            "render",
            json!({"templates_dir": d, "template": "t.j2", "context": {}, big_op.clone(): 1}),
        )
        .unwrap_err();
    assert!(
        e.message.len() <= 200,
        "field echo {} chars",
        e.message.len()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn trailing_tokens_and_macro_args_strict() {
    // Trailing tokens in if/set tags were silently ignored.
    assert!(render("iftrail", "{% if true junk %}y{% endif %}", ctx(vec![])).is_err());
    assert!(render("settrail", "{% set x = 1 junk %}{{ x }}", ctx(vec![])).is_err());
    assert!(render(
        "elifrail",
        "{% if false %}a{% elif true junk %}b{% endif %}",
        ctx(vec![])
    )
    .is_err());
    // Extra positional / unknown keyword macro arguments were dropped.
    assert!(
        render(
            "macroextra",
            "{% macro m(a) %}{{ a }}{% endmacro %}{{ m(1, 2) }}",
            ctx(vec![])
        )
        .is_err(),
        "extra macro arg dropped"
    );
    assert!(
        render(
            "macrokv",
            "{% macro m(a) %}{{ a }}{% endmacro %}{{ m(a=1, b=2) }}",
            ctx(vec![])
        )
        .is_err(),
        "unknown macro kwarg dropped"
    );
    assert!(
        render(
            "macrodup",
            "{% macro m(a, a) %}{{ a }}{% endmacro %}{{ m(1, 2) }}",
            ctx(vec![])
        )
        .is_err(),
        "duplicate macro param accepted"
    );
}
