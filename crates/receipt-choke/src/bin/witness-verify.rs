//! witness-verify: the independent verifier as a separate CLI
//! process — the production invocation of receipt-choke's
//! `witness_verify` / `witness_verify_pinned`.
//!
//! It shares no state with any `ChokePoint`: it takes only the
//! exported redacted chain file and the registry file (plus an
//! optional independently pinned entry count and/or head hash,
//! without which a truncated/extended chain is indistinguishable
//! from a genuine prefix), and lets the library recompute every
//! hash, chain link, seq, and epistemic gate.  This bin contains
//! NO conclusion logic of its own: argument/file handling and
//! exit-code mapping only.
//!
//! Usage:
//!   witness-verify <chain-file> <registry-file>
//!                  [--expect-count N] [--expect-head HEX64]
//!   (--pinned-count / --pinned-head are accepted spellings;
//!    `--flag=value` works too.)
//!
//! Exit codes (ternary, never collapsed):
//!   0  PROVEN   — the library verified the chain (and pins).
//!   1  FAIL     — the library rejected the chain/pins.
//!   2  UNKNOWN  — a named input is missing or unusable (absent
//!                 argument, unreadable file, malformed pin
//!                 value, unknown flag): no verdict was reached.

use receipt_choke::{unhex, witness_verify, witness_verify_pinned};

/// Wave93: argument echoes were unbounded; pins accepted
/// non-canonical spellings (+1, 01, uppercase hex) that the
/// chain/registry formats themselves refuse.
fn bounded_echo(s: &str) -> String {
    let mut out: String = s
        .chars()
        .take(64)
        .map(|c| {
            // Wave128: extended invisible set, as the library.
            if c.is_control()
                || matches!(c,
                    '\u{00ad}' | '\u{034f}' | '\u{061c}' | '\u{115f}' | '\u{1160}'
                    | '\u{17b4}' | '\u{17b5}' | '\u{180e}'
                    | '\u{200b}'..='\u{200f}' | '\u{2028}' | '\u{2029}'
                    | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}'
                    | '\u{2800}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}'
                    | '\u{feff}' | '\u{ffa0}' | '\u{e0001}'
                    | '\u{e0020}'..='\u{e007f}' | '\u{e0100}'..='\u{e01ef}')
            {
                '?'
            } else {
                c
            }
        })
        .collect();
    if s.chars().count() > 64 {
        out.push('…');
    }
    out
}

fn canonical_count(s: &str) -> Option<u64> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) || (s.len() > 1 && s.starts_with('0'))
    {
        return None;
    }
    s.parse().ok()
}

fn canonical_head(s: &str) -> Option<[u8; 32]> {
    if s.len() != 64
        || !s
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return None;
    }
    unhex(s)
}

const USAGE: &str = "usage: witness-verify <chain-file> <registry-file> \
                     [--expect-count N] [--expect-head HEX64]";

/// Parsed command line: the two input files plus optional pins.
struct Args {
    chain_path: String,
    registry_path: String,
    expect_count: Option<u64>,
    expect_head: Option<[u8; 32]>,
}

/// Parse args, or name the missing/unusable input (exit 2).
fn parse_args(args: &[String]) -> Result<Args, String> {
    let mut positional: Vec<&str> = Vec::new();
    let mut expect_count: Option<u64> = None;
    let mut expect_head: Option<[u8; 32]> = None;
    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        // Split `--flag=value`; bare `--flag` takes the next arg.
        let (flag, inline_value) = match arg.split_once('=') {
            Some((f, v)) if f.starts_with("--") => (f, Some(v.to_string())),
            _ => (arg, None),
        };
        match flag {
            "--expect-count" | "--pinned-count" | "--expect-head" | "--pinned-head" => {
                let value = match inline_value {
                    Some(v) => v,
                    None => {
                        i += 1;
                        args.get(i)
                            .cloned()
                            .ok_or_else(|| format!("missing value for {flag}\n{USAGE}"))?
                    }
                };
                if flag.ends_with("-count") {
                    if expect_count.is_some() {
                        return Err(format!("duplicate {flag}\n{USAGE}"));
                    }
                    expect_count = Some(canonical_count(&value).ok_or_else(|| {
                        format!(
                            "unusable {flag} value {:?}: not a canonical count\n{USAGE}",
                            bounded_echo(&value)
                        )
                    })?);
                } else {
                    if expect_head.is_some() {
                        return Err(format!("duplicate {flag}\n{USAGE}"));
                    }
                    expect_head = Some(canonical_head(&value).ok_or_else(|| {
                        format!(
                            "unusable {flag} value {:?}: not a lowercase 64-hex-digit hash\n{USAGE}",
                            bounded_echo(&value)
                        )
                    })?);
                }
            }
            _ if flag.starts_with('-') => {
                return Err(format!("unknown flag {}\n{USAGE}", bounded_echo(flag)));
            }
            _ => positional.push(arg),
        }
        i += 1;
    }
    let (chain_path, registry_path) = match positional.as_slice() {
        [] => return Err(format!("missing input: chain file\n{USAGE}")),
        [_] => return Err(format!("missing input: registry file\n{USAGE}")),
        [chain, registry] => (chain.to_string(), registry.to_string()),
        [_, _, extra, ..] => {
            return Err(format!(
                "unexpected extra input {:?}\n{USAGE}",
                bounded_echo(extra)
            ));
        }
    };
    Ok(Args {
        chain_path,
        registry_path,
        expect_count,
        expect_head,
    })
}

