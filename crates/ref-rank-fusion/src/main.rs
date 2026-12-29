use std::io::Read;
use std::process::ExitCode;
/// Real-invocation surface: `--manifest` prints the manifest JSON; otherwise
/// reads {"op": "...", "input": {...}} from stdin, prints output JSON.
fn main() -> ExitCode {
    if std::env::args().nth(1).as_deref() == Some("--manifest") {
        println!(
            "{}",
            serde_json::to_string(&ref_rank_fusion::manifest()).unwrap()
        );
        return ExitCode::SUCCESS;
    }
    let mut s = String::new();
    if std::io::stdin().read_to_string(&mut s).is_err() {
        return ExitCode::from(2);
    }
    let v: serde_json::Value = match serde_json::from_str(&s) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("bad json: {e}");
            return ExitCode::from(2);
        }
    };
    let op = v["op"].as_str().unwrap_or("");
    match ref_rank_fusion::handle_op(op, &v["input"]) {
        Ok(out) => {
            println!("{}", out);
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
