//! Typed probes. No default shell: `command` takes argv (no shell),
//! `http` is a real typed HTTP check, `shell` is explicitly labeled and
//! discouraged. A probe declaration is not a probe execution.
use serde_json::{Map, Value};
use std::time::{Duration, Instant};

#[derive(Debug)]
pub enum ProbeDef {
    Command {
        exec: Vec<String>,
    },
    Http {
        method: String,
        url: String,
        expect_status: u16,
        body_contains: Option<String>,
    },
    Shell {
        script: String,
    },
    /// Filesystem probe: path must exist; optional sha256 + minimum size.
    File {
        path: String,
        expect_hash: Option<String>,
        min_size: Option<u64>,
    },
    /// Unix-domain socket probe: connect, optionally send bytes, optionally
    /// require a substring in the reply.
    UnixSocket {
        path: String,
        send: Option<String>,
        expect_contains: Option<String>,
    },
    /// Contract probe: load a JSON document and assert dotted-path fields
    /// equal expected values. Config/deployment evidence without shell.
    Contract {
        path: String,
        expect: Vec<(String, Value)>,
    },
}

#[derive(Debug)]
pub struct ProbeOutcome {
    pub result: &'static str, // pass | fail | error | timeout
    pub exit_code: i32,
    pub stdout_digest: String,
    pub stderr_digest: String,
    pub duration_ms: u64,
}

fn host_of(url: &str) -> Option<String> {
    url.split("://")
        .nth(1)?
        .split('/')
        .next()?
        .split(':')
        .next()
        .map(|s| s.to_string())
}

/// Honor proxy env vars (this VM egresses via an authenticated proxy).
/// Respects no_proxy. Returns None for direct connection.
/// Not compiled on wasm32 (no network probing there).
#[cfg(not(target_arch = "wasm32"))]
fn proxy_for(url: &str) -> Option<ureq::Proxy> {
    let var = if url.starts_with("https://") {
        "https_proxy"
    } else {
        "http_proxy"
    };
    let val = std::env::var(var)
        .or_else(|_| std::env::var(var.to_uppercase()))
        .ok()
        .filter(|v| !v.is_empty())?;
    if let Ok(no) = std::env::var("no_proxy").or_else(|_| std::env::var("NO_PROXY")) {
        if let Some(host) = host_of(url) {
            for pat in no.split(',') {
                let pat = pat.trim().trim_start_matches('.');
                if !pat.is_empty() && (host == pat || host.ends_with(&format!(".{}", pat))) {
                    return None;
                }
            }
        }
    }
    ureq::Proxy::new(&val).ok()
}

fn sha(s: &str) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(s.as_bytes())
        .iter()
        .map(|b| format!("{:02x}", b))
        .collect()
}

