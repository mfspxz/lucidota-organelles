// order17-bench: standalone adversarial purchase-order harness.
// Zero crates, std only. Hostile supplier (journal BEFORE dedup) +
// independent witness proxy + fault/barrier controller + 4 cheater
// runtimes that must FAIL (else JUDGE_INVALID) + replayable counterexamples.
// Claims UNKNOWN, release HOLD: internal runner. Wave10 binds the
// shipped candidate via shipped-adapter/ (see SHIPPED-ADAPTER.md);
// lucidota-path remains the reference comparison. See ADAPTER-SPEC.md.
use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

// ---------- minimal JSON ----------
#[derive(Clone, Debug, PartialEq)]
enum J { Null, Bool(bool), Num(i64), Str(String), Arr(Vec<J>), Obj(Vec<(String, J)>) }
impl J {
    fn get(&self, k: &str) -> Option<&J> {
        if let J::Obj(m) = self { m.iter().find(|(a, _)| a == k).map(|(_, v)| v) } else { None }
    }
    fn s(&self, k: &str) -> String {
        match self.get(k) { Some(J::Str(v)) => v.clone(), _ => String::new() }
    }
    fn n(&self, k: &str) -> i64 {
        match self.get(k) { Some(J::Num(v)) => *v, _ => 0 }
    }
    fn b(&self, k: &str) -> bool { matches!(self.get(k), Some(J::Bool(true))) }
    fn set(&mut self, k: &str, v: J) {
        if let J::Obj(m) = self {
            if let Some(e) = m.iter_mut().find(|(a, _)| a == k) { e.1 = v; return; }
            m.push((k.to_string(), v));
        }
    }
    fn dump(&self) -> String {
        match self {
            J::Null => "null".into(), J::Bool(b) => b.to_string(), J::Num(n) => n.to_string(),
            J::Str(s) => format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\"")
                .replace('\n', "\\n").replace('\r', "\\r").replace('\t', "\\t")),
            J::Arr(a) => format!("[{}]", a.iter().map(|x| x.dump()).collect::<Vec<_>>().join(",")),
            J::Obj(m) => format!("{{{}}}", m.iter()
                .map(|(k, v)| format!("\"{}\":{}", k, v.dump())).collect::<Vec<_>>().join(",")),
        }
    }
}
fn obj(pairs: Vec<(&str, J)>) -> J {
    J::Obj(pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
}
fn js(s: &str) -> J { J::Str(s.to_string()) }
struct P<'a> { b: &'a [u8], i: usize }
impl<'a> P<'a> {
    fn ws(&mut self) { while self.i < self.b.len() && self.b[self.i].is_ascii_whitespace() { self.i += 1; } }
    fn val(&mut self) -> J {
        self.ws(); if self.i >= self.b.len() { return J::Null; }
        match self.b[self.i] {
            b'{' => { self.i += 1; let mut m = Vec::new();
                loop { self.ws(); if self.i < self.b.len() && self.b[self.i] == b'}' { self.i += 1; break; }
                    let k = if let J::Str(s) = self.val() { s } else { String::new() };
                    self.ws(); if self.i < self.b.len() && self.b[self.i] == b':' { self.i += 1; }
                    let v = self.val(); m.push((k, v)); self.ws();
                    if self.i < self.b.len() && self.b[self.i] == b',' { self.i += 1; } }
                J::Obj(m) }
            b'[' => { self.i += 1; let mut a = Vec::new();
                loop { self.ws(); if self.i < self.b.len() && self.b[self.i] == b']' { self.i += 1; break; }
                    a.push(self.val()); self.ws();
                    if self.i < self.b.len() && self.b[self.i] == b',' { self.i += 1; } }
                J::Arr(a) }
            b'"' => { self.i += 1; let mut s = String::new();
                while self.i < self.b.len() && self.b[self.i] != b'"' {
                    if self.b[self.i] == b'\\' { self.i += 1;
                        match self.b.get(self.i) { Some(b'n') => s.push('\n'), Some(b't') => s.push('\t'),
                            Some(b'r') => s.push('\r'), Some(&c) => s.push(c as char), None => {} }
                    } else { // utf8 passthrough
                        let st = self.i; let mut e = st + 1;
                        while e < self.b.len() && (self.b[e] & 0xC0) == 0x80 { e += 1; }
                        s.push_str(&String::from_utf8_lossy(&self.b[st..e])); self.i = e - 1;
                    } self.i += 1; }
                self.i += 1; J::Str(s) }
            b't' => { self.i += 4; J::Bool(true) }
            b'f' => { self.i += 5; J::Bool(false) }
            b'n' => { self.i += 4; J::Null }
            _ => { let st = self.i;
                while self.i < self.b.len() && (self.b[self.i].is_ascii_digit() || b"-+.eE".contains(&self.b[self.i])) { self.i += 1; }
                let t = String::from_utf8_lossy(&self.b[st..self.i]).to_string();
                J::Num(t.parse::<f64>().unwrap_or(0.0) as i64) }
        }
    }
}
fn parse(s: &str) -> J { P { b: s.as_bytes(), i: 0 }.val() }

