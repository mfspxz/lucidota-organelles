//! organelle-mcp: MCP stdio JSON-RPC bridge. Stdout = frames ONLY,
//! stderr = logs. Proper JSON parser (no substring dispatch): method/tool
//! names come from parsed structure, id preserved verbatim (string/number),
//! notifications get no response, malformed JSON -> -32700, unknown
//! method/tool -> -32601, promote_unverified -> -32001 forbidden.
//! evaluate_preset wires workflow_organelle::evaluate_preset for real.
//! FRAMING LOCK: NDJSON only — one JSON-RPC object per line, LF-terminated.
//! Content-Length / LSP-style header framing is NOT supported and is
//! rejected explicitly (-32700), never silently resynchronised. Frames
//! over MAX_FRAME_BYTES are rejected (-32700). Same lock as surface-mcp
//! serve_stdio (line-delimited); do not add a second framing mode.
use std::collections::BTreeMap;
use std::io::{self, BufRead, Write};
use workflow_organelle::{evaluate_preset, preset_by_id, DebtLedger, RunMetrics, Verdict};

// ---------- minimal strict JSON value ----------
#[derive(Debug, Clone, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Num(f64, String),
    Str(String),
    Arr(Vec<Json>),
    Obj(BTreeMap<String, Json>),
}
impl Json {
    pub fn get(&self, k: &str) -> Option<&Json> {
        if let Json::Obj(m) = self {
            m.get(k)
        } else {
            None
        }
    }
    pub fn as_str(&self) -> Option<&str> {
        if let Json::Str(s) = self {
            Some(s)
        } else {
            None
        }
    }
    pub fn as_u64(&self) -> Option<u64> {
        if let Json::Num(n, _) = self {
            if *n >= 0.0 && *n <= 9007199254740991.0 && n.fract() == 0.0 {
                Some(*n as u64)
            } else {
                None
            }
        } else {
            None
        }
    } // >2^53-1 not exact in f64
    pub fn render(&self) -> String {
        match self {
            Json::Null => "null".into(),
            Json::Bool(b) => b.to_string(),
            Json::Num(_, raw) => raw.clone(),
            Json::Str(s) => quote(s),
            Json::Arr(a) => format!(
                "[{}]",
                a.iter().map(|v| v.render()).collect::<Vec<_>>().join(",")
            ),
            Json::Obj(m) => format!(
                "{{{}}}",
                m.iter()
                    .map(|(k, v)| format!("{}:{}", quote(k), v.render()))
                    .collect::<Vec<_>>()
                    .join(",")
            ),
        }
    }
}
pub fn quote(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}
struct P<'a> {
    b: &'a [u8],
    i: usize,
}
impl<'a> P<'a> {
    fn ws(&mut self) {
        while self.i < self.b.len() && matches!(self.b[self.i], b' ' | b'\t' | b'\n' | b'\r') {
            self.i += 1;
        }
    }
    fn peek(&mut self) -> Result<u8, String> {
        self.ws();
        self.b.get(self.i).copied().ok_or("eof".into())
    }
    fn value(&mut self, depth: usize) -> Result<Json, String> {
        if depth > 64 {
            return Err("nesting too deep".into());
        }
        match self.peek()? {
            b'{' => {
                self.i += 1;
                let mut m = BTreeMap::new();
                if self.peek()? == b'}' {
                    self.i += 1;
                    return Ok(Json::Obj(m));
                }
                loop {
                    let k = match self.value(depth + 1)? {
                        Json::Str(s) => s,
                        _ => return Err("key not string".into()),
                    };
                    if self.peek()? != b':' {
                        return Err("expected :".into());
                    }
                    self.i += 1;
                    let v = self.value(depth + 1)?;
                    if m.insert(k, v).is_some() {
                        return Err("duplicate key".into());
                    }
                    match self.peek()? {
                        b',' => self.i += 1,
                        b'}' => {
                            self.i += 1;
                            break;
                        }
                        _ => return Err("expected ,/}".into()),
                    }
                }
                Ok(Json::Obj(m))
            }
            b'[' => {
                self.i += 1;
                let mut a = Vec::new();
                if self.peek()? == b']' {
                    self.i += 1;
                    return Ok(Json::Arr(a));
                }
                loop {
                    a.push(self.value(depth + 1)?);
                    match self.peek()? {
                        b',' => self.i += 1,
                        b']' => {
                            self.i += 1;
                            break;
                        }
                        _ => return Err("expected ,/]".into()),
                    }
                }
                Ok(Json::Arr(a))
            }
            b'"' => Ok(Json::Str(self.string()?)),
            b't' => self.lit("true", Json::Bool(true)),
            b'f' => self.lit("false", Json::Bool(false)),
            b'n' => self.lit("null", Json::Null),
            _ => self.number(),
        }
    }
    fn lit(&mut self, s: &str, v: Json) -> Result<Json, String> {
        if self.b[self.i..].starts_with(s.as_bytes()) {
            self.i += s.len();
            Ok(v)
        } else {
            Err("bad literal".into())
        }
    }
    fn number(&mut self) -> Result<Json, String> {
        // Strict JSON number grammar: -?(0|[1-9][0-9]*)(\.[0-9]+)?([eE][+-]?[0-9]+)?
        let start = self.i;
        if self.b.get(self.i) == Some(&b'-') {
            self.i += 1;
        }
        match self.b.get(self.i) {
            Some(b'0') => {
                self.i += 1;
            }
            Some(b'1'..=b'9') => {
                while matches!(self.b.get(self.i), Some(b'0'..=b'9')) {
                    self.i += 1;
                }
            }
            _ => return Err("bad number".into()),
        }
        if self.b.get(self.i) == Some(&b'.') {
            self.i += 1;
            if !matches!(self.b.get(self.i), Some(b'0'..=b'9')) {
                return Err("bad number".into());
            }
            while matches!(self.b.get(self.i), Some(b'0'..=b'9')) {
                self.i += 1;
            }
        }
        if matches!(self.b.get(self.i), Some(b'e' | b'E')) {
            self.i += 1;
            if matches!(self.b.get(self.i), Some(b'+' | b'-')) {
                self.i += 1;
            }
            if !matches!(self.b.get(self.i), Some(b'0'..=b'9')) {
                return Err("bad number".into());
            }
            while matches!(self.b.get(self.i), Some(b'0'..=b'9')) {
                self.i += 1;
            }
        }
        let raw = std::str::from_utf8(&self.b[start..self.i])
            .map_err(|_| "utf8")?
            .to_string();
        let n: f64 = raw.parse().map_err(|_| "bad number".to_string())?;
        if !n.is_finite() {
            return Err("non-finite".into());
        }
        Ok(Json::Num(n, raw))
    }
    fn string(&mut self) -> Result<String, String> {
        if self.peek()? != b'"' {
            return Err("expected string".into());
        }
        self.i += 1;
        let mut s = String::new();
        loop {
            let c = *self.b.get(self.i).ok_or("unterminated string")?;
            self.i += 1;
            match c {
                b'"' => break,
                b'\\' => {
                    let e = *self.b.get(self.i).ok_or("bad escape")?;
                    self.i += 1;
                    match e {
                        b'"' => s.push('"'),
                        b'\\' => s.push('\\'),
                        b'/' => s.push('/'),
                        b'n' => s.push('\n'),
                        b'r' => s.push('\r'),
                        b't' => s.push('\t'),
                        b'b' => s.push('\u{8}'),
                        b'f' => s.push('\u{c}'),
                        b'u' => {
                            let h = std::str::from_utf8(
                                self.b.get(self.i..self.i + 4).ok_or("bad \\u")?,
                            )
                            .map_err(|_| "utf8")?;
                            let cp = u32::from_str_radix(h, 16).map_err(|_| "bad \\u")?;
                            self.i += 4;
                            if (0xD800..0xDC00).contains(&cp) {
                                // High surrogate: require \uDC00-\uDFFF pair.
                                if self.b.get(self.i..self.i + 2) != Some(b"\\u".as_slice()) {
                                    return Err("lone surrogate".into());
                                }
                                let h2 = std::str::from_utf8(
                                    self.b.get(self.i + 2..self.i + 6).ok_or("bad \\u")?,
                                )
                                .map_err(|_| "utf8")?;
                                let lo = u32::from_str_radix(h2, 16).map_err(|_| "bad \\u")?;
                                if !(0xDC00..0xE000).contains(&lo) {
                                    return Err("lone surrogate".into());
                                }
                                self.i += 6;
                                let c = 0x10000 + ((cp - 0xD800) << 10) + (lo - 0xDC00);
                                s.push(char::from_u32(c).ok_or("bad \\u")?);
                            } else if (0xDC00..0xE000).contains(&cp) {
                                return Err("lone surrogate".into());
                            } else {
                                s.push(char::from_u32(cp).ok_or("bad \\u")?);
                            }
                        }
                        _ => return Err("bad escape".into()),
                    }
                }
                c if c < 0x20 => return Err("raw control char in string".into()),
                _ => {
                    // copy full utf8 char
                    let mut end = self.i;
                    while end < self.b.len() && (self.b[end] & 0xC0) == 0x80 {
                        end += 1;
                    }
                    s.push_str(std::str::from_utf8(&self.b[self.i - 1..end]).map_err(|_| "utf8")?);
                    self.i = end;
                }
            }
        }
        Ok(s)
    }
}
pub fn parse(line: &str) -> Result<Json, String> {
    let mut p = P {
        b: line.as_bytes(),
        i: 0,
    };
    let v = p.value(0)?;
    p.ws();
    if p.i != p.b.len() {
        return Err("trailing bytes".into());
    }
    Ok(v)
}