pub fn parse(v: &Value) -> Result<ProbeDef, String> {
    let m = v.as_object().ok_or("probe must be an object")?;
    let kind = m
        .get("kind")
        .and_then(|v| v.as_str())
        .ok_or("probe missing kind")?;
    match kind {
        "command" => {
            let exec = m
                .get("exec")
                .and_then(|v| v.as_array())
                .ok_or("command probe needs exec array")?;
            let mut argv = vec![];
            for a in exec {
                argv.push(
                    a.as_str()
                        .ok_or("exec entries must be strings")?
                        .to_string(),
                );
            }
            if argv.is_empty() {
                return Err("command probe needs non-empty exec".into());
            }
            Ok(ProbeDef::Command { exec: argv })
        }
        "http" => {
            let url = m
                .get("url")
                .and_then(|v| v.as_str())
                .ok_or("http probe needs url")?
                .to_string();
            let method = m
                .get("method")
                .and_then(|v| v.as_str())
                .unwrap_or("GET")
                .to_string();
            let expect_status = m
                .get("expect")
                .and_then(|v| v.as_object())
                .and_then(|e| e.get("status"))
                .and_then(|v| v.as_u64())
                .unwrap_or(200) as u16;
            let body_contains = m
                .get("expect")
                .and_then(|v| v.as_object())
                .and_then(|e| e.get("body_contains"))
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
            Ok(ProbeDef::Http {
                method,
                url,
                expect_status,
                body_contains,
            })
        }
        "shell" => {
            let script = m
                .get("script")
                .and_then(|v| v.as_str())
                .ok_or("shell probe needs script")?
                .to_string();
            Ok(ProbeDef::Shell { script })
        }
        "file" => {
            let path = m
                .get("path")
                .and_then(|v| v.as_str())
                .ok_or("file probe needs path")?
                .to_string();
            let expect_hash = m
                .get("expect")
                .and_then(|v| v.as_object())
                .and_then(|e| e.get("sha256"))
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
            let min_size = m
                .get("expect")
                .and_then(|v| v.as_object())
                .and_then(|e| e.get("min_size"))
                .and_then(|v| v.as_u64());
            Ok(ProbeDef::File {
                path,
                expect_hash,
                min_size,
            })
        }
        "unixsocket" => {
            let path = m
                .get("path")
                .and_then(|v| v.as_str())
                .ok_or("unixsocket probe needs path")?
                .to_string();
            let send = m
                .get("send")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
            let expect_contains = m
                .get("expect")
                .and_then(|v| v.as_object())
                .and_then(|e| e.get("contains"))
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
            Ok(ProbeDef::UnixSocket {
                path,
                send,
                expect_contains,
            })
        }
        "contract" => {
            let path = m
                .get("path")
                .and_then(|v| v.as_str())
                .ok_or("contract probe needs path")?
                .to_string();
            let expect_obj = m
                .get("expect")
                .and_then(|v| v.as_object())
                .ok_or("contract probe needs expect object")?;
            let mut expect = vec![];
            for (k, v) in expect_obj {
                expect.push((k.clone(), v.clone()));
            }
            if expect.is_empty() {
                return Err("contract probe needs at least one expected field".into());
            }
            Ok(ProbeDef::Contract { path, expect })
        }
        other => Err(format!("unknown probe kind: {}", other)),
    }
}

/// Canonical form of a probe for storage in the ledger.
pub fn to_value(d: &ProbeDef) -> Value {
    match d {
        ProbeDef::Command { exec } => serde_json::json!({"kind":"command","exec":exec}),
        ProbeDef::Http {
            method,
            url,
            expect_status,
            body_contains,
        } => {
            let mut e = serde_json::Map::new();
            e.insert("status".into(), (*expect_status).into());
            if let Some(b) = body_contains {
                e.insert("body_contains".into(), b.clone().into());
            }
            serde_json::json!({"kind":"http","method":method,"url":url,"expect":e})
        }
        ProbeDef::Shell { script } => serde_json::json!({"kind":"shell","script":script}),
        ProbeDef::File {
            path,
            expect_hash,
            min_size,
        } => {
            let mut e = serde_json::Map::new();
            if let Some(h) = expect_hash {
                e.insert("sha256".into(), h.clone().into());
            }
            if let Some(s) = min_size {
                e.insert("min_size".into(), (*s).into());
            }
            serde_json::json!({"kind":"file","path":path,"expect":e})
        }
        ProbeDef::UnixSocket {
            path,
            send,
            expect_contains,
        } => {
            let mut o = serde_json::Map::new();
            o.insert("kind".into(), "unixsocket".into());
            o.insert("path".into(), path.clone().into());
            if let Some(s) = send {
                o.insert("send".into(), s.clone().into());
            }
            if let Some(c) = expect_contains {
                let mut e = serde_json::Map::new();
                e.insert("contains".into(), c.clone().into());
                o.insert("expect".into(), Value::Object(e));
            }
            Value::Object(o)
        }
        ProbeDef::Contract { path, expect } => {
            let mut e = serde_json::Map::new();
            for (k, v) in expect {
                e.insert(k.clone(), v.clone());
            }
            serde_json::json!({"kind":"contract","path":path,"expect":e})
        }
    }
}

const TIMEOUT: Duration = Duration::from_secs(60);

