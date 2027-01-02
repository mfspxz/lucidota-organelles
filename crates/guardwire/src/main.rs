//! guardwire CLI — run a scenario file through the wire, or cold-verify a
//! persisted run against its anchor.
//!   guardwire <scenario.json> [--host host.json] [--out report.json] [--root sandbox-dir]
//!   guardwire verify <sandbox-dir> <expected-head> <expected-count>
//! Exit 0 iff the verdict is COMPLETED (or the verification passes).
//! Prints a human summary, then the full report.
//!
//! Without `--host`, the run uses the fixture host stand-in
//! (`run_scenario`): the scenario file is the host's own test data. With
//! `--host`, the host policy comes from the host file —
//! `{"completion": <json-logic>, "contracts": [[queue, kind], ...],
//!   "authorization": <json-logic>}` — and the scenario is a pure work
//! request (`run_scenario_with_host`): a scenario carrying its own
//! completion predicate is refused at admission.
use std::io::Read;
use std::process::ExitCode;

/// Wave157 (CLI): duplicate object keys were silently last-wins in
/// serde_json::Value parsing; reject them at any depth.
struct StrictValue(serde_json::Value);
impl<'de> serde::Deserialize<'de> for StrictValue {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        struct V;
        impl<'de> serde::de::Visitor<'de> for V {
            type Value = StrictValue;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("any JSON value without duplicate object keys")
            }
            fn visit_bool<E: serde::de::Error>(self, v: bool) -> Result<StrictValue, E> {
                Ok(StrictValue(serde_json::Value::Bool(v)))
            }
            fn visit_i64<E: serde::de::Error>(self, v: i64) -> Result<StrictValue, E> {
                Ok(StrictValue(serde_json::json!(v)))
            }
            fn visit_u64<E: serde::de::Error>(self, v: u64) -> Result<StrictValue, E> {
                Ok(StrictValue(serde_json::json!(v)))
            }
            fn visit_f64<E: serde::de::Error>(self, v: f64) -> Result<StrictValue, E> {
                serde_json::Number::from_f64(v)
                    .map(|n| StrictValue(serde_json::Value::Number(n)))
                    .ok_or_else(|| E::custom("non-finite number"))
            }
            fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<StrictValue, E> {
                Ok(StrictValue(serde_json::Value::String(v.to_string())))
            }
            fn visit_string<E: serde::de::Error>(self, v: String) -> Result<StrictValue, E> {
                Ok(StrictValue(serde_json::Value::String(v)))
            }
            fn visit_unit<E: serde::de::Error>(self) -> Result<StrictValue, E> {
                Ok(StrictValue(serde_json::Value::Null))
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> Result<StrictValue, A::Error> {
                let mut out = Vec::new();
                while let Some(StrictValue(v)) = seq.next_element()? {
                    out.push(v);
                }
                Ok(StrictValue(serde_json::Value::Array(out)))
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> Result<StrictValue, A::Error> {
                let mut out = serde_json::Map::new();
                while let Some((k, StrictValue(v))) = map.next_entry::<String, StrictValue>()? {
                    if out.insert(k, v).is_some() {
                        return Err(serde::de::Error::custom("duplicate JSON object key"));
                    }
                }
                Ok(StrictValue(serde_json::Value::Object(out)))
            }
        }
        deserializer.deserialize_any(V)
    }
}

const USAGE: &str =
    "usage: guardwire <scenario.json> [--host host.json] [--out report.json] [--root sandbox-dir]";