// ---------- dispatch ----------
pub fn err(id: &Json, code: i64, msg: &str) -> String {
    format!(
        "{{\"jsonrpc\":\"2.0\",\"id\":{},\"error\":{{\"code\":{},\"message\":{}}}}}",
        id.render(),
        code,
        quote(msg)
    )
}
pub fn ok(id: &Json, result: String) -> String {
    format!(
        "{{\"jsonrpc\":\"2.0\",\"id\":{},\"result\":{}}}",
        id.render(),
        result
    )
}
pub fn handle(req: &Json) -> Option<String> {
    let id = req.get("id").cloned();
    let method = req.get("method").and_then(|m| m.as_str()).unwrap_or("");
    // notification: no id -> no response (except none here mutate state)
    let id = id?;
    if req.get("jsonrpc").and_then(|v| v.as_str()) != Some("2.0") {
        return Some(err(&id, -32600, "invalid request: jsonrpc must be 2.0"));
    }
    match method {
        "initialize" => Some(ok(&id, "{\"protocolVersion\":\"2025-06-18\",\"capabilities\":{\"tools\":{}},\"serverInfo\":{\"name\":\"organelle-mcp\",\"version\":\"0.1.0\"}}".into())),
        "ping" => Some(ok(&id, "{}".into())),
        "tools/list" => Some(ok(&id, "{\"tools\":[{\"name\":\"evaluate_preset\",\"description\":\"Evaluate DialPresetV1 against run metrics; deterministic judge only\",\"inputSchema\":{\"type\":\"object\",\"properties\":{\"preset_id\":{\"type\":\"string\"},\"calls_used\":{\"type\":\"integer\"},\"depth_used\":{\"type\":\"integer\"},\"test_receipts\":{\"type\":\"integer\"},\"ratchet_cases\":{\"type\":\"integer\"},\"unknowns\":{\"type\":\"integer\"},\"unverified_backends\":{\"type\":\"integer\"},\"distilled\":{\"type\":\"integer\"},\"total_items\":{\"type\":\"integer\"}},\"required\":[\"preset_id\",\"depth_used\",\"calls_used\",\"wall_ms\",\"tokens_used\",\"test_receipts\",\"ratchet_cases\",\"unknowns\",\"unverified_backends\",\"distilled\",\"total_items\"]}},{\"name\":\"preset_list\",\"description\":\"List preset ids\",\"inputSchema\":{\"type\":\"object\"}}]}".into())),
        "tools/call" => {
            let params = req.get("params").cloned().unwrap_or(Json::Null);
            let name = params.get("name").and_then(|v| v.as_str()).unwrap_or("");
            let args = params.get("arguments").cloned().unwrap_or(Json::Null);
            match name {
                "promote_unverified" => Some(err(&id, -32001, "FORBIDDEN: deterministic judge only; UNKNOWN never promoted via MCP")),
                "preset_list" => {
                    let ids: Vec<String> = workflow_organelle::PRESETS_V1.iter().map(|p| quote(p.id)).collect();
                    Some(ok(&id, format!("{{\"content\":[{{\"type\":\"text\",\"text\":{}}}],\"isError\":false}}", quote(&ids.join(",")))))
                }
                "evaluate_preset" => {
                    let pid = args.get("preset_id").and_then(|v| v.as_str()).unwrap_or("");
                    match preset_by_id(pid) {
                        Err(_) => Some(err(&id, -32602, &format!("unknown preset_id {pid}"))),
                        Ok(preset) => {
                            // Missing/invalid metrics must not default to 0
                            // (0 unknowns/calls laundered into PASS).
                            let keys = ["depth_used","calls_used","wall_ms","tokens_used","test_receipts","ratchet_cases","unknowns","unverified_backends","distilled","total_items"];
                            let mut vals = [0u64; 10];
                            for (i, k) in keys.iter().enumerate() {
                                match args.get(k).and_then(|v| v.as_u64()) {
                                    Some(v) => vals[i] = v,
                                    None => return Some(err(&id, -32602, &format!("missing/invalid metric {k}"))),
                                }
                            }
                            if vals[0] > u32::MAX as u64 || vals[4] > u32::MAX as u64 || vals[5] > u32::MAX as u64 {
                                return Some(err(&id, -32602, "metric exceeds u32 range"));
                            }
                            let m = RunMetrics { depth_used: vals[0] as u32, calls_used: vals[1],
                                wall_ms: vals[2], tokens_used: vals[3],
                                test_receipts: vals[4] as u32, ratchet_cases: vals[5] as u32,
                                debt: DebtLedger { unknowns: vals[6], unverified_backends: vals[7], ..Default::default() },
                                distilled: vals[8], total_items: vals[9] };
                            let ev = evaluate_preset(preset, &m);
                            let verdict = match ev.verdict { Verdict::Pass => "PASS", Verdict::Fail => "FAIL", Verdict::Quarantined => "QUARANTINED" };
                            let reasons = ev.reasons.join("; ");
                            Some(ok(&id, format!("{{\"content\":[{{\"type\":\"text\",\"text\":{}}}],\"isError\":false,\"verdict\":{},\"preset_id\":{},\"schema_identity\":{}}}",
                                quote(&format!("{verdict} {reasons}")), quote(verdict), quote(pid),
                                quote(&receipt_choke::hex(&ev.schema_identity)))))
                        }
                    }
                }
                _ => Some(err(&id, -32601, &format!("tool not found: {name}"))),
            }
        }
        _ => Some(err(&id, -32601, &format!("method not found: {method}"))),
    }
}
/// Hard frame cap; oversized or header-framed input fails closed.
pub const MAX_FRAME_BYTES: usize = 1_048_576;
pub fn frame_reject(line: &str) -> Option<&'static str> {
    let t = line.trim_start();
    if t.len() >= 15 && t[..15].eq_ignore_ascii_case("content-length:") {
        return Some("Content-Length framing unsupported: NDJSON only");
    }
    if line.len() > MAX_FRAME_BYTES {
        return Some("frame exceeds MAX_FRAME_BYTES");
    }
    None
}

