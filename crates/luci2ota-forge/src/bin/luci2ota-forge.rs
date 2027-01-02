//! Row 192 composition-root binary: `call --op OP --input JSON`
//! (argv) and `serve` (stdin JSONL) over command::dispatch.
use std::io::{BufRead, Read, Write};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("call") => {
            let mut op = None;
            let mut input = None;
            let mut i = 2;
            while i + 1 < args.len() {
                // Wave93: duplicate flags were silently last-wins.
                match args[i].as_str() {
                    "--op" if op.is_none() => op = Some(args[i + 1].clone()),
                    "--input" if input.is_none() => input = Some(args[i + 1].clone()),
                    other => {
                        eprintln!(
                            "call: unknown or duplicate argument {}",
                            luci2ota_forge::command::bounded_echo(other)
                        );
                        std::process::exit(2);
                    }
                }
                i += 2;
            }
            if i != args.len() {
                eprintln!("usage: luci2ota-forge call --op OP --input JSON");
                std::process::exit(2);
            }
            let (Some(op), Some(input)) = (op, input) else {
                eprintln!("usage: luci2ota-forge call --op OP --input JSON");
                std::process::exit(2);
            };
            // Wave165: duplicate keys rejected, as on serve.
            let input: serde_json::Value = match luci2ota_forge::command::parse_strict_json(&input)
            {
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
            let mut reader = stdin.lock();
            let mut out = std::io::stdout().lock();
            // Wave93: serve lines were read unbounded.
            const MAX_LINE: u64 = 16 * 1024 * 1024;
            loop {
                let mut buf = Vec::new();
                let read = reader
                    .by_ref()
                    .take(MAX_LINE + 1)
                    .read_until(b'\n', &mut buf);
                match read {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {}
                }
                if buf.len() as u64 > MAX_LINE && !buf.ends_with(b"\n") {
                    // Drain the rest of the oversized line.
                    loop {
                        let mut chunk = Vec::new();
                        match reader
                            .by_ref()
                            .take(64 * 1024)
                            .read_until(b'\n', &mut chunk)
                        {
                            Ok(0) | Err(_) => break,
                            Ok(_) if chunk.ends_with(b"\n") => break,
                            Ok(_) => {}
                        }
                    }
                    let resp = serde_json::json!({"ok": false, "verdict": "Rejected",
                        "error": "request line too large"});
                    let _ = writeln!(out, "{}", serde_json::to_string(&resp).unwrap());
                    let _ = out.flush();
                    continue;
                }
                let line = String::from_utf8_lossy(&buf);
                if line.trim().is_empty() {
                    continue;
                }
                let resp = luci2ota_forge::command::dispatch_line(line.trim_end());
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