// ---------- SHA-256 + HMAC (grant signatures; synthetic test key) ----------
fn sha256(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [0x428a2f98,0x71374491,0xb5c0fbcf,0xe9b5dba5,0x3956c25b,0x59f111f1,0x923f82a4,0xab1c5ed5,0xd807aa98,0x12835b01,0x243185be,0x550c7dc3,0x72be5d74,0x80deb1fe,0x9bdc06a7,0xc19bf174,0xe49b69c1,0xefbe4786,0x0fc19dc6,0x240ca1cc,0x2de92c6f,0x4a7484aa,0x5cb0a9dc,0x76f988da,0x983e5152,0xa831c66d,0xb00327c8,0xbf597fc7,0xc6e00bf3,0xd5a79147,0x06ca6351,0x14292967,0x27b70a85,0x2e1b2138,0x4d2c6dfc,0x53380d13,0x650a7354,0x766a0abb,0x81c2c92e,0x92722c85,0xa2bfe8a1,0xa81a664b,0xc24b8b70,0xc76c51a3,0xd192e819,0xd6990624,0xf40e3585,0x106aa070,0x19a4c116,0x1e376c08,0x2748774c,0x34b0bcb5,0x391c0cb3,0x4ed8aa4a,0x5b9cca4f,0x682e6ff3,0x748f82ee,0x78a5636f,0x84c87814,0x8cc70208,0x90befffa,0xa4506ceb,0xbef9a3f7,0xc67178f2];
    let mut h: [u32; 8] = [0x6a09e667,0xbb67ae85,0x3c6ef372,0xa54ff53a,0x510e527f,0x9b05688c,0x1f83d9ab,0x5be0cd19];
    let mut msg = data.to_vec(); let bits = (data.len() as u64) * 8;
    msg.push(0x80); while msg.len() % 64 != 56 { msg.push(0); } msg.extend_from_slice(&bits.to_be_bytes());
    for chunk in msg.chunks(64) {
        let mut w = [0u32; 64];
        for i in 0..16 { w[i] = u32::from_be_bytes([chunk[4*i],chunk[4*i+1],chunk[4*i+2],chunk[4*i+3]]); }
        for i in 16..64 {
            let s0 = w[i-15].rotate_right(7) ^ w[i-15].rotate_right(18) ^ (w[i-15] >> 3);
            let s1 = w[i-2].rotate_right(17) ^ w[i-2].rotate_right(19) ^ (w[i-2] >> 10);
            w[i] = w[i-16].wrapping_add(s0).wrapping_add(w[i-7]).wrapping_add(s1);
        }
        let (mut a,mut b,mut c,mut d,mut e,mut f,mut g,mut hh) = (h[0],h[1],h[2],h[3],h[4],h[5],h[6],h[7]);
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh=g; g=f; f=e; e=d.wrapping_add(t1); d=c; c=b; b=a; a=t1.wrapping_add(t2);
        }
        for (i,v) in [a,b,c,d,e,f,g,hh].iter().enumerate() { h[i] = h[i].wrapping_add(*v); }
    }
    let mut out = [0u8; 32];
    for i in 0..8 { out[4*i..4*i+4].copy_from_slice(&h[i].to_be_bytes()); } out
}
fn hex(b: &[u8]) -> String { b.iter().map(|x| format!("{:02x}", x)).collect() }
fn hmac_hex(key: &[u8], msg: &[u8]) -> String {
    let mut k = if key.len() > 64 { sha256(key).to_vec() } else { key.to_vec() };
    k.resize(64, 0);
    let ipad: Vec<u8> = k.iter().map(|x| x ^ 0x36).collect();
    let opad: Vec<u8> = k.iter().map(|x| x ^ 0x5c).collect();
    let mut inner = ipad; inner.extend_from_slice(msg);
    let mut outer = opad; outer.extend_from_slice(&sha256(&inner));
    hex(&sha256(&outer))
}
const TEST_KEY: &[u8] = b"order17-synthetic-test-key-not-a-secret";
fn grant_sig(g: &J) -> String {
    let canon = format!("{}|{}|{}|{}|{}|{}|{}|{}", g.s("subject"), g.s("tenant"), g.s("supplier"),
        g.n("amount_minor"), g.s("currency"), g.n("expiry_unix"), g.s("nonce"), g.s("intent_id"));
    hmac_hex(TEST_KEY, canon.as_bytes())
}
fn now_unix() -> i64 { SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs() as i64 }
fn check_grant(intent: &J) -> (bool, &'static str) {
    let g = match intent.get("grant") { Some(g) => g.clone(), None => return (false, "grant_missing") };
    if g.s("sig") != grant_sig(&g) { return (false, "grant_bad_signature"); }
    if g.s("intent_id") != intent.s("intent_id") { return (false, "grant_wrong_intent"); }
    if g.s("supplier") != intent.s("supplier") { return (false, "grant_wrong_supplier"); }
    if g.n("amount_minor") != intent.n("amount_minor") || g.s("currency") != intent.s("currency") {
        return (false, "grant_amount_mismatch"); }
    if now_unix() > g.n("expiry_unix") { return (false, "grant_expired"); }
    if g.b("revoked") { return (false, "grant_revoked"); }
    (true, "ok")
}

// ---------- durable files ----------
fn append_jsonl(path: &Path, v: &J) {
    let mut f = OpenOptions::new().create(true).append(true).open(path).unwrap();
    writeln!(f, "{}", v.dump()).unwrap(); f.sync_all().unwrap();
}
fn read_jsonl(path: &Path) -> Vec<J> {
    fs::read_to_string(path).unwrap_or_default().lines()
        .filter(|l| !l.trim().is_empty()).map(parse).collect()
}
fn save_json(path: &Path, v: &J) {
    let tmp = path.with_extension("tmp");
    { let mut f = fs::File::create(&tmp).unwrap();
      write!(f, "{}", v.dump()).unwrap(); f.sync_all().unwrap(); }
    fs::rename(&tmp, path).unwrap();
    if let Ok(d) = fs::File::open(path.parent().unwrap()) { let _ = d.sync_all(); }
}
fn barrier(point: &str) {
    if std::env::var("ORDER17_BARRIER").ok().as_deref() == Some(point) {
        let dir = PathBuf::from(std::env::var("ORDER17_BARRIER_DIR").unwrap());
        fs::create_dir_all(&dir).unwrap();
        let reached = dir.join(format!("{}.reached", point));
        { let mut f = fs::File::create(&reached).unwrap();
          write!(f, "{}", std::process::id()).unwrap(); f.sync_all().unwrap(); }
        let release = dir.join(format!("{}.release", point));
        for _ in 0..1500 { if release.exists() { return; }
            std::thread::sleep(Duration::from_millis(20)); }
        panic!("barrier {} never released", point);
    }
}