fn read_capped(path: &str) -> Result<String, String> {
    // Wave157: scenario/host files were read unbounded.
    let mut s = String::new();
    std::fs::File::open(path)
        .map_err(|e| e.to_string())?
        .take(16 * 1024 * 1024 + 1)
        .read_to_string(&mut s)
        .map_err(|e| e.to_string())?;
    if s.len() > 16 * 1024 * 1024 {
        return Err("file exceeds 16MiB cap".to_string());
    }
    Ok(s)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(|s| s.as_str()) == Some("verify") {
        // Wave157: extra verify args were ignored.
        if args.len() != 5 {
            eprintln!("usage: guardwire verify <sandbox-dir> <expected-head> <expected-count>");
            return ExitCode::from(64);
        }
        let (root, head, count) = match (
            args.get(2),
            args.get(3),
            args.get(4).and_then(|c| c.parse::<usize>().ok()),
        ) {
            (Some(r), Some(h), Some(c)) => (r.clone(), h.clone(), c),
            _ => {
                eprintln!("usage: guardwire verify <sandbox-dir> <expected-head> <expected-count>");
                return ExitCode::from(64);
            }
        };
        return match guardwire::verify_persisted_run(std::path::Path::new(&root), &head, count) {
            Ok(n) => {
                println!("verified: {n} receipts · head {head} · count {count}");
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("verification failed: {e}");
                ExitCode::from(2)
            }
        };
    }
    // Wave157: strict arg parsing — unknown flags were ignored and
    // --host/--out/--root without a value silently fell back to
    // defaults (the fixture host, stdout, ./guardwire-sandbox).
    let mut path: Option<String> = None;
    let mut host_path: Option<String> = None;
    let mut out_path: Option<String> = None;
    let mut root = "guardwire-sandbox".to_string();
    let mut seen_root = false;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            flag @ ("--host" | "--out" | "--root") => {
                let Some(value) = args.get(i + 1).filter(|v| !v.starts_with("--")) else {
                    eprintln!("{USAGE}");
                    return ExitCode::from(64);
                };
                let slot = match flag {
                    "--host" => &mut host_path,
                    "--out" => &mut out_path,
                    _ => {
                        if seen_root {
                            eprintln!("{USAGE}");
                            return ExitCode::from(64);
                        }
                        seen_root = true;
                        root = value.clone();
                        i += 2;
                        continue;
                    }
                };
                if slot.is_some() {
                    eprintln!("{USAGE}");
                    return ExitCode::from(64);
                }
                *slot = Some(value.clone());
                i += 2;
            }
            other if !other.starts_with('-') && path.is_none() => {
                path = Some(other.to_string());
                i += 1;
            }
            _ => {
                eprintln!("{USAGE}");
                return ExitCode::from(64);
            }
        }
    }
    let Some(path) = path else {
        eprintln!("{USAGE}");
        return ExitCode::from(64);
    };
    let text = match read_capped(&path) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("cannot read {path}: {e}");
            return ExitCode::from(66);
        }
    };
    let sc: serde_json::Value =
        match serde_json::from_str::<StrictValue>(&text).map(|StrictValue(v)| v) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("bad scenario JSON: {e}");
                return ExitCode::from(65);
            }
        };
    let host = match &host_path {
        Some(hp) => {
            let htext = match read_capped(hp) {
                Ok(t) => t,
                Err(e) => {
                    eprintln!("cannot read host file {hp}: {e}");
                    return ExitCode::from(66);
                }
            };
            let hv: serde_json::Value =
                match serde_json::from_str::<StrictValue>(&htext).map(|StrictValue(v)| v) {
                    Ok(v) => v,
                    Err(e) => {
                        eprintln!("bad host JSON: {e}");
                        return ExitCode::from(65);
                    }
                };
            // Wave157: malformed contract entries were silently
            // dropped by filter_map; unknown host fields ignored.
            let Some(hobj) = hv.as_object() else {
                eprintln!("bad host JSON: host must be an object");
                return ExitCode::from(65);
            };
            if hobj
                .keys()
                .any(|k| !matches!(k.as_str(), "completion" | "contracts" | "authorization"))
            {
                eprintln!("bad host JSON: unknown host field");
                return ExitCode::from(65);
            }
            let mut contracts: Vec<(String, String)> = Vec::new();
            if let Some(raw) = hv.get("contracts") {
                let Some(entries) = raw.as_array() else {
                    eprintln!("bad host JSON: contracts must be an array");
                    return ExitCode::from(65);
                };
                for entry in entries {
                    let pair = entry.as_array().filter(|p| p.len() == 2);
                    match pair.and_then(|p| Some((p[0].as_str()?, p[1].as_str()?))) {
                        Some((q, k)) => contracts.push((q.to_string(), k.to_string())),
                        None => {
                            eprintln!("bad host JSON: each contract must be [queue, kind] strings");
                            return ExitCode::from(65);
                        }
                    }
                }
            }
            Some(guardwire::WireHost {
                completion: hv.get("completion").filter(|v| !v.is_null()).cloned(),
                contracts,
                authorization: hv.get("authorization").filter(|v| !v.is_null()).cloned(),
            })
        }
        None => None,
    };
    let report = match &host {
        Some(h) => guardwire::run_scenario_with_host(&sc, std::path::Path::new(&root), h),
        None => guardwire::run_scenario(&sc, std::path::Path::new(&root)),
    };
    println!("── guardwire · {} ─────────────────────────────", path);
    for s in report["steps"].as_array().unwrap() {
        println!(
            "  {} {:<10} {}",
            if s["ok"].as_bool().unwrap_or(false) {
                "✓"
            } else {
                "✗"
            },
            s["step"].as_str().unwrap_or(""),
            s["detail"].as_str().unwrap_or("")
        );
    }
    println!(
        "  verdict: {} · llm_calls: {} · head: {}…",
        report["verdict"].as_str().unwrap_or("?"),
        report["llm_calls"],
        &report["head_hash"].as_str().unwrap_or("")
            [..12.min(report["head_hash"].as_str().unwrap_or("").len())]
    );
    if let Some(out) = &out_path {
        if let Err(e) = std::fs::write(out, serde_json::to_string_pretty(&report).unwrap()) {
            eprintln!("cannot write report to {out}: {e}");
            return ExitCode::from(74);
        }
    } else {
        println!("{}", serde_json::to_string_pretty(&report).unwrap());
    }
    if report["verdict"] == "COMPLETED" {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(2)
    }
}
