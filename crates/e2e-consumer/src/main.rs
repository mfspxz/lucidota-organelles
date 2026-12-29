//! e2e-consumer CLI: mint | append | verify | turns | anchor | chain.
//! Custody gates around mint + anchor signing: see lib docs and
//! ANCHOR-SIGNING.md. Keys AND grant tokens never via argv
//! (file/env only), never generated/stored/logged here.
//! Verify honesty: PROVEN only with a MAC-verified signed anchor
//! AND a receipt in the anchored prefix (seq <= anchor.seq);
//! unsigned/no anchor, or a post-anchor receipt, prints
//! CHAIN-CONSISTENT (anyone can append forged records after the
//! anchored head).

use e2e_consumer::chain::{run_chain, ChainOptions};
use e2e_consumer::{
    anchor_from_log, append, argv_carries_grant, load_anchor_key, load_grant, load_grant_key,
    load_verified_chain, mint, sign_anchor, verify_claim, verify_claim_proven, Claim, SignedAnchor,
    VerifyLevel,
};
use organelle_host::{CallVerdict, ReceiptAnchor};
use std::path::PathBuf;
use std::process::ExitCode;

fn flag(args: &[String], name: &str) -> Option<String> {
    args.windows(2).find(|w| w[0] == name).map(|w| w[1].clone())
}

