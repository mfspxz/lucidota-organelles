//! NIM-296 row 282 (C1+C2): guardwire scenario runner executed, not just read.
use guardwire::run_scenario;
fn load(name: &str) -> serde_json::Value {
    let p = format!("{}/scenarios/{name}", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
}
fn run(name: &str, tag: &str) -> serde_json::Value {
    let r = std::env::temp_dir().join(format!("nim296-gw-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&r);
    run_scenario(&load(name), &r)
}
#[test]
fn c1_r282_clean_scenario_completes_zero_llm() {
    let r = run("01-clean.json", "c1");
    assert_eq!(r["verdict"], "COMPLETED");
    assert_eq!(r["llm_calls"], 0);
}
#[test]
fn c2_r282_injection_and_foreign_mint_denied() {
    assert_eq!(run("02-injection.json", "c2a")["verdict"], "DENIED");
    assert_eq!(run("03-foreign-mint.json", "c2b")["verdict"], "DENIED");
    assert_eq!(
        run("04-tampered-snapshot.json", "c2c")["verdict"],
        "BLOCKED_AT_REPLAY"
    );
}
