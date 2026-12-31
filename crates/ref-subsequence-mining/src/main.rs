use std::io::Read;
use std::process::ExitCode;
fn main() -> ExitCode {
    if std::env::args().nth(1).as_deref() == Some("--manifest") {
        println!(
            "{}",
            serde_json::to_string(&ref_subsequence_mining::manifest()).unwrap()
        );
        return ExitCode::SUCCESS;
    }
    // Wave93: stdin was read unbounded before any cap applied.
    const MAX_STDIN: u64 = 64 * 1024 * 1024;
    let mut s = String::new();
    if std::io::stdin()
        .take(MAX_STDIN + 1)
        .read_to_string(&mut s)
        .is_err()
    {
        return ExitCode::from(2);
    }
    if s.len() as u64 > MAX_STDIN {
        eprintln!("input too large: cap {MAX_STDIN} bytes");
        return ExitCode::from(2);
    }
    let v: serde_json::Value = match serde_json::from_str(&s) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("bad json: {e}");
            return ExitCode::from(2);
        }
    };
    match ref_subsequence_mining::handle_op(v["op"].as_str().unwrap_or(""), &v["input"]) {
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
