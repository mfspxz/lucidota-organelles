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
    // Wave164: strict envelope — missing/null/mistyped op/input
    // distinct, unknown top-level fields rejected (no defaults).
    fn shape(v: &serde_json::Value) -> &'static str {
        match v {
            serde_json::Value::Null => "null",
            serde_json::Value::Bool(_) => "boolean",
            serde_json::Value::Number(_) => "number",
            serde_json::Value::String(_) => "string",
            serde_json::Value::Array(_) => "array",
            serde_json::Value::Object(_) => "object",
        }
    }
    let envelope = (|| -> Result<(&str, &serde_json::Value), String> {
        let obj = v
            .as_object()
            .ok_or_else(|| format!("mistyped envelope: want object, got {}", shape(&v)))?;
        for (k, val) in obj.iter() {
            if !["op", "input"].contains(&k.as_str()) {
                return Err(format!("unknown field {k} ({})", shape(val)));
            }
        }
        let op = match obj.get("op") {
            None => return Err("missing field op".to_string()),
            Some(x) => x
                .as_str()
                .ok_or_else(|| format!("mistyped field op: want string, got {}", shape(x)))?,
        };
        let input = match obj.get("input") {
            None => return Err("missing field input".to_string()),
            Some(x) if x.is_null() => return Err("mistyped field input: got null".to_string()),
            Some(x) => x,
        };
        Ok((op, input))
    })();
    let (op, input) = match envelope {
        Ok(pair) => pair,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(2);
        }
    };
    match ref_subsequence_mining::handle_op(op, input) {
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