/// Read one named input file; any failure is UNKNOWN (exit 2)
/// naming the input, never a verdict on the chain.
fn read_input(kind: &str, path: &str) -> Result<String, String> {
    // Wave93: input files were read unbounded before the
    // library caps could apply.
    use std::io::Read;
    let cap: u64 = if kind == "chain" {
        256 * 1024 * 1024
    } else {
        16 * 1024 * 1024
    };
    let mut buf = String::new();
    let read = std::fs::File::open(path).and_then(|f| f.take(cap + 1).read_to_string(&mut buf));
    match read {
        Ok(_) if buf.len() as u64 > cap => Err(format!(
            "UNKNOWN: {kind} file {:?} exceeds {cap} bytes",
            bounded_echo(path)
        )),
        Ok(_) => Ok(buf),
        Err(e) => Err(format!(
            "UNKNOWN: cannot read {kind} file {:?}: {e}",
            bounded_echo(path)
        )),
    }
}

/// Run the verifier: returns (exit code, one-line verdict).
/// All verification is the library's; this only routes inputs
/// to `witness_verify` / `witness_verify_pinned` and maps the
/// outcome onto 0 proven / 1 fail / 2 unknown-missing-input.
fn run(args: &[String]) -> (i32, String) {
    let parsed = match parse_args(args) {
        Ok(p) => p,
        Err(named) => return (2, format!("UNKNOWN: {named}")),
    };
    let chain_text = match read_input("chain", &parsed.chain_path) {
        Ok(t) => t,
        Err(named) => return (2, named),
    };
    let registry_text = match read_input("registry", &parsed.registry_path) {
        Ok(t) => t,
        Err(named) => return (2, named),
    };
    let verdict = match (parsed.expect_count, parsed.expect_head) {
        (None, None) => witness_verify(&chain_text, &registry_text),
        (Some(count), head) => witness_verify_pinned(&chain_text, &registry_text, count, head),
        (None, Some(head)) => {
            // Head pin without a count pin: the pinned entry
            // point takes both, so feed it the chain's own
            // non-empty line count.  That count pin is then
            // tautological (a verified chain has exactly one
            // entry per non-empty line, and an unverified one
            // fails inside the library before pins are judged);
            // the head pin is the real check.  No verdict logic
            // lives here.
            let lines = chain_text.lines().filter(|l| !l.trim().is_empty()).count() as u64;
            witness_verify_pinned(&chain_text, &registry_text, lines, Some(head))
        }
    };
    match verdict {
        Ok(n) => {
            let pins = match (parsed.expect_count, parsed.expect_head) {
                (Some(_), Some(_)) => " (count+head pinned)",
                (Some(_), None) => " (count pinned)",
                (None, Some(_)) => " (head pinned)",
                (None, None) => " (unpinned: prefix integrity only)",
            };
            (0, format!("PROVEN: {n} entries verified{pins}"))
        }
        Err(e) => (1, format!("FAIL: {e}")),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (code, verdict) = run(&args);
    if code == 0 {
        println!("{verdict}");
    } else {
        eprintln!("{verdict}");
    }
    std::process::exit(code);
}

#[cfg(test)]
mod tests {
    use super::*;
    use receipt_choke::{ChokePoint, Ingest, Outcome, Registry, hex, sha256};

    fn registry_text() -> String {
        format!("1|0|{}\n", hex(&sha256(b"world-v1")))
    }

    /// A genuine 2-entry chain + its head, built through the
    /// choke point exactly as production export produces it.
    fn chain_and_head() -> (String, String) {
        let mut c = ChokePoint::new(Registry::parse(&registry_text()).unwrap());
        for payload in ["exhibit A", "exhibit B"] {
            let outcome = c.ingest(Ingest {
                epoch: 1,
                profile: 1,
                evidence: ontology_core::EvidenceClass::ExhibitAnchor,
                state: ontology_core::EpistemicState::Established,
                payload: payload.as_bytes().to_vec(),
                claimed_prev: c.head(),
            });
            assert!(matches!(outcome, Outcome::Appended(_)));
        }
        (c.export_redacted(), hex(&c.head()))
    }

    /// Write chain/registry fixtures to a per-test temp dir and
    /// return (dir, chain path, registry path).
    fn fixtures(name: &str, chain: &str, registry: &str) -> (std::path::PathBuf, String, String) {
        let dir =
            std::env::temp_dir().join(format!("witness-verify-test-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let chain_path = dir.join("chain.txt");
        let registry_path = dir.join("registry.txt");
        std::fs::write(&chain_path, chain).unwrap();
        std::fs::write(&registry_path, registry).unwrap();
        (
            dir,
            chain_path.to_string_lossy().into_owned(),
            registry_path.to_string_lossy().into_owned(),
        )
    }

    fn argv(parts: &[&str]) -> Vec<String> {
        parts.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn proven_unpinned_and_pinned() {
        let (chain, head) = chain_and_head();
        let (dir, chain_path, registry_path) = fixtures("proven", &chain, &registry_text());
        let (code, msg) = run(&argv(&[&chain_path, &registry_path]));
        assert_eq!(code, 0, "{msg}");
        assert!(msg.starts_with("PROVEN: 2 entries"), "{msg}");
        let (code, msg) = run(&argv(&[
            &chain_path,
            &registry_path,
            "--expect-count",
            "2",
            "--expect-head",
            &head,
        ]));
        assert_eq!(code, 0, "{msg}");
        // Head-only and count-only pins, `--flag=value` spelling.
        let head_flag = format!("--pinned-head={head}");
        let (code, msg) = run(&argv(&[&chain_path, &registry_path, &head_flag]));
        assert_eq!(code, 0, "{msg}");
        let (code, msg) = run(&argv(&[&chain_path, &registry_path, "--pinned-count=2"]));
        assert_eq!(code, 0, "{msg}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn tamper_and_pin_mismatch_fail() {
        let (chain, _head) = chain_and_head();
        let tampered = chain.replacen("state=established", "state=proven", 1);
        let (dir, chain_path, registry_path) = fixtures("tamper", &tampered, &registry_text());
        let (code, msg) = run(&argv(&[&chain_path, &registry_path]));
        assert_eq!(code, 1, "{msg}");
        assert!(msg.starts_with("FAIL:"), "{msg}");
        let _ = std::fs::remove_dir_all(&dir);

        // Genuine chain, wrong pins: truncation/extension and
        // head substitution are failures, not unknowns.
        let (dir, chain_path, registry_path) = fixtures("pins", &chain, &registry_text());
        let (code, msg) = run(&argv(&[&chain_path, &registry_path, "--expect-count", "3"]));
        assert_eq!(code, 1, "{msg}");
        let wrong_head = hex(&sha256(b"not the head"));
        let (code, msg) = run(&argv(&[
            &chain_path,
            &registry_path,
            "--expect-head",
            &wrong_head,
        ]));
        assert_eq!(code, 1, "{msg}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_inputs_are_unknown_and_named() {
        // No args at all.
        let (code, msg) = run(&[]);
        assert_eq!(code, 2, "{msg}");
        assert!(msg.contains("chain file"), "{msg}");
        // One positional only.
        let (code, msg) = run(&argv(&["chain.txt"]));
        assert_eq!(code, 2, "{msg}");
        assert!(msg.contains("registry file"), "{msg}");
        // Unreadable chain file, named.
        let (code, msg) = run(&argv(&["/nonexistent/chain.txt", "/nonexistent/reg.txt"]));
        assert_eq!(code, 2, "{msg}");
        assert!(
            msg.contains("chain") && msg.contains("/nonexistent/chain.txt"),
            "{msg}"
        );
        // Readable chain, unreadable registry, named.
        let (chain, _head) = chain_and_head();
        let (dir, chain_path, _registry_path) = fixtures("missing-reg", &chain, &registry_text());
        let (code, msg) = run(&argv(&[&chain_path, "/nonexistent/reg.txt"]));
        assert_eq!(code, 2, "{msg}");
        assert!(
            msg.contains("registry") && msg.contains("/nonexistent/reg.txt"),
            "{msg}"
        );
        // Malformed pin values and unknown flags: unknown, named.
        let (code, msg) = run(&argv(&[&chain_path, "reg.txt", "--expect-count", "two"]));
        assert_eq!(code, 2, "{msg}");
        assert!(msg.contains("--expect-count"), "{msg}");
        let (code, msg) = run(&argv(&[&chain_path, "reg.txt", "--expect-head", "zz"]));
        assert_eq!(code, 2, "{msg}");
        assert!(msg.contains("--expect-head"), "{msg}");
        let (code, msg) = run(&argv(&[&chain_path, "reg.txt", "--bogus"]));
        assert_eq!(code, 2, "{msg}");
        assert!(msg.contains("--bogus"), "{msg}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