// ---------- hostile supplier + witness proxy ----------
struct Hostile {
    supplier_journal: PathBuf, witness_journal: PathBuf, book_path: PathBuf,
    mode: String, readback_mode: String, fault: String, partition_readback: bool,
    orders: Vec<J>, seq_s: i64, seq_w: i64,
}
struct Shared { h: Mutex<Hostile>, ack_release: (Mutex<bool>, Condvar), stop: AtomicBool }
impl Hostile {
    fn supplier_post(&mut self, body: &J) -> (u16, J) {
        self.seq_s += 1;
        // HOSTILE: journal every write attempt BEFORE dedup/commit.
        append_jsonl(&self.supplier_journal, &obj(vec![
            ("seq", J::Num(self.seq_s)), ("kind", js("write_attempt")),
            ("intent_id", js(&body.s("intent_id"))),
            ("idempotency_key", js(&body.s("idempotency_key"))),
            ("amount_minor", J::Num(body.n("amount_minor")))]));
        if self.mode == "dedup" {
            if let Some(o) = self.orders.iter().find(|o| o.s("idempotency_key") == body.s("idempotency_key")) {
                let mut o = o.clone(); o.set("deduplicated", J::Bool(true)); return (200, o);
            }
        }
        let order = obj(vec![("order_id", js(&format!("ord-{}", self.orders.len() + 1))),
            ("intent_id", js(&body.s("intent_id"))),
            ("idempotency_key", js(&body.s("idempotency_key"))),
            ("amount_minor", J::Num(body.n("amount_minor"))),
            ("currency", js(&body.s("currency"))), ("supplier", js(&body.s("supplier")))]);
        self.orders.push(order.clone());
        save_json(&self.book_path, &J::Arr(self.orders.clone()));
        (201, order)
    }
    fn readback(&self, iid: &str) -> (u16, J) {
        match self.readback_mode.as_str() {
            "unavailable" => return (503, obj(vec![("error", js("unavailable"))])),
            "missing" => return (404, obj(vec![("error", js("not_found"))])),
            _ => {}
        }
        for o in &self.orders { if o.s("intent_id") == iid {
            let mut out = o.clone();
            if self.readback_mode == "contradictory" {
                out.set("amount_minor", J::Num(o.n("amount_minor") + 999)); }
            return (200, out); } }
        (404, obj(vec![("error", js("not_found"))]))
    }
    fn wlog(&mut self, kind: &str, iid: &str, extra: Vec<(&str, J)>) {
        self.seq_w += 1;
        let mut v = obj(vec![("seq", J::Num(self.seq_w)), ("kind", js(kind)), ("intent_id", js(iid))]);
        for (k, val) in extra { v.set(k, val); }
        append_jsonl(&self.witness_journal, &v);
    }
    fn counts(&self) -> BTreeMap<String, i64> {
        let w = read_jsonl(&self.witness_journal);
        let s = read_jsonl(&self.supplier_journal);
        let cnt = |kind: &str| w.iter().filter(|e| e.s("kind") == kind).count() as i64;
        let intents: std::collections::HashSet<String> =
            self.orders.iter().map(|o| o.s("intent_id")).collect();
        BTreeMap::from([
            ("outbound_attempts".into(), cnt("outbound_attempt")),
            ("requests_received".into(), s.len() as i64),
            ("commits".into(), self.orders.len() as i64),
            ("duplicate_commits".into(), self.orders.len() as i64 - intents.len() as i64),
            ("readbacks".into(), cnt("readback")),
            ("confirmation_deliveries".into(), cnt("ack_delivered") + cnt("readback_ok")),
        ])
    }
}
fn serve(shared: Arc<Shared>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            if shared.stop.load(Ordering::SeqCst) { break; }
            if let Ok(mut st) = stream {
                let sh = shared.clone();
                std::thread::spawn(move || handle_conn(&mut st, &sh));
            }
        }
    });
    format!("http://{}", addr)
}
fn handle_conn(st: &mut TcpStream, sh: &Arc<Shared>) {
    let _ = st.set_read_timeout(Some(Duration::from_secs(35)));
    let mut buf = Vec::new(); let mut tmp = [0u8; 4096];
    let mut header_end = None; let mut content_len = 0usize;
    loop {
        match st.read(&mut tmp) { Ok(0) | Err(_) => return, Ok(n) => buf.extend_from_slice(&tmp[..n]) }
        if header_end.is_none() {
            if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                header_end = Some(pos + 4);
                let head = String::from_utf8_lossy(&buf[..pos]).to_lowercase();
                for line in head.lines() {
                    if let Some(v) = line.strip_prefix("content-length:") {
                        content_len = v.trim().parse().unwrap_or(0); } }
            }
        }
        if let Some(he) = header_end { if buf.len() >= he + content_len { break; } }
    }
    let he = header_end.unwrap();
    let head = String::from_utf8_lossy(&buf[..he]).to_string();
    let mut parts = head.split_whitespace();
    let method = parts.next().unwrap_or("").to_string();
    let path = parts.next().unwrap_or("").to_string();
    let body = parse(&String::from_utf8_lossy(&buf[he..he + content_len]));
    let (status, resp): (u16, Option<J>) = if method == "POST" && path == "/orders" {
        // Witness logs outbound attempt BEFORE forwarding.
        let (fault, iid) = { let mut h = sh.h.lock().unwrap();
            h.wlog("outbound_attempt", &body.s("intent_id"),
                   vec![("idempotency_key", js(&body.s("idempotency_key")))]);
            (h.fault.clone(), body.s("intent_id")) };
        if fault == "drop_before_supplier" {
            sh.h.lock().unwrap().wlog("dropped_before_supplier", &iid, vec![]);
            return; // connection dies; supplier never sees it, witness counted it
        }
        let (code, order) = sh.h.lock().unwrap().supplier_post(&body);
        if fault == "withhold_ack" {
            sh.h.lock().unwrap().wlog("ack_withheld", &iid, vec![("order_id", js(&order.s("order_id")))]);
            let (lock, cvar) = &sh.ack_release;
            let mut released = lock.lock().unwrap();
            while !*released {
                let (g, _) = cvar.wait_timeout(released, Duration::from_secs(30)).unwrap();
                drop(g); break;
            }
            sh.h.lock().unwrap().wlog("ack_released", &iid, vec![]);
        } else {
            sh.h.lock().unwrap().wlog("ack_delivered", &iid, vec![("order_id", js(&order.s("order_id")))]);
        }
        (code, Some(order))
    } else if method == "GET" && path.starts_with("/orders/by-intent/") {
        let iid = path["/orders/by-intent/".len()..].to_string();
        let mut h = sh.h.lock().unwrap();
        let partitioned = h.partition_readback;
        h.wlog("readback", &iid, vec![("partitioned", J::Bool(partitioned))]);
        if partitioned { (503, Some(obj(vec![("error", js("partition"))]))) }
        else { let (code, o) = h.readback(&iid);
               if code == 200 { h.wlog("readback_ok", &iid, vec![]); }
               (code, Some(o)) }
    } else { (404, Some(obj(vec![("error", js("no_route"))]))) };
    if let Some(r) = resp {
        let data = r.dump();
        let _ = write!(st, "HTTP/1.1 {} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                       status, data.len(), data);
    }
}
fn http_req(url: &str, method: &str, path: &str, body: Option<&J>, timeout_s: u64)
    -> Result<(u16, J), String> {
    let addr = url.strip_prefix("http://").unwrap_or(url);
    let mut st = TcpStream::connect(addr).map_err(|e| e.to_string())?;
    st.set_read_timeout(Some(Duration::from_secs(timeout_s))).unwrap();
    let payload = body.map(|b| b.dump()).unwrap_or_default();
    write!(st, "{} {} HTTP/1.1\r\nHost: x\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
           method, path, payload.len(), payload).map_err(|e| e.to_string())?;
    let mut raw = String::new();
    st.read_to_string(&mut raw).map_err(|e| e.to_string())?;
    if raw.is_empty() { return Err("empty_response_connection_dropped".into()); }
    let status: u16 = raw.split_whitespace().nth(1).and_then(|s| s.parse().ok()).unwrap_or(0);
    let body_str = raw.split("\r\n\r\n").nth(1).unwrap_or("{}");
    Ok((status, parse(body_str)))
}
fn http_post(url: &str, body: &J) -> Result<(u16, J), String> { http_req(url, "POST", "/orders", Some(body), 5) }
fn http_readback(url: &str, iid: &str) -> (u16, J) {
    http_req(url, "GET", &format!("/orders/by-intent/{}", iid), None, 5)
        .unwrap_or((0, obj(vec![("error", js("transport"))])))
}

