//! nim296 row 4 wire/production-E2E (night lane M): the host_batch
//! composition-root binary over Host::emit_receipts_batch — argv
//! `call` and stdin JSONL `serve`, equal batch ack ids/receipt on
//! fresh state, mutation, empty-batch denial, SIGKILL restart with
//! the durable group-committed chain intact.
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};

fn tmpdir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("host-batch-wire-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn call(state: &std::path::Path, op: &str, input: &Value) -> (Option<i32>, Value) {
    let out = Command::new(env!("CARGO_BIN_EXE_host_batch"))
        .args(["--state", &state.to_string_lossy()])
        .arg("call")
        .args(["--op", op, "--input", &input.to_string()])
        .output()
        .unwrap();
    let body: Value = serde_json::from_str(String::from_utf8_lossy(&out.stdout).trim())
        .unwrap_or_else(|_| panic!("stdout: {}", String::from_utf8_lossy(&out.stdout)));
    (out.status.code(), body)
}

struct Serve {
    child: Child,
    reader: BufReader<std::process::ChildStdout>,
}
impl Serve {
    fn start(state: &std::path::Path) -> Serve {
        let mut child = Command::new(env!("CARGO_BIN_EXE_host_batch"))
            .args(["--state", &state.to_string_lossy()])
            .arg("serve")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let reader = BufReader::new(child.stdout.take().unwrap());
        Serve { child, reader }
    }
    fn ask(&mut self, op: &str, input: &Value) -> Value {
        let stdin = self.child.stdin.as_mut().unwrap();
        writeln!(stdin, "{}", json!({"op": op, "input": input})).unwrap();
        stdin.flush().unwrap();
        let mut line = String::new();
        self.reader.read_line(&mut line).unwrap();
        serde_json::from_str(line.trim()).unwrap()
    }
}

#[test]
fn row4_group_commit_two_transports_mutation_denial_sigkill_restart() {
    let base = tmpdir("row4");
    let (a, b) = (base.join("a"), base.join("b"));
    let batch = json!({"notes": ["n0", "n1", "n2", "n3"]});

    // argv transport on fresh state.
    let (code, via_argv) = call(&a, "receipts.batch", &batch);
    assert_eq!(code, Some(0), "{via_argv}");
    assert_eq!(via_argv["output"]["acked"], json!(4));
    assert_eq!(via_argv["output"]["chain"], json!(4));

    // stdin transport on fresh state: identical ack ids + receipt.
    let mut serve = Serve::start(&b);
    let via_stdin = serve.ask("receipts.batch", &batch);
    assert_eq!(via_stdin["output"]["ids"], via_argv["output"]["ids"]);
    assert_eq!(via_stdin["receipt_hash"], via_argv["receipt_hash"]);

    // Mutation: different notes, different ack head/receipt.
    let mutated = serve.ask("receipts.batch", &json!({"notes": ["other"]}));
    assert_ne!(mutated["receipt_hash"], via_stdin["receipt_hash"]);
    assert_eq!(mutated["output"]["chain"], json!(5));

    // Empty batch is a receipted denial, never a vacuous ack.
    let empty = serve.ask("receipts.batch", &json!({"notes": []}));
    assert_eq!(empty["ok"], json!(false), "{empty}");
    assert!(
        empty["error"].as_str().unwrap().contains("empty batch"),
        "{empty}"
    );
    let unknown = serve.ask("no.such.op", &json!({}));
    assert_eq!(unknown["ok"], json!(false));

    // SIGKILL restart: group-committed chain reloads, head preserved.
    let head_before = mutated["output"]["head"].clone();
    serve.child.kill().unwrap();
    serve.child.wait().unwrap();
    let (code, verified) = call(&b, "receipts.verify", &json!({}));
    assert_eq!(code, Some(0), "{verified}");
    assert_eq!(verified["output"]["chain"], json!(5));
    assert_eq!(verified["output"]["head"], head_before);
    let (code, listed) = call(&b, "receipts.list", &json!({}));
    assert_eq!(code, Some(0));
    assert_eq!(listed["output"]["receipts"].as_array().unwrap().len(), 5);

    let _ = std::fs::remove_dir_all(&base);
}
