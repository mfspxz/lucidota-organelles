use organelle_host::{CallContext, Host, Organelle};
use ref_template_engine::{organelle, Renderer, Value};
use serde_json::json;
use std::path::PathBuf;
use std::sync::Arc;

fn tmpdir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("tj60-{tag}-{}", std::process::id()));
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
    let out = render(
        "valid",
        "Hello {{ name | upper }}:{% for k, v in m.items() %} {{ k }}={{ v }}{% endfor %} [{{ missing }}]",
        ctx(vec![
            ("name", Value::str("zack")),
            (
                "m",
                Value::Map(vec![("a".into(), Value::Int(1)), ("b".into(), Value::Int(2))]),
            ),
        ]),
    )
    .unwrap();
    assert_eq!(out, "Hello ZACK: a=1 b=2 []");
    assert_eq!(
        render(
            "valid2",
            "{{ 7 // 2 }} {{ 7 % 3 }} {{ 7 / 2 }}",
            ctx(vec![])
        )
        .unwrap(),
        "3 1 3.5"
    );
}

#[test]
fn organelle_unknown_fields_and_lossy_numbers_rejected() {
    let dir = tmpdir("org");
    std::fs::write(dir.join("t.j2"), "{{ x }}").unwrap();
    let d = dir.to_str().unwrap().to_string();
    let h = Host::new();
    let o: Arc<dyn Organelle> = organelle();
    let c = CallContext::new("t", vec![]);
    let call = |input: serde_json::Value| o.handle(&c, &*h, "render", input);
    // Unknown/typo'd fields silently ignored today.
    assert!(
        call(json!({"templates_dir": d, "template": "t.j2", "context": {"x": 1}, "evil": 1}))
            .is_err()
    );
    // u64 beyond i64 must not silently round through f64.
    assert!(
        call(json!({"templates_dir": d, "template": "t.j2", "context": {"x": u64::MAX}})).is_err(),
        "lossy u64 context number rendered rounded"
    );
    // Exact values still render.
    let ok = call(json!({"templates_dir": d, "template": "t.j2", "context": {"x": 1.5}})).unwrap();
    assert_eq!(ok["rendered"], json!("1.5"));
    for contract in &o.manifest().contracts {
        assert_eq!(contract.input_schema["additionalProperties"], json!(false));
    }
    // Direct API: a non-map context must not silently render all-undefined.
    let mut r = Renderer::new(&dir);
    assert!(r.render("t.j2", Value::List(vec![Value::Int(1)])).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn iteration_and_macro_depth_budget() {
    // Nested empty loops: no output, but 25M iterations of work.
    let items: Vec<Value> = (0..5000).map(Value::Int).collect();
    let out = render(
        "budget",
        "{% for i in items %}{% for j in items %}{% endfor %}{% endfor %}done",
        ctx(vec![("items", Value::List(items))]),
    );
    assert!(out.is_err(), "nested-loop work unbounded: {out:?}");
    // A 200-deep macro call chain must hit a depth budget, not the stack.
    let mut template = String::new();
    for i in 0..200 {
        template.push_str(&format!(
            "{{% macro m{i}() %}}{}{{% endmacro %}}",
            if i == 199 {
                "end".to_string()
            } else {
                format!("{{{{ m{}() }}}}", i + 1)
            }
        ));
    }
    template.push_str("{{ m0() }}");
    let out = render("macrodepth", &template, ctx(vec![]));
    assert!(out.is_err(), "macro call depth unbounded: {out:?}");
    // Ordinary loops still render.
    let small: Vec<Value> = (0..100).map(Value::Int).collect();
    assert_eq!(
        render(
            "budget-ok",
            "{% for i in items %}{{ i }},{% endfor %}",
            ctx(vec![("items", Value::List(small))])
        )
        .unwrap()
        .matches(',')
        .count(),
        100
    );
}

#[test]
fn arithmetic_checked_not_saturating_or_infinite() {
    for (tag, template, context) in [
        ("div0", "{{ 1 / 0 }}", ctx(vec![])),
        ("mod0", "{{ 5 % 0 }}", ctx(vec![])),
        ("fdiv0", "{{ 5 // 0 }}", ctx(vec![])),
        ("fdiv0f", "{{ x / 0 }}", ctx(vec![("x", Value::Float(1.5))])),
        (
            "overflow",
            "{{ x + 1 }}",
            ctx(vec![("x", Value::Int(i64::MAX))]),
        ),
        (
            "underflow",
            "{{ x - 1 }}",
            ctx(vec![("x", Value::Int(i64::MIN))]),
        ),
        (
            "muloverflow",
            "{{ x * 2 }}",
            ctx(vec![("x", Value::Int(i64::MAX))]),
        ),
        ("negmin", "{{ -x }}", ctx(vec![("x", Value::Int(i64::MIN))])),
    ] {
        let out = render(tag, template, context);
        assert!(out.is_err(), "{template} rendered {out:?}");
    }
}

#[test]
fn for_loop_semantics_strict() {
    // Jinja iterates a string's characters.
    assert_eq!(
        render(
            "forstr",
            "{% for c in s %}{{ c }}.{% endfor %}",
            ctx(vec![("s", Value::str("ab"))])
        )
        .unwrap(),
        "a.b."
    );
    // Non-iterables are errors, not silently empty (Undefined stays empty).
    for (tag, v) in [
        ("forint", Value::Int(3)),
        ("forbool", Value::Bool(true)),
        ("fornull", Value::Null),
    ] {
        assert!(
            render(tag, "{% for i in x %}y{% endfor %}", ctx(vec![("x", v)])).is_err(),
            "{tag} silently rendered empty"
        );
    }
    assert_eq!(
        render(
            "forundef",
            "{% for i in missing %}y{% endfor %}ok",
            ctx(vec![])
        )
        .unwrap(),
        "ok"
    );
    // Tuple unpacking arity must match exactly.
    let pairs = |items: Vec<Value>| ctx(vec![("items", Value::List(items))]);
    assert!(render(
        "unpack1",
        "{% for a, b in items %}{{ a }}{{ b }}{% endfor %}",
        pairs(vec![Value::List(vec![Value::Int(1)])]),
    )
    .is_err());
    assert!(render(
        "unpack3",
        "{% for a, b in items %}{{ a }}{{ b }}{% endfor %}",
        pairs(vec![Value::List(vec![
            Value::Int(1),
            Value::Int(2),
            Value::Int(3)
        ])]),
    )
    .is_err());
    assert!(render(
        "unpackscalar",
        "{% for a, b in items %}{{ a }}{{ b }}{% endfor %}",
        pairs(vec![Value::Int(1)]),
    )
    .is_err());
}

#[test]
fn duplicate_definitions_rejected() {
    // Duplicate context keys: last-wins silently today.
    let dup_ctx = Value::Map(vec![
        ("x".into(), Value::Int(1)),
        ("x".into(), Value::Int(2)),
    ]);
    assert!(render("dupctx", "{{ x }}", dup_ctx).is_err());
    // Duplicate macro definitions in one template.
    assert!(render(
        "dupmacro",
        "{% macro m() %}one{% endmacro %}{% macro m() %}two{% endmacro %}{{ m() }}",
        ctx(vec![]),
    )
    .is_err());
}
