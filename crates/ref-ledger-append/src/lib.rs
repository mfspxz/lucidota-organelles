//! org-020 — Reference organelle: ledger-append (codon `la`).
//!
//! Appends a canonical-JSON line to a JSONL ledger file. Write, requires
//! `ledger.write`. The write path is approved by the host against its
//! declared write roots (P1 lane 3): no roots configured = deny, `..`
//! traversal and symlink escapes denied, and the organelle writes to the
//! canonical path the host returns (never re-derived from raw input).
//!
//! E2E consumer spec F1/F3/F7: the line is `sync_all`'d (parent dir
//! synced on create) BEFORE Ok returns, so the durable receipt never
//! claims an append the ledger lost. An entry carrying a non-empty
//! string `idempotency_key` dedups against the existing ledger: a
//! retry returns the original `entry_hash` with `duplicate: true`
//! and appends no second line. Scan-and-append is atomic under a
//! per-path in-process lock (concurrent same-key callers get exactly
//! one line); cross-process writers to one ledger are out of scope
//! (single host owns the write root).

use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
use organelle_manifest::{
    Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
    MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
};
use serde_json::Value;
use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "ledger-append".to_string(),
        codon: "la".to_string(),
        version: "1.0.0".to_string(),
        description: "reference JSONL ledger-append organelle".to_string(),
        contracts: vec![Contract {
            op: "append".to_string(),
            description: "append entry as one canonical JSON line".to_string(),
            input_schema: serde_json::json!({
                "type": "object", "required": ["entry", "ledger_path"],
                "properties": {"ledger_path": {"type": "string", "minLength": 1}}
            }),
            mutation_class: Some(MutationClass::Write),
            required_capability: Some("ledger.write".to_string()),
        }],
        authority: Authority {
            mutation_class: MutationClass::Write,
            declared_valence: Valence::Candidate,
            required_capability: Some("ledger.write".to_string()),
            granted_capabilities: vec![],
        },
        transports: Transport::all().to_vec(),
        receipt_policy: ReceiptPolicy {
            content_addressed: true,
            algorithm: RECEIPT_ALGORITHM.to_string(),
            chain: true,
        },
    }
}

/// Per-path locks making idempotency scan-and-append atomic (F7).
fn path_lock(path: &Path) -> Arc<Mutex<()>> {
    static LOCKS: OnceLock<Mutex<HashMap<PathBuf, Arc<Mutex<()>>>>> = OnceLock::new();
    let map = LOCKS.get_or_init(|| Mutex::new(HashMap::new()));
    let mut guard = map.lock().unwrap();
    guard
        .entry(path.to_path_buf())
        .or_insert_with(|| Arc::new(Mutex::new(())))
        .clone()
}

/// Writer seam so the F1 sync-before-Ok order is unit-testable with a
/// recording double (kill -9 between append and return is not
/// observable from inside the process).
trait SyncWriter {
    fn write_line(&mut self, bytes: &[u8]) -> std::io::Result<()>;
    fn sync(&mut self) -> std::io::Result<()>;
}

impl SyncWriter for std::fs::File {
    fn write_line(&mut self, bytes: &[u8]) -> std::io::Result<()> {
        self.write_all(bytes)
    }
    fn sync(&mut self) -> std::io::Result<()> {
        self.sync_all()
    }
}

/// F1: write then sync; Ok only after the sync completes.
fn append_and_sync<W: SyncWriter>(w: &mut W, line: &str) -> std::io::Result<()> {
    w.write_line(line.as_bytes())?;
    w.sync()
}

fn sync_parent_dir(path: &Path) -> std::io::Result<()> {
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => {
            std::fs::File::open(parent)?.sync_all()
        }
        _ => Ok(()),
    }
}

/// F3: find an existing line whose entry carries `key`; returns its
/// entry_hash (sha256 of the canonical line incl. newline, matching
/// the append path). Unparseable lines are skipped for dedup but
/// never rewritten.
fn find_idempotent(path: &Path, key: &str) -> Option<String> {
    let contents = std::fs::read_to_string(path).ok()?;
    for line in contents.lines() {
        if let Ok(v) = serde_json::from_str::<Value>(line) {
            if v["idempotency_key"].as_str() == Some(key) {
                return Some(organelle_manifest::sha256_hex(
                    format!("{line}\n").as_bytes(),
                ));
            }
        }
    }
    None
}

pub struct LedgerAppend {
    manifest: OrganelleManifest,
}

pub fn organelle() -> Arc<dyn Organelle> {
    Arc::new(LedgerAppend {
        manifest: manifest(),
    })
}

impl Organelle for LedgerAppend {
    fn manifest(&self) -> OrganelleManifest {
        self.manifest.clone()
    }

