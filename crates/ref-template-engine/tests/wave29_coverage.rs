use ref_template_engine::Renderer;
use ref_template_engine::Value;
use std::path::{Path, PathBuf};
fn tmpdir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("tj29-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}
fn ctx(pairs: Vec<(&str, Value)>) -> Value {
    Value::Map(pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
}
#[test]
fn traversal_and_absolute_templates_rejected() {
    let base = tmpdir("trav");
    let dir = base.join("templates");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(base.join("secret.txt"), "SECRET").unwrap();
    std::fs::write(dir.join("ok.j2"), "hi").unwrap();
    let mut r = Renderer::new(&dir);
    assert_eq!(r.render("ok.j2", ctx(vec![])).unwrap(), "hi");
    assert!(r.render("../secret.txt", ctx(vec![])).is_err());
    assert!(r
        .render(base.join("secret.txt").to_str().unwrap(), ctx(vec![]))
        .is_err());
    assert!(r.render("sub/../../secret.txt", ctx(vec![])).is_err());
    assert!(r.render("", ctx(vec![])).is_err());
}
#[test]
fn symlinked_template_escaping_dir_rejected() {
    let base = tmpdir("symlink");
    let dir = base.join("templates");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(base.join("secret.txt"), "SECRET").unwrap();
    std::os::unix::fs::symlink(base.join("secret.txt"), dir.join("link.j2")).unwrap();
    let mut r = Renderer::new(&dir);
    assert!(r.render("link.j2", ctx(vec![])).is_err());
}
#[test]
fn import_traversal_rejected() {
    let base = tmpdir("import");
    let dir = base.join("templates");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        base.join("macros.j2"),
        "{% macro m() %}SECRET{% endmacro %}",
    )
    .unwrap();
    std::fs::write(
        dir.join("main.j2"),
        "{% from \"../macros.j2\" import m %}{{ m() }}",
    )
    .unwrap();
    let mut r = Renderer::new(&dir);
    assert!(r.render("main.j2", ctx(vec![])).is_err());
}
#[test]
fn exact_render_and_undefined() {
    let dir = tmpdir("exact");
    std::fs::write(dir.join("t.j2"), "{% for i in items %}{{ loop.index }}:{{ i | upper }};{% endfor %}[{{ missing }}|{{ missing.deep }}]").unwrap();
    let mut r = Renderer::new(&dir);
    let out = r
        .render(
            "t.j2",
            ctx(vec![(
                "items",
                Value::List(vec![Value::Str("a".into()), Value::Str("b".into())]),
            )]),
        )
        .unwrap();
    assert_eq!(out, "1:A;2:B;[|]");
}
#[test]
fn oversize_template_rejected() {
    let dir = tmpdir("big");
    std::fs::write(dir.join("big.j2"), "x".repeat(1_100_000)).unwrap();
    let mut r = Renderer::new(&dir);
    assert!(r.render("big.j2", ctx(vec![])).is_err());
}
#[test]
fn organelle_strict_fields_and_output_cap() {
    let dir = tmpdir("org");
    std::fs::write(dir.join("t.j2"), "{% for i in items %}{{ i }}{% endfor %}").unwrap();
    let h = organelle_host::Host::new();
    h.register(ref_template_engine::organelle()).unwrap();
    let c = organelle_host::CallContext::new("t", vec![]);
    let d = dir.to_str().unwrap();
    for bad in [json_bad(d)] {
        assert!(h.call(&c, "tj", "render", bad).is_err());
    }
    for bad in [
        serde_json::json!({"template":"t.j2","context":{}}),
        serde_json::json!({"templates_dir":42,"template":"t.j2","context":{}}),
        serde_json::json!({"templates_dir":d,"context":{}}),
        serde_json::json!({"templates_dir":d,"template":"t.j2"}),
        serde_json::json!({"templates_dir":d,"template":"t.j2","context":[]}),
        serde_json::json!({"templates_dir":"","template":"t.j2","context":{}}),
        serde_json::json!({"templates_dir":d,"template":"","context":{}}),
    ] {
        assert!(h.call(&c, "tj", "render", bad).is_err());
    }
    let items: Vec<String> = (0..3000).map(|_| "y".repeat(400)).collect();
    assert!(
        h.call(
            &c,
            "tj",
            "render",
            serde_json::json!({"templates_dir":d,"template":"t.j2","context":{"items":items}})
        )
        .is_err(),
        "rendered output over cap must be refused"
    );
    let ok = h
        .call(
            &c,
            "tj",
            "render",
            serde_json::json!({"templates_dir":d,"template":"t.j2","context":{"items":["a","b"]}}),
        )
        .unwrap()
        .output;
    assert_eq!(ok["rendered"], serde_json::json!("ab"));
    let _ = Path::new(d);
}
fn json_bad(d: &str) -> serde_json::Value {
    serde_json::json!({"templates_dir":d,"template":"../x","context":{}})
}
