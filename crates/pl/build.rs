//! Build-time source identity: bake `git rev-parse HEAD` into the binary
//! so proof bundles report a real `git:<hash>` instead of "no-vcs".
//! Falls back to "unknown-no-git-head" when the tree has no HEAD yet
//! (e.g. before the first commit) — never faked.
fn main() {
    let hash = std::process::Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty() && s != "HEAD")
        .unwrap_or_else(|| "unknown-no-git-head".to_string());
    println!("cargo:rustc-env=GIT_HASH={}", hash);
}