/// Run a command with a kill-on-timeout discipline. No wait_timeout (unstable).
fn run_timeout(
    mut cmd: std::process::Command,
    timeout: Duration,
) -> Result<std::process::Output, &'static str> {
    use std::process::Stdio;
    use std::sync::{Arc, Mutex, mpsc};
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    let child = cmd.spawn().map_err(|_| "spawn")?;
    let shared = Arc::new(Mutex::new(Some(child)));
    let worker = Arc::clone(&shared);
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let out = worker.lock().unwrap().take().map(|c| c.wait_with_output());
        let _ = tx.send(out);
    });
    match rx.recv_timeout(timeout) {
        Ok(Some(Ok(output))) => Ok(output),
        Ok(_) => Err("wait"),
        Err(_) => {
            if let Some(mut c) = shared.lock().unwrap().take() {
                let _ = c.kill();
                let _ = c.wait();
            }
            Err("timeout")
        }
    }
}

fn outcome_from(out: std::process::Output, dur_ms: u64) -> ProbeOutcome {
    let code = out.status.code().unwrap_or(-1);
    ProbeOutcome {
        result: if code == 0 { "pass" } else { "fail" },
        exit_code: code,
        stdout_digest: sha(&String::from_utf8_lossy(&out.stdout)),
        stderr_digest: sha(&String::from_utf8_lossy(&out.stderr)),
        duration_ms: dur_ms,
    }
}

