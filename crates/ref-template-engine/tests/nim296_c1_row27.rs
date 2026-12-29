//! NIM-296 C1 row27: NO row27 ok output exists in nim-296 pack
//! (seeded P027 is Row 88 principal_key_registry — attribution
//! DISPROVEN). This pin verifies source offline; slot stays
//! blocker-receipt until firing lane fires canonical row27 call.
use ref_template_engine::render::Renderer;
use ref_template_engine::Value;
use std::fs;

#[test]
fn row27_undefined_is_empty_and_defined_renders() {
    let dir = std::env::temp_dir().join(format!("nim296-row27-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("t.j2"), "[{{ missing }}] {{ name }}").unwrap();
    let mut r = Renderer::new(&dir);
    let ctx = Value::map(vec![("name".into(), Value::str("ok"))]);
    assert_eq!(r.render("t.j2", ctx).unwrap(), "[] ok");
    let _ = fs::remove_dir_all(&dir);
}
