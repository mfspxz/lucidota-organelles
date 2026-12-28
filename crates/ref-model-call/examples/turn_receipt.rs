//! Offline speaker example. Requires a fresh directory and uses the local echo.
use organelle_host::{CallContext, Host};
use serde_json::json;

fn main() {
    let dir = std::path::PathBuf::from(std::env::args_os().nth(1).expect("new state directory"));
    std::fs::create_dir(&dir).expect("use a fresh state directory");
    let dir = dir.canonicalize().unwrap();
    std::env::remove_var("MODEL_API_URL");
    let host = Host::new();
    host.set_write_roots(vec![dir.clone()]).unwrap();
    host.enable_receipt_log(dir.join("receipts.log").to_str().unwrap())
        .unwrap();
    host.register(ref_model_call::organelle()).unwrap();
    let ctx = CallContext::new("demo-operator", vec!["model.call".into()]);
    let response = host
        .call(
            &ctx,
            "mc",
            "chat",
            json!({
                "messages":[{"role":"user","content":"Check the dispatch board."}]
            }),
        )
        .unwrap();
    println!("{}", response.receipt_id);
}