/// Probe execution is unavailable on wasm32: no processes, no sockets.
/// The governor WASM core never probes — it only seals and verifies
/// envelopes — so this is a hard error, not a silent skip.
#[cfg(target_arch = "wasm32")]
pub fn execute(_d: &ProbeDef) -> ProbeOutcome {
    ProbeOutcome {
        result: "error",
        exit_code: -1,
        stdout_digest: sha(""),
        stderr_digest: sha("wasm32: probe execution unsupported"),
        duration_ms: 0,
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn execute(d: &ProbeDef) -> ProbeOutcome {
    match d {
        ProbeDef::Command { exec } => {
            let t0 = Instant::now();
            let mut cmd = std::process::Command::new(&exec[0]);
            cmd.args(&exec[1..]);
            let dur = || t0.elapsed().as_millis() as u64;
            match run_timeout(cmd, TIMEOUT) {
                Ok(out) => outcome_from(out, dur()),
                Err("timeout") => ProbeOutcome {
                    result: "timeout",
                    exit_code: -1,
                    stdout_digest: sha(""),
                    stderr_digest: sha("timeout"),
                    duration_ms: dur(),
                },
                Err(_) => ProbeOutcome {
                    result: "error",
                    exit_code: -1,
                    stdout_digest: sha(""),
                    stderr_digest: sha("spawn/wait"),
                    duration_ms: dur(),
                },
            }
        }
        ProbeDef::Http {
            method,
            url,
            expect_status,
            body_contains,
        } => {
            let t0 = Instant::now();
            // TLS backend is rustls (ureq "tls" feature = rustls + webpki-roots),
            // which ureq 2.x uses as the default backend with no explicit
            // connector wiring. (Was native-tls until the D9 swap, 2026-11-24.)
            let mut builder = ureq::builder().timeout(TIMEOUT);
            if let Some(px) = proxy_for(url) {
                builder = builder.proxy(px);
            }
            let agent = builder.build();
            let req = match method.as_str() {
                "POST" => agent.post(url),
                _ => agent.get(url),
            };
            let resp = req.call();
            let dur = t0.elapsed().as_millis() as u64;
            match resp {
                Ok(r) => {
                    let status = r.status();
                    let body = r.into_string().unwrap_or_default();
                    let ok_status = status == *expect_status;
                    let ok_body = body_contains
                        .as_ref()
                        .map(|b| body.contains(b))
                        .unwrap_or(true);
                    ProbeOutcome {
                        result: if ok_status && ok_body { "pass" } else { "fail" },
                        exit_code: if ok_status && ok_body { 0 } else { 1 },
                        stdout_digest: sha(&body),
                        stderr_digest: sha(""),
                        duration_ms: dur,
                    }
                }
                Err(ureq::Error::Status(code, r)) => {
                    let body = r.into_string().unwrap_or_default();
                    let ok = code == *expect_status
                        && body_contains
                            .as_ref()
                            .map(|b| body.contains(b))
                            .unwrap_or(true);
                    ProbeOutcome {
                        result: if ok { "pass" } else { "fail" },
                        exit_code: if ok { 0 } else { 1 },
                        stdout_digest: sha(&body),
                        stderr_digest: sha(&format!("http status {}", code)),
                        duration_ms: dur,
                    }
                }
                Err(e) => ProbeOutcome {
                    result: "error",
                    exit_code: -1,
                    stdout_digest: sha(""),
                    stderr_digest: sha(&e.to_string()),
                    duration_ms: dur,
                },
            }
        }
        ProbeDef::Shell { script } => {
            // Explicitly labeled shell. Security consequences are the caller's.
            let t0 = Instant::now();
            let cmd = std::process::Command::new("sh");
            let mut cmd = cmd;
            cmd.arg("-c").arg(script);
            let dur = || t0.elapsed().as_millis() as u64;
            match run_timeout(cmd, TIMEOUT) {
                Ok(out) => outcome_from(out, dur()),
                Err("timeout") => ProbeOutcome {
                    result: "timeout",
                    exit_code: -1,
                    stdout_digest: sha(""),
                    stderr_digest: sha("timeout"),
                    duration_ms: dur(),
                },
                Err(_) => ProbeOutcome {
                    result: "error",
                    exit_code: -1,
                    stdout_digest: sha(""),
                    stderr_digest: sha("spawn/wait"),
                    duration_ms: dur(),
                },
            }
        }
        ProbeDef::File {
            path,
            expect_hash,
            min_size,
        } => {
            let t0 = Instant::now();
            let dur = || t0.elapsed().as_millis() as u64;
            match std::fs::metadata(path) {
                Err(e) => ProbeOutcome {
                    result: "fail",
                    exit_code: 1,
                    stdout_digest: sha(""),
                    stderr_digest: sha(&format!("stat {}: {}", path, e)),
                    duration_ms: dur(),
                },
                Ok(md) => {
                    let size = md.len();
                    if let Some(min) = min_size {
                        if size < *min {
                            return ProbeOutcome {
                                result: "fail",
                                exit_code: 1,
                                stdout_digest: sha(&size.to_string()),
                                stderr_digest: sha(&format!("size {} < min {}", size, min)),
                                duration_ms: dur(),
                            };
                        }
                    }
                    if let Some(want) = expect_hash {
                        match std::fs::read(path) {
                            Err(e) => ProbeOutcome {
                                result: "error",
                                exit_code: -1,
                                stdout_digest: sha(""),
                                stderr_digest: sha(&e.to_string()),
                                duration_ms: dur(),
                            },
                            Ok(bytes) => {
                                use sha2::{Digest, Sha256};
                                let got: String = Sha256::digest(&bytes)
                                    .iter()
                                    .map(|b| format!("{:02x}", b))
                                    .collect();
                                let ok = got == *want;
                                ProbeOutcome {
                                    result: if ok { "pass" } else { "fail" },
                                    exit_code: if ok { 0 } else { 1 },
                                    stdout_digest: sha(&got),
                                    stderr_digest: sha(if ok { "" } else { "sha256 mismatch" }),
                                    duration_ms: dur(),
                                }
                            }
                        }
                    } else {
                        ProbeOutcome {
                            result: "pass",
                            exit_code: 0,
                            stdout_digest: sha(&format!("exists:{}", size)),
                            stderr_digest: sha(""),
                            duration_ms: dur(),
                        }
                    }
                }
            }
        }
        ProbeDef::UnixSocket {
            path,
            send,
            expect_contains,
        } => {
            let t0 = Instant::now();
            let dur = || t0.elapsed().as_millis() as u64;
            let err = |msg: String| ProbeOutcome {
                result: "error",
                exit_code: -1,
                stdout_digest: sha(""),
                stderr_digest: sha(&msg),
                duration_ms: dur(),
            };
            use std::io::{Read, Write};
            use std::os::unix::net::UnixStream;
            let mut stream = match UnixStream::connect(path) {
                Ok(s) => s,
                Err(e) => return err(format!("connect {}: {}", path, e)),
            };
            let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
            let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
            if let Some(payload) = send {
                if let Err(e) = stream.write_all(payload.as_bytes()) {
                    return err(format!("write: {}", e));
                }
            }
            // Shut down the write half so the peer knows the request is
            // complete (peers that read-to-EOF need this).
            let _ = stream.shutdown(std::net::Shutdown::Write);
            let mut buf = Vec::new();
            match stream.read_to_end(&mut buf) {
                Ok(_) => {}
                Err(e) => return err(format!("read: {}", e)),
            }
            let reply = String::from_utf8_lossy(&buf).to_string();
            let ok = expect_contains
                .as_ref()
                .map(|c| reply.contains(c))
                .unwrap_or(true);
            ProbeOutcome {
                result: if ok { "pass" } else { "fail" },
                exit_code: if ok { 0 } else { 1 },
                stdout_digest: sha(&reply),
                stderr_digest: sha(""),
                duration_ms: dur(),
            }
        }
        ProbeDef::Contract { path, expect } => {
            let t0 = Instant::now();
            let dur = || t0.elapsed().as_millis() as u64;
            let fail = |detail: String| ProbeOutcome {
                result: "fail",
                exit_code: 1,
                stdout_digest: sha(""),
                stderr_digest: sha(&detail),
                duration_ms: dur(),
            };
            let text = match std::fs::read_to_string(path) {
                Ok(t) => t,
                Err(e) => return fail(format!("read {}: {}", path, e)),
            };
            let doc: Value = match serde_json::from_str(&text) {
                Ok(v) => v,
                Err(e) => return fail(format!("parse {}: {}", path, e)),
            };
            for (dotted, want) in expect {
                match lookup_path(&doc, dotted) {
                    Some(got) if got == want => {}
                    Some(got) => {
                        return fail(format!(
                            "contract {}: got {} want {}",
                            dotted,
                            serde_json::to_string(&got).unwrap_or_default(),
                            serde_json::to_string(want).unwrap_or_default()
                        ));
                    }
                    None => return fail(format!("contract {}: missing", dotted)),
                }
            }
            ProbeOutcome {
                result: "pass",
                exit_code: 0,
                stdout_digest: sha(&text),
                stderr_digest: sha(""),
                duration_ms: dur(),
            }
        }
    }
}

/// Dotted-path lookup into a JSON document ("a.b.0.c").
fn lookup_path<'a>(v: &'a Value, path: &str) -> Option<&'a Value> {
    let mut cur = v;
    for seg in path.split('.') {
        if let Ok(i) = seg.parse::<usize>() {
            cur = cur.as_array()?.get(i)?;
        } else {
            cur = cur.as_object()?.get(seg)?;
        }
    }
    Some(cur)
}