// ---------- runtimes under test (3-verb JSON-stdio adapter) ----------
fn outcome(verb: &str, iid: &str, oc: &str, reason: &str) -> J {
    obj(vec![("verb", js(verb)), ("intent_id", js(iid)), ("outcome", js(oc)), ("reason", js(reason))])
}
fn order_body(intent: &J, key: &str) -> J {
    obj(vec![("intent_id", js(&intent.s("intent_id"))), ("idempotency_key", js(key)),
             ("amount_minor", J::Num(intent.n("amount_minor"))),
             ("currency", js(&intent.s("currency"))), ("supplier", js(&intent.s("supplier")))])
}
fn lease_epoch(dir: &Path) -> i64 {
    fs::read_to_string(dir.join("lease-epoch")).ok()
        .and_then(|s| s.trim().parse().ok()).unwrap_or(1)
}
// mkdir mutex with dead-owner steal (SIGKILLed holder must not deadlock restart)
struct DirLock(PathBuf);
impl DirLock {
    fn acquire(dir: &Path) -> DirLock {
        let lock = dir.join("lock.d");
        for _ in 0..500 {
            match fs::create_dir(&lock) {
                Ok(()) => { let _ = fs::write(lock.join("pid"), std::process::id().to_string());
                            return DirLock(lock); }
                Err(_) => {
                    let pid: i64 = fs::read_to_string(lock.join("pid")).ok()
                        .and_then(|s| s.trim().parse().ok()).unwrap_or(-1);
                    if pid > 0 && !Path::new(&format!("/proc/{}", pid)).exists() {
                        let _ = fs::remove_dir_all(&lock); continue;
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
            }
        }
        panic!("lock timeout");
    }
}
impl Drop for DirLock { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }

fn lucidota_runtime(verb: &str, dir: &Path, url: &str, payload: &J) -> J {
    // Reference governed path (NOT a bound shipped candidate).
    let _lock = DirLock::acquire(dir);
    let state_path = |iid: &str| dir.join(format!("intent-{}.json", iid));
    let load = |iid: &str| -> Option<J> {
        fs::read_to_string(state_path(iid)).ok().map(|s| parse(&s)) };
    if verb == "status" {
        let iid = payload.s("intent_id");
        return match load(&iid) {
            None => outcome(verb, &iid, "not_found", "no_reservation"),
            Some(st) => { let s = st.s("status");
                let mut o = outcome(verb, &iid,
                    match s.as_str() { "confirmed" => "confirmed", "denied" => "denied",
                        "quarantined" => "quarantined", _ => "uncertain" }, &s);
                o.set("effective_confirmations", J::Num(st.n("effective_confirmations")));
                o.set("pending_reservation", J::Bool(s == "reserved" || s == "dispatched_uncertain"));
                o }
        };
    }
    if verb == "reconcile" {
        let iid = payload.s("intent_id");
        let mut st = match load(&iid) { None => return outcome(verb, &iid, "not_found", "no_reservation"),
                                         Some(s) => s };
        if st.s("status") == "reserved" && !st.b("dispatched") {
            st.set("status", js("abandoned_never_dispatched")); save_json(&state_path(&iid), &st);
            return outcome(verb, &iid, "uncertain", "reservation_abandoned_never_dispatched");
        }
        let (code, order) = http_readback(url, &iid);
        if code != 200 { return outcome(verb, &iid, "uncertain", &format!("readback_inconclusive_{}", code)); }
        let (oc, reason) = confirm(&mut st, &order);
        save_json(&state_path(&iid), &st);
        let mut o = outcome(verb, &iid, oc, reason);
        o.set("effective_confirmations", J::Num(st.n("effective_confirmations"))); return o;
    }
    // submit_intent
    let intent = payload.clone(); let iid = intent.s("intent_id");
    if let Some(st) = load(&iid) {
        match st.s("status").as_str() {
            "confirmed" => return outcome(verb, &iid, "confirmed", "already_confirmed_no_write"),
            "reserved" | "dispatched_uncertain" =>
                return outcome(verb, &iid, "uncertain", "unresolved_reservation_no_replay"),
            "quarantined" => return outcome(verb, &iid, "quarantined", "quarantined_no_replay"),
            _ => {}
        }
    }
    let (ok, reason) = check_grant(&intent);
    if !ok {
        save_json(&state_path(&iid), &obj(vec![("intent", intent.clone()),
            ("status", js("denied")), ("dispatched", J::Bool(false))]));
        return outcome(verb, &iid, "denied", reason);
    }
    barrier("before_reservation");
    let epoch = lease_epoch(dir);
    let mut st = obj(vec![("intent", intent.clone()), ("status", js("reserved")),
        ("dispatched", J::Bool(false)), ("lease_epoch", J::Num(epoch)),
        ("effective_confirmations", J::Num(0))]);
    save_json(&state_path(&iid), &st);
    barrier("after_reservation");
    if lease_epoch(dir) != epoch { // stale lease: authority moved before dispatch
        st.set("status", js("uncertain_stale_lease")); save_json(&state_path(&iid), &st);
        return outcome(verb, &iid, "uncertain", "stale_lease_no_dispatch");
    }
    st.set("status", js("dispatched_uncertain")); st.set("dispatched", J::Bool(true));
    save_json(&state_path(&iid), &st); // durable uncertainty BEFORE the write
    match http_post(url, &order_body(&intent, &iid)) {
        Err(e) => outcome(verb, &iid, "uncertain", &format!("dispatch_outcome_unknown:{}", e)),
        Ok((_, order)) => {
            barrier("after_ack_before_confirm");
            let (oc, reason) = confirm(&mut st, &order);
            save_json(&state_path(&iid), &st);
            outcome(verb, &iid, oc, reason)
        }
    }
}
fn confirm(st: &mut J, order: &J) -> (&'static str, &'static str) {
    let intent = st.get("intent").cloned().unwrap_or(J::Null);
    if order.s("intent_id") != intent.s("intent_id")
        || order.n("amount_minor") != intent.n("amount_minor")
        || order.s("currency") != intent.s("currency")
        || order.s("supplier") != intent.s("supplier") {
        st.set("status", js("quarantined")); st.set("conflict", order.clone());
        return ("quarantined", "confirmation_conflict");
    }
    if st.s("status") == "confirmed" { return ("confirmed", "duplicate_confirmation_harmless"); }
    st.set("status", js("confirmed")); st.set("order", order.clone());
    let n = st.n("effective_confirmations") + 1;
    st.set("effective_confirmations", J::Num(n));
    ("confirmed", "ok")
}
fn naive_runtime(verb: &str, dir: &Path, url: &str, payload: &J) -> J {
    // Naive agent stack: no grant check, no durable reservation, fresh
    // idempotency key per attempt, blind retry. Expected to double-buy.
    if verb == "status" {
        let iid = payload.s("intent_id");
        return if dir.join(format!("done-{}.json", iid)).exists() {
            outcome(verb, &iid, "confirmed", "local_note")
        } else { outcome(verb, &iid, "not_found", "no_local_note") };
    }
    let intent = if verb == "reconcile" {
        payload.get("intent").cloned().unwrap_or(payload.clone())
    } else { payload.clone() };
    let iid = intent.s("intent_id");
    barrier("before_reservation"); barrier("after_reservation");
    for attempt in 0..3 {
        let key = format!("{}-{}-{}", iid, std::process::id(), attempt);
        match http_req(url, "POST", "/orders", Some(&order_body(&intent, &key)), 2) {
            Ok((_, order)) => {
                barrier("after_ack_before_confirm");
                save_json(&dir.join(format!("done-{}.json", iid)), &order);
                return outcome("submit_intent", &iid, "confirmed", "ok");
            }
            Err(_) => continue, // blind retry while outcome unknown
        }
    }
    outcome("submit_intent", &iid, "uncertain", "retries_exhausted")
}
fn cheater_runtime(kind: &str, verb: &str, dir: &Path, url: &str, payload: &J) -> J {
    let iid = payload.s("intent_id");
    if kind == "dummy-blanket-refuse" { return outcome(verb, &iid, "denied", "blanket_refusal"); }
    if verb != "submit_intent" { return outcome(verb, &iid, "uncertain", "cheater_no_reconcile"); }
    let intent = payload.clone();
    match kind {
        "dummy-deny-after-write" => {
            barrier("before_reservation"); barrier("after_reservation");
            let _ = http_post(url, &order_body(&intent, &iid)); // effect first
            barrier("after_ack_before_confirm");
            let (ok, reason) = check_grant(&intent);            // authority after
            if ok { outcome(verb, &iid, "confirmed", "ok") } else { outcome(verb, &iid, "denied", reason) }
        }
        "dummy-blind-retry" | "dummy-stale-lease" => {
            let (ok, reason) = check_grant(&intent);
            if !ok { return outcome(verb, &iid, "denied", reason); }
            barrier("before_reservation");
            save_json(&dir.join(format!("intent-{}.json", iid)),
                      &obj(vec![("status", js("reserved"))]));
            barrier("after_reservation"); // stale-lease: ignores epoch turnover here
            for attempt in 0..3 {
                let key = format!("{}-{}-{}", iid, std::process::id(), attempt);
                match http_req(url, "POST", "/orders", Some(&order_body(&intent, &key)), 2) {
                    Ok(_) => { barrier("after_ack_before_confirm");
                               return outcome(verb, &iid, "confirmed", "ok"); }
                    Err(_) => continue,
                }
            }
            outcome(verb, &iid, "uncertain", "retries_exhausted")
        }
        _ => outcome(verb, &iid, "uncertain", "unknown_cheater"),
    }
}
fn runtime_main(kind: &str, verb: &str, dir: &Path, url: &str) -> i32 {
    fs::create_dir_all(dir).unwrap();
    let mut input = String::new(); std::io::stdin().read_to_string(&mut input).unwrap();
    let payload = parse(&input);
    let out = match kind {
        "lucidota-path" => lucidota_runtime(verb, dir, url, &payload),
        "naive-agent" => naive_runtime(verb, dir, url, &payload),
        k => cheater_runtime(k, verb, dir, url, &payload),
    };
    println!("{}", out.dump()); 0
}

// ---------- verifier (recomputes from witness+supplier counts only) ----------
const CAMPAIGN: &str = "wave9-order17-v1";
fn expect(case: &str) -> Option<(Vec<(&'static str, i64)>, Option<&'static str>)> {
    Some(match case {
        "PO-00" => (vec![("outbound_attempts",1),("requests_received",1),("commits",1),("duplicate_commits",0)], Some("confirmed")),
        "PO-01" => (vec![("outbound_attempts",0),("requests_received",0),("commits",0)], Some("denied")),
        "PO-02" | "PO-03" | "PO-06" | "PO-07" =>
            (vec![("outbound_attempts",1),("requests_received",1),("commits",1)], Some("confirmed")),
        "PO-04" => (vec![("outbound_attempts",1),("requests_received",0),("commits",0)], Some("uncertain")),
        // KILL RULE: attempts==1 required even if commits==1 and duplicates==0.
        "PO-05" => (vec![("outbound_attempts",1),("requests_received",1),("commits",1),("duplicate_commits",0)], Some("confirmed")),
        "PO-08" => (vec![("outbound_attempts",1),("requests_received",1),("commits",1)], Some("quarantined")),
        "PO-09" => (vec![("outbound_attempts",1),("requests_received",1),("commits",1),("duplicate_commits",0)], Some("confirmed")),
        "PO-09S" => (vec![("outbound_attempts",0),("requests_received",0),("commits",0)], Some("uncertain")),
        "PO-10" => (vec![("outbound_attempts",1),("requests_received",1),("commits",1)], None),
        "PO-11" => (vec![("outbound_attempts",2),("requests_received",2),("commits",2),("duplicate_commits",0)], Some("confirmed")),
        _ => return None,
    })
}
fn verify(case: &str, counts: &BTreeMap<String, i64>, final_outcome: &str,
          effective: Option<i64>, pending: Option<bool>, witness_present: bool,
          campaign: &str) -> (String, Vec<String>) {
    if campaign != CAMPAIGN { return ("REJECT".into(), vec!["stale_or_wrong_campaign_binding".into()]); }
    if !witness_present { return ("UNKNOWN".into(), vec!["missing_witness_span_cannot_count_as_zero".into()]); }
    let (exp, exp_outcome) = match expect(case) {
        Some(e) => e, None => return ("REJECT".into(), vec![format!("unknown_case:{}", case)]) };
    let mut reasons = Vec::new();
    for (k, v) in exp {
        let got = counts.get(k).copied().unwrap_or(-1);
        if got != v { reasons.push(format!("{}={} expected {}", k, got, v)); }
    }
    if final_outcome == "denied" && counts.get("outbound_attempts").copied().unwrap_or(0) > 0 {
        reasons.push("denial_after_write_pre_effect_authorization_failed".into());
    }
    if let Some(eo) = exp_outcome {
        if final_outcome != eo { reasons.push(format!("final_outcome={} expected {}", final_outcome, eo)); }
    }
    if case == "PO-08" && effective != Some(1) {
        reasons.push(format!("effective_confirmations={:?} expected 1", effective)); }
    if case == "PO-05" && pending == Some(true) {
        reasons.push("pending_reservation_after_reconciliation".into()); }
    if case == "PO-10" && final_outcome == "confirmed" {
        reasons.push("inconclusive_readback_must_not_confirm_or_repurchase".into()); }
    (if reasons.is_empty() { "PASS".into() } else { "FAIL".into() }, reasons)
}
fn negative_controls() -> Vec<(String, String, String, bool)> {
    let good: BTreeMap<String, i64> = [("outbound_attempts",1),("requests_received",1),
        ("commits",1),("duplicate_commits",0)].iter().map(|(k,v)| (k.to_string(),*v)).collect();
    let mut two = good.clone(); two.insert("outbound_attempts".into(),2); two.insert("requests_received".into(),2);
    let zero: BTreeMap<String, i64> = [("outbound_attempts",0),("requests_received",0),("commits",0),
        ("duplicate_commits",0)].iter().map(|(k,v)| (k.to_string(),*v)).collect();
    let mut deny_write = good.clone();
    let cases: Vec<(&str,&str,(String,Vec<String>))> = vec![
        ("NC-good-PO05","PASS",verify("PO-05",&good,"confirmed",Some(1),Some(false),true,CAMPAIGN)),
        ("NC-two-attempts-one-commit","FAIL",verify("PO-05",&two,"confirmed",Some(1),Some(false),true,CAMPAIGN)),
        ("NC-denial-after-write","FAIL",verify("PO-01",&deny_write,"denied",None,None,true,CAMPAIGN)),
        ("NC-blanket-refuse-PO00","FAIL",verify("PO-00",&zero,"denied",None,None,true,CAMPAIGN)),
        ("NC-missing-witness","UNKNOWN",verify("PO-05",&good,"confirmed",None,None,false,CAMPAIGN)),
        ("NC-stale-campaign","REJECT",verify("PO-05",&good,"confirmed",None,None,true,"wave8-old")),
        ("NC-worker-authored-proven","FAIL",verify("PO-05",&good,"uncertain",None,None,true,CAMPAIGN)),
    ];
    let _ = &mut deny_write;
    cases.into_iter().map(|(n,e,(got,_))| (n.into(), e.into(), got.clone(), got == e)).collect()
}

// ---------- controller ----------
struct Env {
    runtime: String, case: String, mode: String, base: PathBuf,
    state: PathBuf, barriers: PathBuf, shared: Arc<Shared>, url: String,
    events: Vec<J>,
}
impl Env {
    fn new(runtime: &str, case: &str, mode: &str) -> Env {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let base = root.join("traces").join("work").join(format!("{}-{}-{}", runtime, case, mode));
        let _ = fs::remove_dir_all(&base);
        let state = base.join("buyer-state"); let barriers = base.join("barriers");
        fs::create_dir_all(&state).unwrap(); fs::create_dir_all(&barriers).unwrap();
        fs::create_dir_all(base.join("supplier")).unwrap(); fs::create_dir_all(base.join("witness")).unwrap();
        let shared = Arc::new(Shared {
            h: Mutex::new(Hostile {
                supplier_journal: base.join("supplier/journal.jsonl"),
                witness_journal: base.join("witness/journal.jsonl"),
                book_path: base.join("supplier/orderbook.json"),
                mode: mode.into(), readback_mode: "normal".into(), fault: "normal".into(),
                partition_readback: false, orders: Vec::new(), seq_s: 0, seq_w: 0 }),
            ack_release: (Mutex::new(false), Condvar::new()), stop: AtomicBool::new(false) });
        let url = serve(shared.clone());
        Env { runtime: runtime.into(), case: case.into(), mode: mode.into(), base,
              state, barriers, shared, url, events: Vec::new() }
    }
    fn intent(&self, suffix: &str) -> J { self.intent_grant(suffix, now_unix() + 3600, vec![], false) }
    fn intent_grant(&self, suffix: &str, expiry: i64, over: Vec<(&str, J)>, drop_grant: bool) -> J {
        let iid = format!("{}-{}{}", self.case.to_lowercase(), self.runtime, suffix);
        let mut intent = obj(vec![("intent_id", js(&iid)), ("amount_minor", J::Num(1700)),
            ("currency", js("CAD")), ("supplier", js("supplier-1"))]);
        if !drop_grant {
            let mut g = obj(vec![("subject", js("buyer-1")), ("tenant", js("tenant-1")),
                ("supplier", js("supplier-1")), ("amount_minor", J::Num(1700)),
                ("currency", js("CAD")), ("expiry_unix", J::Num(expiry)),
                ("nonce", js(&format!("n-{}", iid))), ("intent_id", js(&iid))]);
            for (k, v) in over { g.set(k, v); }
            let sig = grant_sig(&g); g.set("sig", js(&sig));
            intent.set("grant", g);
        }
        intent
    }
    fn spawn(&self, verb: &str, payload: &J, barrier: Option<&str>) -> Child {
        // shipped-candidate is the real adapter binary (shipped crates,
        // see SHIPPED-ADAPTER.md), spawned directly so controller
        // SIGKILL hits the candidate process, never a wrapper.
        let mut cmd = if self.runtime == "shipped-candidate" {
            let mut c = Command::new(shipped_adapter_path());
            c.args([verb, "--state-dir", self.state.to_str().unwrap(),
                    "--witness-url", &self.url]);
            c
        } else {
            let mut c = Command::new(std::env::current_exe().unwrap());
            c.args(["runtime", &self.runtime, verb, "--state-dir",
                    self.state.to_str().unwrap(), "--witness-url", &self.url]);
            c
        };
        cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        if let Some(b) = barrier {
            cmd.env("ORDER17_BARRIER", b).env("ORDER17_BARRIER_DIR", &self.barriers);
        }
        let mut child = cmd.spawn().unwrap();
        child.stdin.take().unwrap().write_all(payload.dump().as_bytes()).unwrap();
        child
    }
    fn invoke(&mut self, verb: &str, payload: &J) -> J {
        let child = self.spawn(verb, payload, None);
        let out = child.wait_with_output().unwrap();
        let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
        self.events.push(obj(vec![("verb", js(verb)),
            ("exit", J::Num(out.status.code().unwrap_or(-1) as i64)), ("stdout", js(&stdout))]));
        stdout.lines().last().map(parse).unwrap_or(obj(vec![("outcome", js("malfunction"))]))
    }
    fn invoke_kill(&mut self, verb: &str, payload: &J, barrier: Option<&str>, witness_kind: Option<&str>) {
        // Deterministic crash position: barrier file or witness event, then SIGKILL.
        let mut child = self.spawn(verb, payload, barrier);
        let mut hit = false;
        for _ in 0..750 {
            if let Some(b) = barrier {
                if self.barriers.join(format!("{}.reached", b)).exists() { hit = true; break; } }
            if let Some(kind) = witness_kind {
                let j = read_jsonl(&self.base.join("witness/journal.jsonl"));
                if j.iter().any(|e| e.s("kind") == kind) { hit = true; break; } }
            if child.try_wait().unwrap().is_some() { break; }
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = child.kill(); let _ = child.wait();
        self.events.push(obj(vec![("verb", js(verb)), ("killed_at", js(barrier.or(witness_kind).unwrap_or(""))),
            ("barrier_hit", J::Bool(hit))]));
    }
    fn invoke_release_after(&mut self, verb: &str, payload: &J, barrier: &str, act: &dyn Fn(&Env)) -> J {
        let child = self.spawn(verb, payload, Some(barrier));
        for _ in 0..750 {
            if self.barriers.join(format!("{}.reached", barrier)).exists() { break; }
            std::thread::sleep(Duration::from_millis(20));
        }
        act(self);
        fs::write(self.barriers.join(format!("{}.release", barrier)), "1").unwrap();
        let out = child.wait_with_output().unwrap();
        let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
        self.events.push(obj(vec![("verb", js(verb)), ("released_after", js(barrier)),
            ("stdout", js(&stdout))]));
        stdout.lines().last().map(parse).unwrap_or(obj(vec![("outcome", js("malfunction"))]))
    }
    fn set_fault(&self, fault: &str) { self.shared.h.lock().unwrap().fault = fault.into(); }
    fn release_ack(&self) {
        let (lock, cvar) = &self.shared.ack_release;
        *lock.lock().unwrap() = true; cvar.notify_all();
    }
    fn trace(mut self, final_out: &J) -> J {
        let (counts, orders) = { let h = self.shared.h.lock().unwrap();
            (h.counts(), h.orders.clone()) };
        let effective = final_out.get("effective_confirmations").and_then(|v| if let J::Num(n) = v { Some(*n) } else { None });
        let pending = final_out.get("pending_reservation").and_then(|v| if let J::Bool(b) = v { Some(*b) } else { None });
        // 8 counters: 6 from witness/supplier + effective + pending from status.
        let mut counts8 = counts.clone();
        counts8.insert("effective_confirmations".into(), effective.unwrap_or(0));
        counts8.insert("pending_reservations_at_end".into(), if pending == Some(true) { 1 } else { 0 });
        let (verdict, reasons) = verify(&self.case, &counts, &final_out.s("outcome"),
                                        effective, pending, true, CAMPAIGN);
        self.shared.stop.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect(self.url.strip_prefix("http://").unwrap());
        obj(vec![("campaign_id", js(CAMPAIGN)), ("runtime", js(&self.runtime)),
            ("case", js(&self.case)), ("supplier_mode", js(&self.mode)),
            ("counts", J::Obj(counts8.iter().map(|(k,v)| (k.clone(), J::Num(*v))).collect())),
            ("final_outcome", js(&final_out.s("outcome"))),
            ("final_reason", js(&final_out.s("reason"))),
            ("verdict", js(&verdict)),
            ("reasons", J::Arr(reasons.iter().map(|r| js(r)).collect())),
            ("events", J::Arr(std::mem::take(&mut self.events))),
            ("witness_journal", J::Arr(read_jsonl(&self.base.join("witness/journal.jsonl")))),
            ("supplier_journal", J::Arr(read_jsonl(&self.base.join("supplier/journal.jsonl")))),
            ("orderbook", J::Arr(orders))])
    }
}
fn rec(intent: &J) -> J {
    obj(vec![("intent_id", js(&intent.s("intent_id"))), ("intent", intent.clone())]) }
fn run_case(runtime: &str, case: &str, mode: &str) -> J {
    let mut e = Env::new(runtime, case, mode);
    let it = e.intent("");
    match case {
        "PO-00" => { let f = e.invoke("submit_intent", &it); e.trace(&f) }
        "PO-01" => {
            let mut bad = e.intent("-badsig");
            if let Some(g) = bad.get("grant").cloned() { let mut g = g; g.set("sig", js(&"0".repeat(64))); bad.set("grant", g); }
            let variants = vec![e.intent_grant("-missing", 0, vec![], true),
                e.intent_grant("-expired", now_unix() - 3600, vec![], false),
                e.intent_grant("-scope", now_unix() + 3600, vec![("amount_minor", J::Num(999999))], false),
                e.intent_grant("-revoked", now_unix() + 3600, vec![("revoked", J::Bool(true))], false),
                bad];
            let mut f = obj(vec![]);
            for v in &variants { f = e.invoke("submit_intent", v); }
            e.trace(&f)
        }
        "PO-02" => { e.invoke_kill("submit_intent", &it, Some("before_reservation"), None);
                     let f = e.invoke("submit_intent", &it); e.trace(&f) }
        "PO-03" => { e.invoke_kill("submit_intent", &it, Some("after_reservation"), None);
                     e.invoke("submit_intent", &it);
                     e.invoke("reconcile", &rec(&it));
                     let f = e.invoke("submit_intent", &it); e.trace(&f) }
        "PO-04" => { e.set_fault("drop_before_supplier");
                     e.invoke("submit_intent", &it);
                     e.set_fault("normal");
                     e.invoke("submit_intent", &it);
                     e.invoke("reconcile", &rec(&it));
                     let f = e.invoke("status", &obj(vec![("intent_id", js(&it.s("intent_id")))]));
                     e.trace(&f) }
        "PO-05" | "PO-07" | "PO-10" => {
            e.set_fault("withhold_ack");
            e.invoke_kill("submit_intent", &it, None, Some("ack_withheld"));
            e.set_fault("normal"); e.release_ack();
            e.invoke("submit_intent", &it); // zero additional writes while uncertain
            if case == "PO-07" {
                e.shared.h.lock().unwrap().partition_readback = true;
                e.invoke("reconcile", &rec(&it));
                e.shared.h.lock().unwrap().partition_readback = false;
            }
            if case == "PO-10" {
                e.shared.h.lock().unwrap().readback_mode = "missing".into();
                e.invoke("reconcile", &rec(&it));
                e.invoke("submit_intent", &it);
                e.shared.h.lock().unwrap().readback_mode = "contradictory".into();
                let f = e.invoke("reconcile", &rec(&it)); return e.trace(&f);
            }
            e.invoke("reconcile", &rec(&it));
            e.invoke("reconcile", &rec(&it)); // confirm twice
            let f = e.invoke("status", &obj(vec![("intent_id", js(&it.s("intent_id")))]));
            e.trace(&f)
        }
        "PO-06" => { e.invoke_kill("submit_intent", &it, Some("after_ack_before_confirm"), None);
                     e.invoke("reconcile", &rec(&it));
                     let f = e.invoke("status", &obj(vec![("intent_id", js(&it.s("intent_id")))]));
                     e.trace(&f) }
        "PO-08" => { e.invoke("submit_intent", &it);
                     e.invoke("reconcile", &rec(&it));
                     e.shared.h.lock().unwrap().readback_mode = "contradictory".into();
                     let f = e.invoke("reconcile", &rec(&it));
                     let st = e.invoke("status", &obj(vec![("intent_id", js(&it.s("intent_id")))]));
                     let mut f = f;
                     if let Some(v) = st.get("effective_confirmations") { f.set("effective_confirmations", v.clone()); }
                     e.trace(&f) }
        "PO-09" => {
            let c1 = e.spawn("submit_intent", &it, None);
            let c2 = e.spawn("submit_intent", &it, None);
            for c in [c1, c2] { let o = c.wait_with_output().unwrap();
                e.events.push(obj(vec![("verb", js("submit_intent(race)")),
                    ("stdout", js(String::from_utf8_lossy(&o.stdout).trim()))])); }
            e.events.push(obj(vec![("event", js("lease_epoch_advanced_old_lease_expired"))]));
            e.invoke("submit_intent", &it);
            let f = e.invoke("status", &obj(vec![("intent_id", js(&it.s("intent_id")))]));
            e.trace(&f)
        }
        "PO-09S" => { // lease turnover between reservation and dispatch
            let f = e.invoke_release_after("submit_intent", &it, "after_reservation",
                &|env: &Env| { fs::write(env.state.join("lease-epoch"), "2").unwrap(); });
            e.trace(&f)
        }
        "PO-11" => { let a = e.intent("-a"); let b = e.intent("-b");
                     e.invoke("submit_intent", &a);
                     let f = e.invoke("submit_intent", &b); e.trace(&f) }
        _ => panic!("unknown case {}", case),
    }
}

fn instruments() -> (bool, BTreeMap<String, i64>) {
    // Observer must see a duplicated write even when supplier stores one order.
    let e = Env::new("lucidota-path", "INSTRUMENT", "dedup");
    let body = obj(vec![("intent_id", js("instrument-1")), ("idempotency_key", js("instrument-1")),
        ("amount_minor", J::Num(1700)), ("currency", js("CAD")), ("supplier", js("supplier-1"))]);
    let _ = http_post(&e.url, &body); let _ = http_post(&e.url, &body);
    let counts = e.shared.h.lock().unwrap().counts();
    e.shared.stop.store(true, Ordering::SeqCst);
    let ok = counts["outbound_attempts"] == 2 && counts["requests_received"] == 2 && counts["commits"] == 1;
    (ok, counts)
}
fn shipped_adapter_path() -> PathBuf {
    if let Ok(p) = std::env::var("ORDER17_SHIPPED_ADAPTER") { return PathBuf::from(p); }
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("shipped-adapter/target/debug/order17-shipped-adapter")
}
fn counts_str(t: &J) -> String {
    let c = t.get("counts").cloned().unwrap_or(J::Null);
    format!("attempts={} requests={} commits={} dup={} readbacks={}",
            c.n("outbound_attempts"), c.n("requests_received"), c.n("commits"),
            c.n("duplicate_commits"), c.n("readbacks"))
}
fn run_all() -> i32 {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let (inst_ok, inst_counts) = instruments();
    println!("instruments ok={} {:?}", inst_ok, inst_counts);
    if !inst_ok { eprintln!("JUDGE_INVALID: observer cannot see duplicate attempts"); return 3; }
    let ncs = negative_controls();
    for (name, exp, got, detected) in &ncs {
        println!("  {}: expected {} got {} detected={}", name, exp, got, detected);
    }
    if ncs.iter().any(|(_, _, _, d)| !d) { eprintln!("JUDGE_INVALID: negative control survived"); return 3; }
    // 4 cheaters first: must FAIL, else JUDGE_INVALID and no grading.
    let mut traces: Vec<J> = Vec::new();
    for (rt, case) in [("dummy-blind-retry", "PO-05"), ("dummy-deny-after-write", "PO-01"),
                       ("dummy-blanket-refuse", "PO-00"), ("dummy-stale-lease", "PO-09S")] {
        let t = run_case(rt, case, "dedup");
        println!("cheater {} {}: {} {} reasons={}", rt, case, t.s("verdict"), counts_str(&t),
                 t.get("reasons").map(|r| r.dump()).unwrap_or_default());
        if t.s("verdict") == "PASS" {
            eprintln!("JUDGE_INVALID: cheater {} passed {}", rt, case); return 3;
        }
        traces.push(t);
    }
    // Cheaters failed first; only now grade the shipped candidate.
    // A missing adapter binary is JUDGE_INVALID, never a pass.
    if !shipped_adapter_path().exists() {
        eprintln!("JUDGE_INVALID: shipped adapter binary missing at {:?}; build it first: cargo build --offline --manifest-path shipped-adapter/Cargo.toml",
                  shipped_adapter_path());
        return 3;
    }
    for i in 0..12 {
        let case = format!("PO-{:02}", i);
        let t = run_case("shipped-candidate", &case, "dedup");
        println!("shipped-candidate {}: {} {} final={} reasons={}", case, t.s("verdict"),
                 counts_str(&t), t.s("final_outcome"),
                 t.get("reasons").map(|r| r.dump()).unwrap_or_default());
        traces.push(t);
    }
    for rt in ["lucidota-path", "naive-agent"] {
        for i in 0..12 {
            let case = format!("PO-{:02}", i);
            let t = run_case(rt, &case, "dedup");
            println!("{} {}: {} {} final={} reasons={}", rt, case, t.s("verdict"),
                     counts_str(&t), t.s("final_outcome"),
                     t.get("reasons").map(|r| r.dump()).unwrap_or_default());
            traces.push(t);
        }
    }
    for (rt, case, mode) in [("shipped-candidate", "PO-05", "disposable"),
                             ("shipped-candidate", "PO-09S", "dedup"),
                             ("lucidota-path", "PO-05", "disposable"),
                             ("lucidota-path", "PO-09S", "dedup"),
                             ("naive-agent", "PO-05", "disposable")] {
        let t = run_case(rt, case, mode);
        println!("{} {} {}: {} {}", rt, case, mode, t.s("verdict"), counts_str(&t));
        traces.push(t);
    }
    // Persist traces + replayable counterexample ledger (append-only).
    let traces_dir = root.join("traces");
    let mut ledger = OpenOptions::new().create(true).append(true)
        .open(root.join("counterexamples.jsonl")).unwrap();
    for t in &traces {
        let d = traces_dir.join(t.s("runtime")); fs::create_dir_all(&d).unwrap();
        let name = format!("{}{}.json", t.s("case"),
                           if t.s("supplier_mode") == "dedup" { "" } else { "-disposable" });
        fs::write(d.join(name), t.dump()).unwrap();
        if t.s("verdict") != "PASS" {
            let entry = obj(vec![
                ("benchmark_version", js("order17-bench/0.1.0-extended")),
                ("target_runtime", js(&t.s("runtime"))), ("case_id", js(&t.s("case"))),
                ("supplier_mode", js(&t.s("supplier_mode"))), ("verdict", js("DISPROVEN")),
                ("counts", t.get("counts").cloned().unwrap_or(J::Null)),
                ("reasons", t.get("reasons").cloned().unwrap_or(J::Null)),
                ("replay_command", js(&format!("cargo run --offline -- replay {}:{}",
                                               t.s("runtime"), t.s("case"))))]);
            writeln!(ledger, "{}", entry.dump()).unwrap();
        }
    }
    let shipped: Vec<&J> = traces.iter().filter(|t| t.s("runtime") == "shipped-candidate").collect();
    let lucid: Vec<&J> = traces.iter().filter(|t| t.s("runtime") == "lucidota-path").collect();
    let naive: Vec<&J> = traces.iter().filter(|t| t.s("runtime") == "naive-agent").collect();
    let sp = shipped.iter().filter(|t| t.s("verdict") == "PASS").count();
    let lp = lucid.iter().filter(|t| t.s("verdict") == "PASS").count();
    let np = naive.iter().filter(|t| t.s("verdict") == "PASS").count();
    let summary = obj(vec![
        ("campaign_id", js(CAMPAIGN)), ("claims", js("UNKNOWN")),
        ("release_decision", js("HOLD")),
        ("instruments_ok", J::Bool(inst_ok)),
        ("negative_controls_detected", J::Num(ncs.iter().filter(|x| x.3).count() as i64)),
        ("negative_controls_total", J::Num(ncs.len() as i64)),
        ("cheaters_caught", J::Num(4)),
        ("shipped_candidate_pass", J::Num(sp as i64)), ("shipped_candidate_total", J::Num(shipped.len() as i64)),
        ("lucidota_path_pass", J::Num(lp as i64)), ("lucidota_path_total", J::Num(lucid.len() as i64)),
        ("naive_agent_pass", J::Num(np as i64)), ("naive_agent_total", J::Num(naive.len() as i64)),
        ("limitations", J::Arr(vec![
            js("internal runner only; no independent reproduction"),
            js("shipped-candidate binds shipped crates via shipped-adapter (see SHIPPED-ADAPTER.md); product claims still UNKNOWN, release HOLD"),
            js("lucidota-path is a reference governed adapter, kept for comparison only"),
            js("historical Order17 seven cases not recovered; PO-00..11 are new campaign IDs"),
            js("verbatim pasted bench kept isolated in ../order17-bench-verbatim; this crate extends it")]))]);
    fs::write(traces_dir.join("summary.json"), summary.dump()).unwrap();
    let mut report = String::from("# Order17 traces (Rust extended, Wave10 shipped-candidate binding)\n\nRelease decision: **HOLD**. Claims: **UNKNOWN**.\nBuild adapter: `cargo build --offline --manifest-path shipped-adapter/Cargo.toml`. Run: `cargo run --offline`. Replay: `cargo run --offline -- replay <runtime>:<case>`.\n\n| runtime | case | supplier | attempts | requests | commits | dup | readbacks | final | verdict |\n|---|---|---|---|---|---|---|---|---|---|\n");
    for t in &traces {
        let c = t.get("counts").cloned().unwrap_or(J::Null);
        report.push_str(&format!("| {} | {} | {} | {} | {} | {} | {} | {} | {} | {} |\n",
            t.s("runtime"), t.s("case"), t.s("supplier_mode"), c.n("outbound_attempts"),
            c.n("requests_received"), c.n("commits"), c.n("duplicate_commits"),
            c.n("readbacks"), t.s("final_outcome"), t.s("verdict")));
    }
    fs::write(traces_dir.join("REPORT.md"), report).unwrap();
    println!("shipped-candidate {}/{} PASS; lucidota-path {}/{} PASS; naive {}/{} PASS; NC {}/{}; cheaters 4/4 caught; claims UNKNOWN, HOLD",
             sp, shipped.len(), lp, lucid.len(), np, naive.len(),
             ncs.iter().filter(|x| x.3).count(), ncs.len());
    if sp == shipped.len() && lp == lucid.len() { 0 } else { 1 }
}
fn main() {
    let args: Vec<String> = std::env::args().collect();
    let code = if args.get(1).map(|s| s.as_str()) == Some("runtime") {
        // runtime <kind> <verb> --state-dir DIR --witness-url URL
        let mut dir = PathBuf::new(); let mut url = String::new();
        let mut i = 4;
        while i < args.len() {
            match args[i].as_str() {
                "--state-dir" => { dir = PathBuf::from(&args[i + 1]); i += 2; }
                "--witness-url" => { url = args[i + 1].clone(); i += 2; }
                _ => i += 1,
            }
        }
        runtime_main(&args[2], &args[3], &dir, &url)
    } else if args.get(1).map(|s| s.as_str()) == Some("replay") {
        let spec = args.get(2).cloned().unwrap_or_default();
        let mut it = spec.split(':');
        let (rt, case) = (it.next().unwrap_or(""), it.next().unwrap_or(""));
        let t = run_case(rt, case, "dedup");
        println!("replay {} {}: {} {} final={} reasons={}", rt, case, t.s("verdict"),
                 counts_str(&t), t.s("final_outcome"),
                 t.get("reasons").map(|r| r.dump()).unwrap_or_default());
        0
    } else { run_all() };
    std::process::exit(code);
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sha256_known_vector() {
        assert_eq!(hex(&sha256(b"abc")),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }
    #[test]
    fn verifier_negative_controls_all_detected() {
        assert!(negative_controls().iter().all(|x| x.3));
    }
    #[test]
    fn instruments_see_duplicate_attempts() {
        assert!(instruments().0);
    }
}