    fn handle(
        &self,
        _ctx: &CallContext,
        host: &dyn HostRef,
        op: &str,
        input: Value,
    ) -> Result<Value, OrganelleError> {
        if op != "append" {
            return Err(OrganelleError::not_found(format!("unknown op {op}")));
        }
        let path = input["ledger_path"].as_str().unwrap_or("");
        // P1 lane 3: the host's approved write roots are the policy. The
        // returned canonical path is the one written — never re-derived.
        let approved = host.approve_write_path(path)?;
        let line = organelle_manifest::canonical_json(&input["entry"]) + "\n";
        let entry_hash = organelle_manifest::sha256_hex(line.as_bytes());
        let idem_key = input["entry"]["idempotency_key"]
            .as_str()
            .filter(|k| !k.is_empty())
            .map(|k| k.to_string());
        // F7: scan-and-append atomic per ledger path.
        let lock = path_lock(&approved);
        let _guard = lock.lock().unwrap();
        if let Some(key) = &idem_key {
            if let Some(original) = find_idempotent(&approved, key) {
                return Ok(serde_json::json!({
                    "ok": true,
                    "path": approved.to_string_lossy(),
                    "bytes_written": 0,
                    "entry_hash": original,
                    "created": false,
                    "duplicate": true,
                }));
            }
        }
        let existed = approved.exists();
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&approved)
            .map_err(|e| OrganelleError::failed(format!("append failed: {e}")))?;
        // F1: sync before Ok (and parent dir on create).
        append_and_sync(&mut file, &line)
            .map_err(|e| OrganelleError::failed(format!("append failed: {e}")))?;
        if !existed {
            sync_parent_dir(&approved)
                .map_err(|e| OrganelleError::failed(format!("append dir sync failed: {e}")))?;
        }
        Ok(serde_json::json!({
            "ok": true,
            "path": approved.to_string_lossy(),
            "bytes_written": line.len(),
            "entry_hash": entry_hash,
            "created": !existed,
            "duplicate": false,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use organelle_host::Host;

    fn tmp_path(tag: &str) -> String {
        let mut p = std::env::temp_dir();
        p.push(format!(
            "organelle-la-test-{tag}-{}.jsonl",
            std::process::id()
        ));
        p.to_string_lossy().into_owned()
    }

    /// Host with write roots covering the process temp dir (P1 lane 3).
    fn rooted_host() -> std::sync::Arc<Host> {
        let h = Host::new();
        h.set_write_roots(vec![std::env::temp_dir()])
            .expect("temp dir must canonicalize");
        h
    }

    #[test]
    fn append_roundtrip() {
        let path = tmp_path("ok");
        let _ = std::fs::remove_file(&path);
        let h = rooted_host();
        h.register(organelle()).unwrap();
        let ctx = CallContext::new("test", vec!["ledger.write".to_string()]);
        let entry = serde_json::json!({"b": 2, "a": 1});
        let out = h
            .call(
                &ctx,
                "la",
                "append",
                serde_json::json!({"entry": entry, "ledger_path": path}),
            )
            .unwrap();
        assert_eq!(out.output["ok"], serde_json::json!(true));
        assert_eq!(out.output["created"], serde_json::json!(true));
        assert_eq!(out.output["entry_hash"].as_str().unwrap().len(), 64);
        // Canonical line on disk: keys sorted.
        let disk = std::fs::read_to_string(&path).unwrap();
        assert_eq!(disk, "{\"a\":1,\"b\":2}\n");
        // Second append: created=false.
        let out2 = h
            .call(
                &ctx,
                "la",
                "append",
                serde_json::json!({"entry": {"x": 1}, "ledger_path": path}),
            )
            .unwrap();
        assert_eq!(out2.output["created"], serde_json::json!(false));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn traversal_refused() {
        let h = rooted_host();
        h.register(organelle()).unwrap();
        let ctx = CallContext::new("test", vec!["ledger.write".to_string()]);
        let e = h
            .call(
                &ctx,
                "la",
                "append",
                serde_json::json!({"entry": {}, "ledger_path": "/tmp/../evil.jsonl"}),
            )
            .unwrap_err();
        assert_eq!(e.verdict, organelle_host::CallVerdict::Failed);
        assert!(e.reason.contains(".."), "{}", e.reason);
    }

    #[test]
    fn write_outside_roots_denied_and_receipted() {
        // Roots cover a scratch dir; the ledger path points elsewhere.
        let mut root = std::env::temp_dir();
        root.push(format!("organelle-la-root-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let h = Host::new();
        h.set_write_roots(vec![root.clone()]).unwrap();
        h.register(organelle()).unwrap();
        let ctx = CallContext::new("test", vec!["ledger.write".to_string()]);
        let outside = tmp_path("outside");
        let e = h
            .call(
                &ctx,
                "la",
                "append",
                serde_json::json!({"entry": {"x": 1}, "ledger_path": outside}),
            )
            .unwrap_err();
        assert_eq!(e.verdict, organelle_host::CallVerdict::Failed);
        assert!(e.reason.contains("denied"), "{}", e.reason);
        assert!(!e.receipt_id.is_empty());
        // Fail-closed: nothing was written.
        assert!(!std::path::Path::new(&outside).exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn no_roots_default_deny() {
        // A host with no write roots configured denies every write.
        let h = Host::new();
        h.register(organelle()).unwrap();
        let ctx = CallContext::new("test", vec!["ledger.write".to_string()]);
        let path = tmp_path("noroot");
        let e = h
            .call(
                &ctx,
                "la",
                "append",
                serde_json::json!({"entry": {"x": 1}, "ledger_path": path}),
            )
            .unwrap_err();
        assert_eq!(e.verdict, organelle_host::CallVerdict::Failed);
        assert!(e.reason.contains("default deny"), "{}", e.reason);
        assert!(!std::path::Path::new(&path).exists());
    }

    #[test]
    fn symlink_escape_denied() {
        // root/link -> outside: writing through the symlink must be denied
        // even though the lexical path sits under the root.
        let mut root = std::env::temp_dir();
        root.push(format!("organelle-la-symroot-{}", std::process::id()));
        let mut outside = std::env::temp_dir();
        outside.push(format!("organelle-la-symout-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&outside);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::os::unix::fs::symlink(&outside, root.join("link")).unwrap();
        let h = Host::new();
        h.set_write_roots(vec![root.clone()]).unwrap();
        h.register(organelle()).unwrap();
        let ctx = CallContext::new("test", vec!["ledger.write".to_string()]);
        let via_link = root.join("link").join("evil.jsonl");
        let e = h
            .call(
                &ctx,
                "la",
                "append",
                serde_json::json!({"entry": {"x": 1},
                    "ledger_path": via_link.to_string_lossy()}),
            )
            .unwrap_err();
        assert_eq!(e.verdict, organelle_host::CallVerdict::Failed);
        assert!(e.reason.contains("denied"), "{}", e.reason);
        assert!(!via_link.exists());
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&outside);
    }

    #[test]
    fn without_capability_denied() {
        let h = Host::new();
        h.register(organelle()).unwrap();
        let ctx = CallContext::new("test", vec![]);
        let e = h
            .call(
                &ctx,
                "la",
                "append",
                serde_json::json!({"entry": {}, "ledger_path": tmp_path("denied")}),
            )
            .unwrap_err();
        assert_eq!(e.verdict, organelle_host::CallVerdict::Denied);
    }

    #[test]
    fn f1_sync_called_before_ok() {
        #[derive(Default)]
        struct Double {
            events: Vec<&'static str>,
            fail_sync: bool,
        }
        impl SyncWriter for Double {
            fn write_line(&mut self, _b: &[u8]) -> std::io::Result<()> {
                self.events.push("write");
                Ok(())
            }
            fn sync(&mut self) -> std::io::Result<()> {
                self.events.push("sync");
                if self.fail_sync {
                    Err(std::io::Error::new(std::io::ErrorKind::Other, "sync boom"))
                } else {
                    Ok(())
                }
            }
        }
        let mut d = Double::default();
        append_and_sync(&mut d, "{}\n").unwrap();
        assert_eq!(d.events, vec!["write", "sync"]);
        // Negative control: sync failure is an error, never Ok.
        let mut d2 = Double { fail_sync: true, ..Default::default() };
        assert!(append_and_sync(&mut d2, "{}\n").is_err());
    }

    #[test]
    fn f3_idempotent_retry_one_line_same_hash() {
        let path = tmp_path("idem");
        let _ = std::fs::remove_file(&path);
        let h = rooted_host();
        h.register(organelle()).unwrap();
        let ctx = CallContext::new("test", vec!["ledger.write".to_string()]);
        let call = |key: &str| {
            h.call(&ctx, "la", "append", serde_json::json!({
                "entry": {"v": 1, "idempotency_key": key}, "ledger_path": path}))
                .unwrap().output
        };
        let first = call("k-1");
        let retry = call("k-1");
        assert_eq!(retry["duplicate"], serde_json::json!(true));
        assert_eq!(retry["entry_hash"], first["entry_hash"]);
        assert_eq!(retry["bytes_written"], serde_json::json!(0));
        // Negative control: different key appends a second line.
        let other = call("k-2");
        assert_eq!(other["duplicate"], serde_json::json!(false));
        assert_eq!(std::fs::read_to_string(&path).unwrap().lines().count(), 2);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn f7_concurrent_same_key_exactly_one_line() {
        let path = tmp_path("idem-conc");
        let _ = std::fs::remove_file(&path);
        let h = rooted_host();
        h.register(organelle()).unwrap();
        let mut handles = Vec::new();
        for _ in 0..16 {
            let h = h.clone();
            let path = path.clone();
            handles.push(std::thread::spawn(move || {
                let ctx = CallContext::new("test", vec!["ledger.write".to_string()]);
                h.call(&ctx, "la", "append", serde_json::json!({
                    "entry": {"v": 1, "idempotency_key": "same"}, "ledger_path": path}))
                    .unwrap().output
            }));
        }
        let outs: Vec<Value> = handles.into_iter().map(|t| t.join().unwrap()).collect();
        assert_eq!(outs.iter().filter(|o| o["duplicate"] == serde_json::json!(false)).count(), 1);
        let hash = outs[0]["entry_hash"].clone();
        assert!(outs.iter().all(|o| o["entry_hash"] == hash));
        assert_eq!(std::fs::read_to_string(&path).unwrap().lines().count(), 1);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn manifest_validates() {
        let m = serde_json::to_value(manifest()).unwrap();
        assert!(organelle_manifest::validate_manifest_json(&m).is_ok());
    }
}