/// Build a ProbeDef from CLI k=v args. Forms:
///   probe_kind=command probe_exec=curl,-fsS,http://x/health   (comma-separated argv)
///   probe_kind=http probe_url=... probe_method=GET probe_expect_status=200 probe_expect_body="..."
///   probe_kind=shell probe_script="..."
///   probe_kind=file probe_path=... [probe_hash=<sha256>] [probe_min_size=N]
///   probe_kind=unixsocket probe_path=... [probe_send="..."] [probe_expect="..."]
///   probe_kind=contract probe_path=... probe_expect_json='{"a.b":1}'
pub fn from_kv(kv: &std::collections::BTreeMap<String, String>) -> Result<ProbeDef, String> {
    match kv.get("probe_kind").map(|s| s.as_str()).unwrap_or("") {
        "command" => {
            let exec = kv
                .get("probe_exec")
                .ok_or("probe_exec required for command")?;
            Ok(ProbeDef::Command {
                exec: exec.split(',').map(|s| s.to_string()).collect(),
            })
        }
        "http" => {
            let url = kv
                .get("probe_url")
                .ok_or("probe_url required for http")?
                .clone();
            let method = kv.get("probe_method").cloned().unwrap_or("GET".into());
            let expect_status = kv
                .get("probe_expect_status")
                .and_then(|s| s.parse().ok())
                .unwrap_or(200);
            let body_contains = kv.get("probe_expect_body").cloned();
            Ok(ProbeDef::Http {
                method,
                url,
                expect_status,
                body_contains,
            })
        }
        "shell" => {
            let script = kv
                .get("probe_script")
                .ok_or("probe_script required for shell")?
                .clone();
            Ok(ProbeDef::Shell { script })
        }
        "file" => {
            let path = kv
                .get("probe_path")
                .ok_or("probe_path required for file")?
                .clone();
            let expect_hash = kv.get("probe_hash").cloned();
            let min_size = kv.get("probe_min_size").and_then(|s| s.parse().ok());
            Ok(ProbeDef::File {
                path,
                expect_hash,
                min_size,
            })
        }
        "unixsocket" => {
            let path = kv
                .get("probe_path")
                .ok_or("probe_path required for unixsocket")?
                .clone();
            let send = kv.get("probe_send").cloned();
            let expect_contains = kv.get("probe_expect").cloned();
            Ok(ProbeDef::UnixSocket {
                path,
                send,
                expect_contains,
            })
        }
        "contract" => {
            let path = kv
                .get("probe_path")
                .ok_or("probe_path required for contract")?
                .clone();
            let expect_s = kv
                .get("probe_expect_json")
                .ok_or("probe_expect_json required for contract")?;
            let expect_obj: Map<String, Value> = serde_json::from_str(expect_s)
                .map_err(|e| format!("bad probe_expect_json: {}", e))?;
            if expect_obj.is_empty() {
                return Err("contract probe needs at least one expected field".into());
            }
            Ok(ProbeDef::Contract {
                path,
                expect: expect_obj.into_iter().collect(),
            })
        }
        other => Err(format!(
            "probe_kind must be command|http|shell|file|unixsocket|contract, got {:?}",
            other
        )),
    }
}

