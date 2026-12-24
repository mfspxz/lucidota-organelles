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
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(|s| s.as_str()) == Some("verify") {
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
    let path = match args.get(1) {
        Some(p) => p.clone(),
        None => {
            eprintln!("usage: guardwire <scenario.json> [--host host.json] [--out report.json]");
            return ExitCode::from(64);
        }
    };
    let text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("cannot read {path}: {e}");
            return ExitCode::from(66);
        }
    };
    let sc: serde_json::Value = match serde_json::from_str(&text) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("bad scenario JSON: {e}");
            return ExitCode::from(65);
        }
    };
    let root = args
        .iter()
        .position(|a| a == "--root")
        .and_then(|i| args.get(i + 1).cloned())
        .unwrap_or_else(|| "guardwire-sandbox".to_string());
    let host = match args
        .iter()
        .position(|a| a == "--host")
        .and_then(|i| args.get(i + 1))
    {
        Some(hp) => {
            let htext = match std::fs::read_to_string(hp) {
                Ok(t) => t,
                Err(e) => {
                    eprintln!("cannot read host file {hp}: {e}");
                    return ExitCode::from(66);
                }
            };
            let hv: serde_json::Value = match serde_json::from_str(&htext) {
                Ok(v) => v,
                Err(e) => {
                    eprintln!("bad host JSON: {e}");
                    return ExitCode::from(65);
                }
            };
            let contracts = hv
                .get("contracts")
                .and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|p| {
                            let pair = p.as_array()?;
                            Some((
                                pair.first()?.as_str()?.to_string(),
                                pair.get(1)?.as_str()?.to_string(),
                            ))
                        })
                        .collect()
                })
                .unwrap_or_default();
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
    if let Some(i) = args.iter().position(|a| a == "--out") {
        if let Some(out) = args.get(i + 1) {
            if let Err(e) = std::fs::write(out, serde_json::to_string_pretty(&report).unwrap()) {
                eprintln!("cannot write report to {out}: {e}");
                return ExitCode::from(74);
            }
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
