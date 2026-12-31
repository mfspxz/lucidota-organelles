use std::io::Read;
use std::process::ExitCode;
/// Real-invocation surface: `--manifest` prints manifest JSON; otherwise
/// reads {"op": "...", "input": {...}} from stdin, prints output JSON.
fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() == 1 && args[0] == "--manifest" {
        println!(
            "{}",
            serde_json::to_string(&ref_evolved_hoeffding_gini::manifest()).unwrap()
        );
        return ExitCode::SUCCESS;
    }
    if !args.is_empty() {
        eprintln!("usage: [--manifest] < envelope-json");
        return ExitCode::from(2);
    }
    // Wave109: stdin was read unbounded and the envelope was lenient
    // (extra fields ignored, mistyped op became "", missing input null,
    // unknown CLI args ignored, --manifest accepted trailing junk).
    let mut s = String::new();
    if std::io::stdin()
        .take(16 * 1024 * 1024 + 1)
        .read_to_string(&mut s)
        .is_err()
    {
        return ExitCode::from(2);
    }
    if s.len() > 16 * 1024 * 1024 {
        eprintln!("stdin exceeds 16MiB cap");
        return ExitCode::from(2);
    }
    let v: serde_json::Value = match serde_json::from_str(&s) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("bad json: {e}");
            return ExitCode::from(2);
        }
    };
    let envelope_ok = v.as_object().is_some_and(|o| {
        o.keys().all(|k| k == "op" || k == "input")
            && o.get("op").is_some_and(|op| op.is_string())
            && o.contains_key("input")
    });
    if !envelope_ok {
        eprintln!("envelope must be exactly {{\"op\": string, \"input\": value}}");
        return ExitCode::from(2);
    }
    match ref_evolved_hoeffding_gini::handle_op(v["op"].as_str().unwrap_or(""), &v["input"]) {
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