fn usage() -> ExitCode {
    eprintln!(
        "usage:\n  e2e-consumer mint --caller <id> [--codon la] --caps ledger.write[,..] \
         [--ttl 300] [--multi-use] [--key-file <600-file>]\n  \
         e2e-consumer append --base http://127.0.0.1:<port> [--grant-file <600-file>] \
         --caller <id> --ledger <path> --entry '<json>' [--idempotency-key <k>] \
         (grant via --grant-file or ORGANELLE_GRANT env, NEVER argv)\n  \
         e2e-consumer verify --receipt-log <orl1> --receipt-id <id> \
         [--caller <id>] [--codon la] [--op append] [--verdict ok|denied|rejected|failed] \
         [--cap ledger.write] [--ledger <jsonl> --entry-hash <hex> \
         [--idempotency-key <k>]] [--anchor <file>] [--anchor-key-file <600-file>] \
         (PROVEN only with signed anchor + key + receipt seq <= anchor.seq; \
         post-anchor/unsigned/none = CHAIN-CONSISTENT)\n  \
         e2e-consumer turns --receipt-log <orl1> --receipt-id <id> (chat metadata only, CHAIN-CONSISTENT)\n  \
         e2e-consumer anchor --receipt-log <orl1> --out <file> \
         [--anchor-key-file <600-file>] [--key-id <id>] (unsigned without key: NOT proven-capable)\n  \
         e2e-consumer chain --spec <chain.json> --out <record.json> \
         (--base http://127.0.0.1:<port> | --socket <unix.sock>) \
         [--manifests <organelles.json>] [--receipt-log <orl1>] \
         [--caller <id>] [--ttl 300] [--key-file <600-file>] \
         (preflight vs discovery, per-step scoped single-use grants, \
         fail-closed sequencing, chain record binds payloads+receipt ids)"
    );
    ExitCode::from(2)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first().map(|s| s.as_str()) else {
        return usage();
    };
    match cmd {
        "mint" => {
            let (Some(caller), Some(caps)) = (flag(&args, "--caller"), flag(&args, "--caps"))
            else {
                return usage();
            };
            let codon = flag(&args, "--codon").unwrap_or_else(|| "la".into());
            let ttl: u64 = flag(&args, "--ttl")
                .and_then(|v| v.parse().ok())
                .unwrap_or(300);
            let single_use = !args.iter().any(|a| a == "--multi-use");
            let key_file = flag(&args, "--key-file").map(PathBuf::from);
            match load_grant_key(key_file.as_deref()) {
                Ok(key) => {
                    let caps: Vec<String> = caps.split(',').map(|s| s.trim().to_string()).collect();
                    println!("{}", mint(key, &caller, &codon, caps, ttl, single_use));
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("mint refused: {e}");
                    ExitCode::FAILURE
                }
            }
        }
        "append" => {
            let (Some(base), Some(caller), Some(ledger), Some(entry)) = (
                flag(&args, "--base"),
                flag(&args, "--caller"),
                flag(&args, "--ledger"),
                flag(&args, "--entry"),
            ) else {
                return usage();
            };
            let entry: serde_json::Value = match serde_json::from_str(&entry) {
                Ok(v) => v,
                Err(e) => {
                    eprintln!("--entry is not JSON: {e}");
                    return ExitCode::from(2);
                }
            };
            if argv_carries_grant(&args) {
                eprintln!("refused: --grant on argv leaks via /proc/history; use --grant-file (600) or ORGANELLE_GRANT env");
                return ExitCode::from(2);
            }
            let grant = match load_grant(flag(&args, "--grant-file").map(PathBuf::from).as_deref())
            {
                Ok(g) => g,
                Err(e) => {
                    eprintln!("grant: {e}");
                    return ExitCode::FAILURE;
                }
            };
            match append(
                &base,
                grant.as_deref(),
                &caller,
                &ledger,
                entry,
                flag(&args, "--idempotency-key").as_deref(),
            ) {
                Ok((status, body)) => {
                    println!("{}", serde_json::to_string_pretty(&body).unwrap());
                    if status == 200 && body["ok"] == serde_json::json!(true) {
                        ExitCode::SUCCESS
                    } else {
                        eprintln!(
                            "append not Ok (HTTP {status}); denial/failure is receipted: {}",
                            body["receipt"].as_str().unwrap_or("<none>")
                        );
                        ExitCode::FAILURE
                    }
                }
                Err(e) => {
                    eprintln!("append failed: {e}");
                    ExitCode::FAILURE
                }
            }
        }
        "turns" => {
            let [_, first, a, second, b] = args.as_slice() else {
                return usage();
            };
            let (log, receipt_id) = match (first.as_str(), second.as_str()) {
                ("--receipt-log", "--receipt-id") => (a, b),
                ("--receipt-id", "--receipt-log") => (b, a),
                _ => return usage(),
            };
            if log.is_empty() || receipt_id.is_empty() {
                return usage();
            }
            // Verify the entire chain before emitting any metadata. Parser
            // errors can include untrusted log content, so keep them private.
            let Ok(chain) = load_verified_chain(std::path::Path::new(log)) else {
                eprintln!("turns: cannot read or verify receipt log");
                return ExitCode::FAILURE;
            };
            let Some(receipt) = chain.iter().find(|r| r.id == *receipt_id) else {
                eprintln!("turns: receipt not found");
                return ExitCode::FAILURE;
            };
            let Some(chat) = &receipt.chat else {
                eprintln!("turns: receipt has no chat metadata");
                return ExitCode::FAILURE;
            };
            let metadata = serde_json::json!({
                "verification": VerifyLevel::ChainConsistent.label(),
                "receipt_id": receipt.id,
                "caller": receipt.caller,
                "codon": receipt.codon,
                "verdict": receipt.verdict,
                "transport": receipt.transport,
                "chat": chat,
            });
            println!("{metadata}");
            ExitCode::SUCCESS
        }
        "verify" => {
            let (Some(log), Some(receipt_id)) =
                (flag(&args, "--receipt-log"), flag(&args, "--receipt-id"))
            else {
                return usage();
            };
            // Anchor may be signed (SignedAnchor JSON) or legacy unsigned.
            let mut signed_anchor: Option<SignedAnchor> = None;
            let anchor = match flag(&args, "--anchor") {
                Some(path) => {
                    let raw = match std::fs::read_to_string(&path) {
                        Ok(r) => r,
                        Err(e) => {
                            eprintln!("anchor: {e}");
                            return ExitCode::FAILURE;
                        }
                    };
                    if let Ok(sa) = serde_json::from_str::<SignedAnchor>(&raw) {
                        let a = sa.anchor.clone();
                        signed_anchor = Some(sa);
                        Some(a)
                    } else {
                        match ReceiptAnchor::load(std::path::Path::new(&path)) {
                            Ok(a) => {
                                eprintln!("WARNING: unsigned anchor: CHAIN-CONSISTENT at best, never PROVEN");
                                Some(a)
                            }
                            Err(e) => {
                                eprintln!("anchor: {e}");
                                return ExitCode::FAILURE;
                            }
                        }
                    }
                }
                None => {
                    eprintln!("WARNING: no --anchor: tail truncation UNDETECTABLE; CHAIN-CONSISTENT at best");
                    None
                }
            };
            let verdict = flag(&args, "--verdict").map(|v| match v.as_str() {
                "ok" => CallVerdict::Ok,
                "denied" => CallVerdict::Denied,
                "rejected" => CallVerdict::Rejected,
                _ => CallVerdict::Failed,
            });
            let ledger_path = flag(&args, "--ledger").map(PathBuf::from);
            let entry_hash = flag(&args, "--entry-hash");
            let idem = flag(&args, "--idempotency-key");
            // Build claim with owned strings kept alive in locals.
            let caller = flag(&args, "--caller");
            let codon = flag(&args, "--codon");
            let op = flag(&args, "--op");
            let cap = flag(&args, "--cap");
            let claim = Claim {
                receipt_id: &receipt_id,
                caller: caller.as_deref(),
                codon: codon.as_deref(),
                op: op.as_deref(),
                verdict,
                capability: cap.as_deref(),
                ledger: match (&ledger_path, &entry_hash) {
                    (Some(p), Some(h)) => Some((p.as_path(), h.as_str(), idem.as_deref())),
                    _ => None,
                },
                anchor: anchor.as_ref(),
            };
            let result = match &signed_anchor {
                Some(sa) => {
                    let key_file = flag(&args, "--anchor-key-file").map(PathBuf::from);
                    match load_anchor_key(key_file.as_deref()) {
                        Ok(key) => verify_claim_proven(std::path::Path::new(&log), &claim, sa, key),
                        Err(e) => Err(format!("signed anchor supplied but {e}")),
                    }
                }
                None => verify_claim(std::path::Path::new(&log), &claim)
                    .map(|r| (r, VerifyLevel::ChainConsistent)),
            };
            match result {
                Ok((r, level)) => {
                    println!(
                        "{} receipt {} seq {} verdict {:?} caller {} codon {} op {}",
                        level.label(),
                        r.id,
                        r.seq,
                        r.verdict,
                        r.caller,
                        r.codon,
                        r.op
                    );
                    if level == VerifyLevel::ChainConsistent {
                        match &signed_anchor {
                            // Signed anchor verified but receipt is
                            // past its head: the anchor attests the
                            // prefix only; re-anchor to prove it.
                            Some(sa) if r.seq > sa.anchor.seq => eprintln!(
                                "not PROVEN: receipt seq {} is post-anchor (anchor.seq {}); \
                                 signed anchor proves the prefix only — re-anchor at a \
                                 later head to prove this receipt (ANCHOR-SIGNING.md)",
                                r.seq, sa.anchor.seq
                            ),
                            _ => eprintln!(
                                "not PROVEN: needs signed anchor + anchor key (ANCHOR-SIGNING.md)"
                            ),
                        }
                    }
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    println!("DISPROVEN: {e}");
                    ExitCode::FAILURE
                }
            }
        }
        "anchor" => {
            let (Some(log), Some(out)) = (flag(&args, "--receipt-log"), flag(&args, "--out"))
            else {
                return usage();
            };
            match anchor_from_log(std::path::Path::new(&log)) {
                Ok(anchor) => {
                    let key_file = flag(&args, "--anchor-key-file").map(PathBuf::from);
                    let json = if key_file.is_some()
                        || std::env::var_os("ORGANELLE_ANCHOR_KEY").is_some()
                    {
                        match load_anchor_key(key_file.as_deref()) {
                            Ok(key) => serde_json::to_string_pretty(&sign_anchor(
                                anchor,
                                key,
                                flag(&args, "--key-id"),
                            ))
                            .unwrap(),
                            Err(e) => {
                                eprintln!("anchor signing refused: {e}");
                                return ExitCode::FAILURE;
                            }
                        }
                    } else {
                        eprintln!("WARNING: unsigned anchor: CHAIN-CONSISTENT only, never PROVEN; pass --anchor-key-file to sign");
                        serde_json::to_string_pretty(&anchor).unwrap()
                    };
                    if let Err(e) = std::fs::write(&out, &json) {
                        eprintln!("anchor write {out}: {e}");
                        return ExitCode::FAILURE;
                    }
                    println!("{json}");
                    eprintln!(
                        "publish {out} out-of-band (somewhere the host operator \
                         does not control) or it proves nothing"
                    );
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("anchor refused: {e}");
                    ExitCode::FAILURE
                }
            }
        }
        "chain" => {
            let (Some(spec_path), Some(out)) = (flag(&args, "--spec"), flag(&args, "--out")) else {
                return usage();
            };
            if argv_carries_grant(&args) {
                eprintln!("refused: --grant on argv leaks via /proc/history; chain mints its own scoped grants from --key-file/env");
                return ExitCode::from(2);
            }
            let spec: serde_json::Value = match std::fs::read_to_string(&spec_path)
                .map_err(|e| format!("spec {spec_path}: {e}"))
                .and_then(|raw| {
                    serde_json::from_str(&raw).map_err(|e| format!("spec is not JSON: {e}"))
                }) {
                Ok(v) => v,
                Err(e) => {
                    eprintln!("{e}");
                    return ExitCode::from(2);
                }
            };
            let key = match load_grant_key(flag(&args, "--key-file").map(PathBuf::from).as_deref())
            {
                Ok(k) => k,
                Err(e) => {
                    eprintln!("chain refused: {e}");
                    return ExitCode::FAILURE;
                }
            };
            let opts = ChainOptions {
                base: flag(&args, "--base"),
                socket: flag(&args, "--socket").map(PathBuf::from),
                manifests: flag(&args, "--manifests").map(PathBuf::from),
                receipt_log: flag(&args, "--receipt-log").map(PathBuf::from),
                caller: flag(&args, "--caller").unwrap_or_else(|| "e2e-consumer-chain".into()),
                ttl_secs: flag(&args, "--ttl")
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(300),
            };
            let record = run_chain(&spec, key, &opts);
            let json = serde_json::to_string_pretty(&record).unwrap();
            if let Err(e) = std::fs::write(&out, &json) {
                eprintln!("chain record write {out}: {e}");
                return ExitCode::FAILURE;
            }
            println!("{json}");
            if record["verdict"] == serde_json::json!("ok") {
                ExitCode::SUCCESS
            } else {
                eprintln!("chain verdict: {} (record: {out})", record["verdict"]);
                ExitCode::FAILURE
            }
        }
        _ => usage(),
    }
}
