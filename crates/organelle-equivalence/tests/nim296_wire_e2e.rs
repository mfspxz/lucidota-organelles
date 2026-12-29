//! nim296 row 10 wire/production-E2E (night lane L): the production
//! `equivalence-check` binary as a real child process — full
//! scenario suite across native/unix/MCP/REST adapters, exit 0 only
//! when every transport agrees. Run twice in fresh workdirs: the
//! verdict and assertion count are stable (comparator is live, not
//! a cached green), and a workdir under a non-writable parent is a
//! named refusal, never a silent pass.
use std::path::PathBuf;
use std::process::Command;

fn run_check(workdir: &PathBuf) -> (bool, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_equivalence-check"))
        .arg(workdir)
        .env_remove("MODEL_API_URL")
        .output()
        .expect("run equivalence-check");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    (out.status.success(), format!("{stdout}{stderr}"))
}

fn assertions(report: &str) -> usize {
    // "equivalence-check: GREEN (N assertions)"
    let start = report.find("GREEN (").expect("GREEN line") + "GREEN (".len();
    let end = report[start..].find(' ').unwrap() + start;
    report[start..end].parse().expect("assertion count")
}

#[test]
fn row10_equivalence_check_binary_green_twice_refusal_named() {
    let base = std::env::temp_dir().join(format!("eq-wire-l-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();

    let (ok1, report1) = run_check(&base.join("run1"));
    assert!(ok1, "{report1}");
    assert!(report1.contains("VERDICT: GREEN"), "{report1}");
    assert!(report1.contains("equivalence-check: GREEN"), "{report1}");
    // All four transports named in the summary.
    for transport in ["native", "unix", "mcp", "rest"] {
        assert!(
            report1.to_lowercase().contains(transport),
            "transport {transport} in summary: {report1}"
        );
    }
    let n1 = assertions(&report1);
    assert!(n1 > 0);

    // Second fresh run: same verdict, same assertion count.
    let (ok2, report2) = run_check(&base.join("run2"));
    assert!(ok2, "{report2}");
    assert_eq!(assertions(&report2), n1, "stable assertion count");

    // Refusal path: workdir whose parent is a regular file cannot
    // be created — named error, nonzero exit, no GREEN.
    let blocker = base.join("blocker-file");
    std::fs::write(&blocker, "not a dir").unwrap();
    let (ok3, report3) = run_check(&blocker.join("sub"));
    assert!(!ok3, "{report3}");
    assert!(!report3.contains("GREEN"), "{report3}");
    assert!(report3.contains("cannot create"), "{report3}");

    let _ = std::fs::remove_dir_all(&base);
}
