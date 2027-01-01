use std::process::ExitCode;
fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut threshold = 16u32;
    let mut threshold_seen = false;
    let mut json = false;
    let mut paths = Vec::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--json" => json = true,
            // Wave114: missing/mistyped threshold silently defaulted
            // to 16 and unknown flags were treated as paths.
            // Wave142: duplicate --threshold silently last-won and
            // out-of-range values never/always failed (score caps 30).
            "--threshold" => {
                if threshold_seen {
                    eprintln!("duplicate --threshold");
                    return ExitCode::from(2);
                }
                threshold_seen = true;
                match it.next().and_then(|s| s.parse::<u32>().ok()) {
                    Some(n) if (1..=30).contains(&n) => threshold = n,
                    _ => {
                        eprintln!("usage: slop-scan [--json] [--threshold N] <file>... (threshold 1..=30)");
                        return ExitCode::from(2);
                    }
                }
            }
            "-h" | "--help" => {
                println!("slop-scan [--json] [--threshold N] <file>...  exit 1 if any score >= threshold");
                return ExitCode::SUCCESS;
            }
            "--" => paths.extend(it.by_ref().cloned()),
            p if p.starts_with('-') && p.len() > 1 => {
                eprintln!("unknown option: {p}");
                return ExitCode::from(2);
            }
            p => paths.push(p.to_string()),
        }
    }
    if paths.is_empty() {
        eprintln!("usage: slop-scan [--json] [--threshold N] <file>...");
        return ExitCode::from(2);
    }
    let mut worst = 0u32;
    for p in &paths {
        match std::fs::read_to_string(p) {
            Ok(text) => {
                let r = ref_slop_scan::scan(&text);
                worst = worst.max(r.score);
                if json {
                    println!(
                        "{{\"file\":\"{}\",\"report\":{}}}",
                        ref_slop_scan::esc(p),
                        r.to_json()
                    );
                } else {
                    println!("{p}: score {}/30 ({})", r.score, r.band());
                    for f in &r.findings {
                        println!(
                            "  {}:{} [{}] {} — {}",
                            p,
                            f.line,
                            f.severity.as_str(),
                            f.rule,
                            f.evidence
                        );
                    }
                }
            }
            Err(e) => {
                eprintln!("{p}: {e}");
                return ExitCode::from(2);
            }
        }
    }
    if worst >= threshold {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}
