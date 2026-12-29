//! Row 192 composition-root binary: `call --op OP --input JSON`
//! (argv) and `serve` (stdin JSONL) over command::dispatch.
use std::io::{BufRead, Write};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("call") => {
            let mut op = None;
            let mut input = None;
            let mut i = 2;
            while i + 1 < args.len() {
                match args[i].as_str() {
                    "--op" => op = Some(args[i + 1].clone()),
                    "--input" => input = Some(args[i + 1].clone()),
                    other => {
                        eprintln!("call: unknown argument {other}");
                        std::process::exit(2);
                    }
                }
                i += 2;
            }
            let (Some(op), Some(input)) = (op, input) else {
                eprintln!("usage: luci2ota-forge call --op OP --input JSON");
                std::process::exit(2);
            };
            let input: serde_json::Value = match serde_json::from_str(&input) {
                Ok(v) => v,
                Err(e) => {
                    eprintln!("call: --input is not JSON: {e}");
                    std::process::exit(2);
                }
            };
            let resp = luci2ota_forge::command::dispatch(&op, &input);
            println!("{}", serde_json::to_string(&resp).unwrap());
            if resp["ok"] != serde_json::json!(true) {
                std::process::exit(1);
            }
        }
        Some("serve") => {
            let stdin = std::io::stdin();
            let mut out = std::io::stdout().lock();
            for line in stdin.lock().lines() {
                let Ok(line) = line else { break };
                if line.trim().is_empty() {
                    continue;
                }
                let resp = luci2ota_forge::command::dispatch_line(&line);
                let _ = writeln!(out, "{}", serde_json::to_string(&resp).unwrap());
                let _ = out.flush();
            }
        }
        _ => {
            eprintln!("usage: luci2ota-forge call --op OP --input JSON | serve");
            std::process::exit(2);
        }
    }
}