/// Serve NDJSON JSON-RPC frames from `input` to `output` until EOF.
/// Public consumer entry point: embedders drive the same dispatch the
/// `organelle-mcp` binary uses; stdout framing rules are unchanged.
pub fn serve<R: BufRead, W: Write>(input: R, mut output: W) -> io::Result<()> {
    for line in input.lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        eprintln!("[organelle-mcp] frame_bytes={}", line.len());
        let resp = match frame_reject(&line) {
            Some(msg) => Some(err(&Json::Null, -32700, msg)),
            None => match parse(&line) {
                Err(e) => Some(err(&Json::Null, -32700, &format!("parse error: {e}"))),
                Ok(req) => handle(&req),
            },
        };
        if let Some(r) = resp {
            writeln!(output, "{r}")?;
            output.flush()?;
        }
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn substring_injection_does_not_dispatch() {
        // tool name inside a string argument must NOT trigger promote path
        let req = parse(r#"{"jsonrpc":"2.0","id":"abc","method":"tools/call","params":{"name":"evaluate_preset","arguments":{"preset_id":"forge","note":"\"name\":\"promote_unverified\""}}}"#).unwrap();
        let r = handle(&req).unwrap();
        assert!(r.contains("\"id\":\"abc\""), "{r}");
        assert!(!r.contains("-32001"), "{r}");
    }
    #[test]
    fn promote_forbidden_and_notification_silent() {
        let req = parse(r#"{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"promote_unverified"}}"#).unwrap();
        assert!(handle(&req).unwrap().contains("-32001"));
        let n = parse(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).unwrap();
        assert!(handle(&n).is_none());
        assert!(parse("{bad").is_err());
        assert!(parse(r#"{"a":1} trailing"#).is_err());
    }
    #[test]
    fn framing_lock_ndjson_only() {
        assert!(frame_reject(r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#).is_none());
        assert!(frame_reject("Content-Length: 42").is_some());
        assert!(frame_reject("content-length:42").is_some());
        assert!(frame_reject(&"x".repeat(MAX_FRAME_BYTES + 1)).is_some());
        assert!(frame_reject(&"x".repeat(MAX_FRAME_BYTES)).is_none());
    }
}