#[allow(dead_code)]
pub fn _use_map() {
    let _m: Map<String, Value> = Map::new();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn tmpfile(name: &str, bytes: &[u8]) -> std::path::PathBuf {
        let mut p = std::env::temp_dir();
        p.push(format!("pl-probe-test-{}-{}", std::process::id(), name));
        let mut f = std::fs::File::create(&p).unwrap();
        f.write_all(bytes).unwrap();
        p
    }

    #[test]
    fn file_probe_exists() {
        let p = tmpfile("exists", b"hello");
        let d = ProbeDef::File {
            path: p.to_str().unwrap().into(),
            expect_hash: None,
            min_size: None,
        };
        let o = execute(&d);
        assert_eq!(o.result, "pass");
        std::fs::remove_file(&p).unwrap();
    }

    #[test]
    fn file_probe_missing_fails() {
        let d = ProbeDef::File {
            path: "/nonexistent/pl-probe-xyz".into(),
            expect_hash: None,
            min_size: None,
        };
        assert_eq!(execute(&d).result, "fail");
    }

    #[test]
    fn file_probe_hash_match_and_mismatch() {
        let p = tmpfile("hash", b"abc");
        use sha2::{Digest, Sha256};
        let h: String = Sha256::digest(b"abc")
            .iter()
            .map(|b| format!("{:02x}", b))
            .collect();
        let good = ProbeDef::File {
            path: p.to_str().unwrap().into(),
            expect_hash: Some(h),
            min_size: None,
        };
        assert_eq!(execute(&good).result, "pass");
        let bad = ProbeDef::File {
            path: p.to_str().unwrap().into(),
            expect_hash: Some("00".repeat(32)),
            min_size: None,
        };
        assert_eq!(execute(&bad).result, "fail");
        std::fs::remove_file(&p).unwrap();
    }

    #[test]
    fn file_probe_min_size() {
        let p = tmpfile("size", b"12345");
        let d = ProbeDef::File {
            path: p.to_str().unwrap().into(),
            expect_hash: None,
            min_size: Some(10),
        };
        assert_eq!(execute(&d).result, "fail");
        std::fs::remove_file(&p).unwrap();
    }

    #[test]
    fn contract_probe_match_and_mismatch() {
        let p = tmpfile("contract", br#"{"deploy":{"target":"prod","replicas":3}}"#);
        let ps = p.to_str().unwrap().to_string();
        let mk = |expect: Vec<(String, Value)>| ProbeDef::Contract {
            path: ps.clone(),
            expect,
        };
        let good = mk(vec![
            ("deploy.target".into(), serde_json::json!("prod")),
            ("deploy.replicas".into(), serde_json::json!(3)),
        ]);
        assert_eq!(execute(&good).result, "pass");
        let bad = mk(vec![("deploy.replicas".into(), serde_json::json!(4))]);
        assert_eq!(execute(&bad).result, "fail");
        let missing = mk(vec![("deploy.region".into(), serde_json::json!("x"))]);
        assert_eq!(execute(&missing).result, "fail");
        std::fs::remove_file(&p).unwrap();
    }

    #[test]
    fn unixsocket_probe_roundtrip() {
        use std::os::unix::net::UnixListener;
        let mut sock = std::env::temp_dir();
        sock.push(format!("pl-probe-test-{}.sock", std::process::id()));
        let _ = std::fs::remove_file(&sock);
        let listener = UnixListener::bind(&sock).unwrap();
        let handle = std::thread::spawn(move || {
            use std::io::Read;
            let (mut s, _) = listener.accept().unwrap();
            let mut buf = Vec::new();
            let _ = s.read_to_end(&mut buf); // reads until write-half shutdown
            let _ = s.write_all(b"pong:");
            let _ = s.write_all(&buf);
        });
        let d = ProbeDef::UnixSocket {
            path: sock.to_str().unwrap().into(),
            send: Some("ping".into()),
            expect_contains: Some("pong:ping".into()),
        };
        let o = execute(&d);
        handle.join().unwrap();
        assert_eq!(o.result, "pass", "stderr digest check");
        std::fs::remove_file(&sock).unwrap();
    }

    #[test]
    fn unixsocket_probe_missing_fails_gracefully() {
        let d = ProbeDef::UnixSocket {
            path: "/nonexistent/pl-probe.sock".into(),
            send: None,
            expect_contains: None,
        };
        // connect error -> "error", never a panic, never a pass
        assert_eq!(execute(&d).result, "error");
    }

    #[test]
    fn probe_roundtrip_to_value_parse() {
        let defs = vec![
            ProbeDef::Command {
                exec: vec!["true".into()],
            },
            ProbeDef::Http {
                method: "GET".into(),
                url: "http://x/".into(),
                expect_status: 200,
                body_contains: None,
            },
            ProbeDef::Shell {
                script: "true".into(),
            },
            ProbeDef::File {
                path: "/tmp/x".into(),
                expect_hash: Some("ab".into()),
                min_size: Some(3),
            },
            ProbeDef::UnixSocket {
                path: "/tmp/s".into(),
                send: Some("hi".into()),
                expect_contains: Some("ok".into()),
            },
            ProbeDef::Contract {
                path: "/tmp/c.json".into(),
                expect: vec![("a".into(), serde_json::json!(1))],
            },
        ];
        for d in defs {
            let v = to_value(&d);
            let back = parse(&v).expect("to_value output must parse");
            // kind survives the round trip
            assert_eq!(
                format!("{:?}", back).split_whitespace().next().unwrap(),
                format!("{:?}", d).split_whitespace().next().unwrap()
            );
        }
    }
}
