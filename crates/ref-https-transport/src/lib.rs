//! org-026 — Reference organelle: https-transport (codon `ht`).
//!
//! The estate's production HTTPS client surface (GAP-01 in the
//! 2026-11-22 decomposition map: nine scoped softwares re-implement
//! HTTPS transport today — curl subprocesses, per-system reqwest/ureq
//! wiring, Workers `fetch`).  `ref-http-fetch` (org-014) is the
//! contract and refuses HTTPS in its reference client; this crate is
//! the production transport behind that contract's shape.
//!
//! One request/response API over two backends:
//!
//! * **Native** — `ureq` 3 with its rustls backend and the platform
//!   verifier (OS root store — the trust decision curl/urllib make).
//!   No native-tls, no openssl, anywhere in the graph.  Blocking.
//!   (ureq 3, not 2: ureq 2 sends absolute-form request targets
//!   inside CONNECT tunnels, which strict proxies reject — see
//!   `Cargo.toml`.)
//! * **`wasm32-unknown-unknown`** — the host `fetch` API (Workers /
//!   browser) via web-sys.  Fetch is promise-based, so on wasm the
//!   transport is [`send_async`]; the blocking entry point returns an
//!   honest error there instead of pretending to block.
//!
//! Honest status mapping: an HTTP response is data, whatever its
//! status.  `send` returns `Ok(HttpsResponse)` for a 404 or a 500
//! exactly as for a 200; [`TransportError`] is reserved for failures
//! where no response exists (bad URL, refused scheme, DNS, TLS,
//! timeout, connection).  Callers that want `--fail` semantics check
//! `response.status` themselves.
//!
//! HTTPS only by default.  Plain `http://` is refused unless the
//! request sets `allow_http` (local fixtures, dev servers) — the
//! refusal happens before any socket or fetch call.
//!
//! The native backend honours the standard proxy env vars
//! (`HTTPS_PROXY` / `HTTP_PROXY`, bypassed per `NO_PROXY`) the way
//! curl and urllib do; some sandboxes have no direct egress at all.
//!
//! Redirects follow the backend default (ureq 3: up to 5; host fetch:
//! `redirect: follow`).  Response bodies are capped at
//! `max_bytes`; the cap sets `truncated` rather than erroring, so a
//! caller can distinguish a cut body from a failed transfer.

#[cfg(feature = "organelle")]
use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
#[cfg(feature = "organelle")]
use organelle_manifest::{
    Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
    MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
};
#[cfg(feature = "organelle")]
use serde_json::Value;
use std::fmt;
#[cfg(feature = "organelle")]
use std::sync::Arc;

pub const DEFAULT_TIMEOUT_MS: u64 = 30_000;
pub const DEFAULT_MAX_BYTES: usize = 1_048_576;

/// Wave157: extended invisible set (variation selectors incl.
/// supplement, tag chars, Hangul fillers, grapheme joiner, braille
/// blank, ...) leaked through error echoes / identity checks;
/// truncation is marked with U+2026.
pub(crate) fn invisible(c: char) -> bool {
    c.is_control()
        || matches!(c,
            '\u{00ad}' | '\u{034f}' | '\u{061c}' | '\u{115f}' | '\u{1160}'
            | '\u{17b4}' | '\u{17b5}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
            | '\u{2028}' | '\u{2029}' | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}' | '\u{2800}' | '\u{3164}'
            | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}'
            | '\u{e0001}' | '\u{e0020}'..='\u{e007f}' | '\u{e0100}'..='\u{e01ef}')
}

pub(crate) fn echo(s: &str) -> String {
    let mut out: String = s
        .chars()
        .take(64)
        .map(|c| if invisible(c) { '?' } else { c })
        .collect();
    if s.chars().count() > 64 {
        out.push('\u{2026}');
    }
    out
}

/// Bounded URL echo with any userinfo redacted: an error must
/// never carry a URL password into logs/receipts.
pub(crate) fn echo_url(url: &str) -> String {
    let redacted = match url.split_once("://") {
        Some((scheme, rest)) => {
            let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
            let authority = &rest[..authority_end];
            match authority.rfind('@') {
                Some(at) => format!(
                    "{scheme}://***@{}{}",
                    &authority[at + 1..],
                    &rest[authority_end..]
                ),
                None => url.to_string(),
            }
        }
        None => url.to_string(),
    };
    echo(&redacted)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Get,
    Head,
    Post,
    Put,
    Patch,
    Delete,
}

impl Method {
    pub fn as_str(&self) -> &'static str {
        match self {
            Method::Get => "GET",
            Method::Head => "HEAD",
            Method::Post => "POST",
            Method::Put => "PUT",
            Method::Patch => "PATCH",
            Method::Delete => "DELETE",
        }
    }

    pub fn parse(s: &str) -> Result<Method, TransportError> {
        match s.to_ascii_uppercase().as_str() {
            "GET" => Ok(Method::Get),
            "HEAD" => Ok(Method::Head),
            "POST" => Ok(Method::Post),
            "PUT" => Ok(Method::Put),
            "PATCH" => Ok(Method::Patch),
            "DELETE" => Ok(Method::Delete),
            other => Err(TransportError::InvalidRequest(format!(
                "unsupported method {}",
                echo(other)
            ))),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpsRequest {
    pub method: Method,
    pub url: String,
    /// Ordered (name, value) pairs; duplicates are sent as given.
    pub headers: Vec<(String, String)>,
    pub body: Option<Vec<u8>>,
    /// Whole-transfer timeout.  Native: ureq agent timeout.
    /// Wasm: AbortController deadline.
    pub timeout_ms: u64,
    /// Response body cap; excess sets `truncated` on the response.
    pub max_bytes: usize,
    /// Permit plain `http://` (local fixtures / dev only).
    pub allow_http: bool,
    /// Permit literal private/loopback/link-local/metadata hosts
    /// (SSRF guard, row 24). Default false: `169.254.169.254`,
    /// RFC1918, loopback and `localhost` are refused in `validate`
    /// before any socket. `allow_http` (local fixtures) implies this.
    /// Hostnames resolving to private addresses (DNS rebinding) and
    /// redirect targets are NOT covered — the backend follows
    /// redirects internally; that residual is caller-owned and named
    /// here rather than implied away.
    pub allow_private_hosts: bool,
}

impl HttpsRequest {
    pub fn new(method: Method, url: impl Into<String>) -> Self {
        HttpsRequest {
            method,
            url: url.into(),
            headers: vec![],
            body: None,
            timeout_ms: DEFAULT_TIMEOUT_MS,
            max_bytes: DEFAULT_MAX_BYTES,
            allow_http: false,
            allow_private_hosts: false,
        }
    }

    pub fn get(url: impl Into<String>) -> Self {
        Self::new(Method::Get, url)
    }

    pub fn header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.headers.push((name.into(), value.into()));
        self
    }

    pub fn body(mut self, body: impl Into<Vec<u8>>) -> Self {
        self.body = Some(body.into());
        self
    }

    pub fn timeout_ms(mut self, ms: u64) -> Self {
        self.timeout_ms = ms;
        self
    }

    pub fn max_bytes(mut self, n: usize) -> Self {
        self.max_bytes = n;
        self
    }

    pub fn allow_http(mut self, yes: bool) -> Self {
        self.allow_http = yes;
        self
    }

    pub fn allow_private_hosts(mut self, yes: bool) -> Self {
        self.allow_private_hosts = yes;
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpsResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    /// True when the body hit `max_bytes` and was cut.
    pub truncated: bool,
}

impl HttpsResponse {
    pub fn body_text_lossy(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    pub fn is_success(&self) -> bool {
        (200..300).contains(&self.status)
    }

    /// Truncation, unignorable (row 24): the body, or an error naming
    /// the cut. Callers consuming a body as complete use this instead
    /// of reading `body` and forgetting `truncated`.
    pub fn require_complete(self) -> Result<Vec<u8>, TransportError> {
        if self.truncated {
            Err(TransportError::InvalidRequest(format!(
                "response body truncated at {} bytes; refusing to present as complete",
                self.body.len()
            )))
        } else {
            Ok(self.body)
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransportError {
    /// Malformed request (bad method, empty host, …).
    InvalidRequest(String),
    /// Plain http:// without `allow_http`.
    InsecureScheme(String),
    Timeout,
    Tls(String),
    Network(String),
    /// The backend cannot serve this call shape on this target
    /// (e.g. blocking send on wasm32).
    Unsupported(String),
}

impl fmt::Display for TransportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TransportError::InvalidRequest(m) => write!(f, "https-transport: invalid request: {m}"),
            TransportError::InsecureScheme(u) => {
                write!(
                    f,
                    "https-transport: refusing plain http (allow_http not set): {u}"
                )
            }
            TransportError::Timeout => write!(f, "https-transport: timeout"),
            TransportError::Tls(m) => write!(f, "https-transport: TLS failure: {m}"),
            TransportError::Network(m) => write!(f, "https-transport: network failure: {m}"),
            TransportError::Unsupported(m) => write!(f, "https-transport: unsupported: {m}"),
        }
    }
}

impl std::error::Error for TransportError {}

/// Validate scheme + host before any backend is touched.  Returns the
/// lowercased scheme on success.
pub fn validate(req: &HttpsRequest) -> Result<String, TransportError> {
    // Wave122: whitespace/control/backslash anywhere in the URL is
    // authority confusion (WHATWG parsing strips tabs/newlines and
    // treats '\\' as '/' for special schemes, so
    // https://127.0.0.1\\@example.com/ is loopback to the backend
    // while a '/'-split authority reads example.com) or request
    // smuggling. Refuse before any parsing.
    if req
        .url
        .chars()
        .any(|c| c.is_control() || c == ' ' || c == '\\' || invisible(c))
    {
        return Err(TransportError::InvalidRequest(
            "url contains whitespace/control/backslash/invisible".to_string(),
        ));
    }
    // Wave157: dispatch ignored req.body for GET/HEAD/DELETE — a
    // body the caller set was silently never sent.
    if req.body.is_some() && matches!(req.method, Method::Get | Method::Head | Method::Delete) {
        return Err(TransportError::InvalidRequest(format!(
            "body must not be set for {} requests (it would not be sent)",
            req.method.as_str()
        )));
    }
    let (scheme, rest) = req.url.split_once("://").ok_or_else(|| {
        TransportError::InvalidRequest(format!("url has no scheme: {}", echo_url(&req.url)))
    })?;
    let scheme = scheme.to_ascii_lowercase();
    match scheme.as_str() {
        "https" => {}
        "http" if req.allow_http => {}
        "http" => return Err(TransportError::InsecureScheme(echo_url(&req.url))),
        other => {
            return Err(TransportError::InvalidRequest(format!(
                "unsupported scheme {}",
                echo(other)
            )))
        }
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    // Strip userinfo; keep IPv6 brackets' contents. Wave122: the
    // authority shape itself is validated — bracket must close and
    // hold a real IPv6 literal, tail must be empty or a canonical
    // port, host labels must be non-empty (single trailing root
    // dot allowed). Previously all of these passed validate() and
    // were reinterpreted or failed only in the backend.
    let hostport = authority.rsplit('@').next().unwrap_or("");
    let parse_port = |s: &str| -> Result<(), TransportError> {
        if s.is_empty()
            || (s.len() > 1 && s.starts_with('0'))
            || !s.bytes().all(|b| b.is_ascii_digit())
        {
            return Err(TransportError::InvalidRequest(format!(
                "bad port in url: {}",
                echo_url(&req.url)
            )));
        }
        match s.parse::<u32>() {
            Ok(1..=65535) => Ok(()),
            _ => Err(TransportError::InvalidRequest(format!(
                "bad port in url: {}",
                echo_url(&req.url)
            ))),
        }
    };
    let host: &str = if let Some(after_bracket) = hostport.strip_prefix('[') {
        let close = after_bracket.find(']').ok_or_else(|| {
            TransportError::InvalidRequest(format!(
                "unterminated IPv6 host in url: {}",
                echo_url(&req.url)
            ))
        })?;
        let host = &after_bracket[..close];
        if host.parse::<std::net::Ipv6Addr>().is_err() {
            return Err(TransportError::InvalidRequest(format!(
                "bad IPv6 host in url: {}",
                echo_url(&req.url)
            )));
        }
        let tail = &after_bracket[close + 1..];
        if !tail.is_empty() {
            match tail.strip_prefix(':') {
                Some(port) => parse_port(port)?,
                None => {
                    return Err(TransportError::InvalidRequest(format!(
                        "bad authority in url: {}",
                        echo_url(&req.url)
                    )))
                }
            }
        }
        host
    } else {
        let (host, port) = match hostport.rfind(':') {
            Some(i) => (&hostport[..i], Some(&hostport[i + 1..])),
            None => (hostport, None),
        };
        if let Some(port) = port {
            parse_port(port)?;
        }
        // Empty labels (example..com, leading dot) are not hosts;
        // one trailing root dot is canonical.
        let labels_host = host.strip_suffix('.').unwrap_or(host);
        // Wave157: percent-encoded / non-ASCII / underscore /
        // hyphen-edge labels are decoded or mapped by WHATWG URL
        // parsers (wasm fetch), so validate classified a different
        // host than the backend connects to.
        if labels_host.is_empty()
            || labels_host.split('.').any(|l| {
                l.is_empty()
                    || l.len() > 63
                    || l.starts_with('-')
                    || l.ends_with('-')
                    || !l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
            })
            || host.len() > 253
        {
            return Err(TransportError::InvalidRequest(format!(
                "bad host in url: {}",
                echo_url(&req.url)
            )));
        }
        host
    };
    if host.is_empty() {
        return Err(TransportError::InvalidRequest(format!(
            "url has no host: {}",
            echo_url(&req.url)
        )));
    }
    // SSRF guard (row 24): literal private/loopback/link-local/
    // metadata hosts refused unless explicitly allowed. allow_http
    // is the local-fixture opt-in and implies it.
    if !req.allow_private_hosts && !req.allow_http && is_private_host(host) {
        return Err(TransportError::InvalidRequest(format!(
            "refusing private/loopback/metadata host {} (allow_private_hosts not set)",
            echo(host)
        )));
    }
    // Header injection: CRLF in a name or value is request
    // smuggling. Wave122: names must be RFC 9110 tokens (non-token
    // punctuation was accepted), values must not carry C0/DEL
    // controls other than HTAB, and the header count/size is
    // capped like the response side.
    if req.headers.len() > 512 {
        return Err(TransportError::InvalidRequest(
            "too many headers (max 512)".to_string(),
        ));
    }
    for (name, value) in &req.headers {
        let token = !name.is_empty()
            && name.len() <= 256
            && name.bytes().all(|b| {
                b.is_ascii_alphanumeric()
                    || matches!(
                        b,
                        b'!' | b'#'
                            | b'$'
                            | b'%'
                            | b'&'
                            | b'\''
                            | b'*'
                            | b'+'
                            | b'-'
                            | b'.'
                            | b'^'
                            | b'_'
                            | b'`'
                            | b'|'
                            | b'~'
                    )
            });
        if !token
            || value.len() > 65_536
            || value.bytes().any(|b| (b < 0x20 && b != b'\t') || b == 0x7f)
            || value.chars().any(|c| c != '\t' && invisible(c))
        {
            return Err(TransportError::InvalidRequest(format!(
                "invalid header {}",
                echo(name)
            )));
        }
    }
    Ok(scheme)
}

/// Literal-host SSRF classification: loopback, RFC1918, link-local
/// (incl. cloud metadata 169.254.169.254), unspecified, CGNAT,
/// IPv6 loopback/ULA/link-local, and `localhost` names. Non-literal
/// hostnames return false — resolution is the backend's, and DNS
/// rebinding stays a named residual (see `allow_private_hosts`).
/// Decode inet_aton-style numeric IPv4 forms: 1-4 dot parts, each
/// decimal, octal (leading 0), or hex (0x). Returns None for ordinary
/// hostnames (any part non-numeric) so DNS names are unaffected.
fn parse_numeric_ipv4(h: &str) -> Option<std::net::Ipv4Addr> {
    let parts: Vec<&str> = h.split('.').collect();
    if parts.is_empty() || parts.len() > 4 {
        return None;
    }
    let mut vals: Vec<u64> = Vec::new();
    for part in &parts {
        if part.is_empty() {
            return None;
        }
        let v = if let Some(hex) = part.strip_prefix("0x").or_else(|| part.strip_prefix("0X")) {
            u64::from_str_radix(hex, 16).ok()?
        } else if part.len() > 1 && part.starts_with('0') {
            u64::from_str_radix(part, 8).ok()?
        } else if part.bytes().all(|b| b.is_ascii_digit()) {
            part.parse::<u64>().ok()?
        } else {
            return None;
        };
        vals.push(v);
    }
    // inet_aton: last part fills the remaining bytes.
    let n = vals.len();
    for (i, v) in vals.iter().enumerate() {
        let max = if i + 1 == n {
            (1u64 << (8 * (5 - n))) - 1
        } else {
            255
        };
        if *v > max {
            return None;
        }
    }
    let mut addr: u32 = 0;
    for (i, v) in vals.iter().enumerate() {
        if i + 1 == n {
            addr |= *v as u32;
        } else {
            addr |= (*v as u32) << (8 * (3 - i));
        }
    }
    Some(std::net::Ipv4Addr::from(addr))
}

pub fn is_private_host(host: &str) -> bool {
    let h = host.trim_end_matches('.').to_ascii_lowercase();
    if h == "localhost" || h.ends_with(".localhost") {
        return true;
    }
    if let Ok(ip) = h.parse::<std::net::Ipv4Addr>() {
        let o = ip.octets();
        return ip.is_loopback()
            || ip.is_private()
            || ip.is_link_local()
            || ip.is_unspecified()
            || o[0] == 0
            || (o[0] == 100 && (64..128).contains(&o[1])); // CGNAT 100.64/10
    }
    // NIM-296 row 24: inet_aton numeric forms (2130706433, 0x7f000001,
    // 0177.0.0.1, 127.1) resolve to loopback in many resolvers but do
    // not parse as Ipv4Addr. Decode them and classify the result.
    if let Some(ip) = parse_numeric_ipv4(&h) {
        let o = ip.octets();
        return ip.is_loopback()
            || ip.is_private()
            || ip.is_link_local()
            || ip.is_unspecified()
            || o[0] == 0
            || (o[0] == 100 && (64..128).contains(&o[1]));
    }
    if let Ok(ip) = h.parse::<std::net::Ipv6Addr>() {
        let seg = ip.segments();
        // Wave122: IPv4-mapped (::ffff:a.b.c.d), IPv4-compatible
        // (::a.b.c.d) and NAT64 well-known-prefix (64:ff9b::a.b.c.d)
        // forms classify by their embedded IPv4 address; they were
        // classified public regardless of the embedded host.
        // Wave157: local-use NAT64 (64:ff9b:1::/48) embeds the IPv4
        // in the last 32 bits like the well-known prefix; 6to4
        // (2002::/16) embeds it in segments 1-2.
        let has_embedded = (seg[..5] == [0, 0, 0, 0, 0] && seg[5] == 0xffff)
            || (seg[..6] == [0, 0, 0, 0, 0, 0] && seg[6] != 0)
            || seg[..6] == [0x64, 0xff9b, 0, 0, 0, 0]
            || seg[..3] == [0x64, 0xff9b, 0x1];
        let embedded = if seg[0] == 0x2002 {
            Some(std::net::Ipv4Addr::new(
                (seg[1] >> 8) as u8,
                seg[1] as u8,
                (seg[2] >> 8) as u8,
                seg[2] as u8,
            ))
        } else {
            has_embedded.then(|| {
                std::net::Ipv4Addr::new(
                    (seg[6] >> 8) as u8,
                    seg[6] as u8,
                    (seg[7] >> 8) as u8,
                    seg[7] as u8,
                )
            })
        };
        if let Some(v4) = embedded {
            let o = v4.octets();
            return v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_unspecified()
                || o[0] == 0
                || (o[0] == 100 && (64..128).contains(&o[1]));
        }
        return ip.is_loopback()
            || ip.is_unspecified()
            || (seg[0] & 0xfe00) == 0xfc00 // ULA fc00::/7
            || (seg[0] & 0xffc0) == 0xfe80; // link-local fe80::/10
    }
    false
}

/// The transport trait: one implementation per platform, chosen by
/// [`HostTransport`].  Custom implementations (fixtures, recorders)
/// plug in here.
pub trait HttpsTransport {
    fn send(&self, req: &HttpsRequest) -> Result<HttpsResponse, TransportError>;
}

/// The platform default transport: ureq/rustls on native targets.
pub struct HostTransport;

impl HttpsTransport for HostTransport {
    fn send(&self, req: &HttpsRequest) -> Result<HttpsResponse, TransportError> {
        send_blocking(req)
    }
}

/// Blocking send on the platform default transport.
pub fn send_blocking(req: &HttpsRequest) -> Result<HttpsResponse, TransportError> {
    validate(req)?;
    #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
    {
        Err(TransportError::Unsupported(
            "blocking send on wasm32; use send_async (host fetch is promise-based)".to_string(),
        ))
    }
    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    {
        native::send(req)
    }
}

/// Async send.  On wasm32 this is the host `fetch`.  On native targets
/// it delegates to the blocking client (documented: the future runs
/// the blocking call on the caller's executor — spawn it on a blocking
/// pool if that matters).
pub async fn send_async(req: &HttpsRequest) -> Result<HttpsResponse, TransportError> {
    validate(req)?;
    #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
    {
        wasm::send(req).await
    }
    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    {
        send_blocking(req)
    }
}

// ---------------------------------------------------------------------
// Streaming sends.  The same contract, split at the response head:
// status + headers arrive as data (any HTTP status is `Ok`; `Err`
// means no response exists), and the body follows as chunks, yielded
// as they arrive.  The request's `max_bytes` bounds the total body
// bytes a stream yields — the same cap the whole-body send truncates
// at; a stream that reaches the cap simply ends.  The request's
// `timeout_ms` bounds the wait for the response head only: the
// reference behavior (the JS router's fetch) clears its abort timer
// the moment headers land, and a stream's body may legitimately
// outlive the head deadline.
// ---------------------------------------------------------------------

/// One body chunk (or the body's mid-flight failure).
pub type ChunkItem = Result<Vec<u8>, TransportError>;

/// A chunk sequence as a future-driven stream.  `Send` on native
/// targets; on wasm32 the host stream is built on `Rc`-based host
/// objects and the host is single-threaded, so the bound is stated
/// per-target rather than faked (org-035's `TransportFuture`
/// precedent).
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
pub type ChunkStream = std::pin::Pin<Box<dyn futures_core::Stream<Item = ChunkItem> + Send>>;
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
pub type ChunkStream = std::pin::Pin<Box<dyn futures_core::Stream<Item = ChunkItem>>>;

/// A response whose body is pulled as a stream of chunks.
pub struct StreamResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub chunks: ChunkStream,
}

impl StreamResponse {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    pub fn is_success(&self) -> bool {
        (200..300).contains(&self.status)
    }
}

/// A response whose body is pulled as a blocking chunk iterator
/// (native hosts and test doubles; wasm32 has no blocking pull —
/// `send_stream_blocking` reports itself `Unsupported` there).
pub struct SyncStreamResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub chunks: Box<dyn Iterator<Item = ChunkItem> + Send>,
}

impl SyncStreamResponse {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    pub fn is_success(&self) -> bool {
        (200..300).contains(&self.status)
    }
}

/// Streaming send, async face.  On wasm32 this is the host `fetch`
/// with its `ReadableStream` body read incrementally; on native
/// targets the head is fetched with the blocking client and the
/// body reader is pulled chunk by chunk (the reads happen inside
/// the stream's poll — the same documented bargain `send_async`
/// makes for its whole send).
pub async fn send_stream_async(req: &HttpsRequest) -> Result<StreamResponse, TransportError> {
    validate(req)?;
    #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
    {
        wasm::send_stream(req).await
    }
    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    {
        native::send_stream_async(req)
    }
}

/// Streaming send, blocking face (native only).
pub fn send_stream_blocking(req: &HttpsRequest) -> Result<SyncStreamResponse, TransportError> {
    validate(req)?;
    #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
    {
        let _ = req;
        Err(TransportError::Unsupported(
            "blocking stream send on wasm32; use send_stream_async (host fetch is promise-based)"
                .to_string(),
        ))
    }
    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    {
        native::send_stream_blocking(req)
    }
}

// ---------------------------------------------------------------------
// Native backend: ureq 3 + rustls, platform-verifier roots.
// ---------------------------------------------------------------------

#[cfg(all(
    feature = "native",
    not(all(target_arch = "wasm32", target_os = "unknown"))
))]
mod native {
    use super::*;
    use std::time::Duration;

    fn build_agent(req: &HttpsRequest) -> ureq::Agent {
        let tls = ureq::tls::TlsConfig::builder()
            .root_certs(ureq::tls::RootCerts::PlatformVerifier)
            .build();
        let mut builder = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_millis(req.timeout_ms.max(1))))
            .tls_config(tls)
            // Honest status mapping is this crate's contract: a 4xx/5xx
            // is a response, not an error.
            .http_status_as_error(false);
        // curl/urllib behaviour: honour the standard proxy env vars
        // (HTTPS_PROXY for https, HTTP_PROXY for http) unless the host
        // is listed in NO_PROXY.  Some sandboxes (this one included)
        // have no direct egress at all — the proxy is the only route.
        if let Some(proxy) = env_proxy_for(req) {
            builder = builder.proxy(Some(proxy));
        }
        ureq::Agent::new_with_config(builder.build())
    }

    pub fn send(req: &HttpsRequest) -> Result<HttpsResponse, TransportError> {
        let agent = build_agent(req);
        let mut resp = dispatch(&agent, req).map_err(map_error)?;
        let status = resp.status().as_u16();
        let headers: Vec<(String, String)> = resp
            .headers()
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_str().unwrap_or_default().to_string()))
            .collect();
        // Stream the body with our own cap: ureq's read_to_vec limit
        // *errors* on overflow (BodyExceedsLimit), while this crate's
        // contract is truncate-and-flag.
        use std::io::Read as _;
        let cap = req.max_bytes as u64;
        let mut body = Vec::new();
        resp.body_mut()
            .as_reader()
            // Wave122: max_bytes = usize::MAX overflowed cap + 1.
            .take(cap.saturating_add(1))
            .read_to_end(&mut body)
            .map_err(|e| TransportError::Network(format!("read body: {e}")))?;
        let truncated = body.len() as u64 > cap;
        if truncated {
            body.truncate(req.max_bytes);
        }
        Ok(HttpsResponse {
            status,
            headers,
            body,
            truncated,
        })
    }

    /// The streaming agent: like `build_agent`, but the request's
    /// timeout bounds the wait for the response head
    /// (`timeout_recv_response`), not the whole transfer — a
    /// stream's body may legitimately outlive the head deadline
    /// (the JS router clears its abort timer when fetch resolves).
    fn build_stream_agent(req: &HttpsRequest) -> ureq::Agent {
        let tls = ureq::tls::TlsConfig::builder()
            .root_certs(ureq::tls::RootCerts::PlatformVerifier)
            .build();
        let mut builder = ureq::Agent::config_builder()
            .timeout_recv_response(Some(Duration::from_millis(req.timeout_ms.max(1))))
            .tls_config(tls)
            .http_status_as_error(false);
        if let Some(proxy) = env_proxy_for(req) {
            builder = builder.proxy(Some(proxy));
        }
        ureq::Agent::new_with_config(builder.build())
    }

    /// Fetch a response head for a streaming send: status +
    /// headers as data, plus the owned body reader.
    #[allow(clippy::type_complexity)] // local type shape; alias would obscure the contract at this site
    fn send_head(
        req: &HttpsRequest,
    ) -> Result<(u16, Vec<(String, String)>, ureq::BodyReader<'static>), TransportError> {
        let agent = build_stream_agent(req);
        let resp = dispatch(&agent, req).map_err(map_error)?;
        let status = resp.status().as_u16();
        let headers: Vec<(String, String)> = resp
            .headers()
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_str().unwrap_or_default().to_string()))
            .collect();
        let (_parts, body) = resp.into_parts();
        Ok((status, headers, body.into_reader()))
    }

    /// Pull one chunk (≤16 KiB, ≤ the body's remaining cap) off a
    /// body reader.  `None` at end of body or once the cap is
    /// spent; a read failure is yielded once as an `Err` chunk and
    /// ends the sequence.
    fn read_chunk(reader: &mut ureq::BodyReader<'static>, left: &mut usize) -> Option<ChunkItem> {
        use std::io::Read as _;
        if *left == 0 {
            return None;
        }
        let want = (*left).min(16 * 1024);
        let mut buf = vec![0u8; want];
        match reader.read(&mut buf) {
            Ok(0) => None,
            Ok(n) => {
                buf.truncate(n);
                *left -= n;
                Some(Ok(buf))
            }
            Err(e) => {
                *left = 0;
                Some(Err(TransportError::Network(format!("read body: {e}"))))
            }
        }
    }

    struct ReadChunks {
        reader: ureq::BodyReader<'static>,
        left: usize,
    }

    impl Iterator for ReadChunks {
        type Item = ChunkItem;
        fn next(&mut self) -> Option<ChunkItem> {
            read_chunk(&mut self.reader, &mut self.left)
        }
    }

    struct NativeReadStream {
        reader: ureq::BodyReader<'static>,
        left: usize,
    }

    impl futures_core::Stream for NativeReadStream {
        type Item = ChunkItem;
        fn poll_next(
            self: std::pin::Pin<&mut Self>,
            _cx: &mut std::task::Context<'_>,
        ) -> std::task::Poll<Option<ChunkItem>> {
            // The read blocks the polling thread for one chunk —
            // the native bargain, stated on send_stream_async.
            let this = self.get_mut();
            std::task::Poll::Ready(read_chunk(&mut this.reader, &mut this.left))
        }
    }

    pub fn send_stream_blocking(req: &HttpsRequest) -> Result<SyncStreamResponse, TransportError> {
        let (status, headers, reader) = send_head(req)?;
        Ok(SyncStreamResponse {
            status,
            headers,
            chunks: Box::new(ReadChunks {
                reader,
                left: req.max_bytes,
            }),
        })
    }

    pub fn send_stream_async(req: &HttpsRequest) -> Result<StreamResponse, TransportError> {
        let (status, headers, reader) = send_head(req)?;
        Ok(StreamResponse {
            status,
            headers,
            chunks: Box::pin(NativeReadStream {
                reader,
                left: req.max_bytes,
            }),
        })
    }

    fn dispatch(
        agent: &ureq::Agent,
        req: &HttpsRequest,
    ) -> Result<ureq::http::Response<ureq::Body>, ureq::Error> {
        macro_rules! with_headers {
            ($b:expr) => {{
                let mut b = $b;
                for (k, v) in &req.headers {
                    b = b.header(k.as_str(), v.as_str());
                }
                b
            }};
        }
        match req.method {
            Method::Get => with_headers!(agent.get(&req.url)).call(),
            Method::Head => with_headers!(agent.head(&req.url)).call(),
            Method::Delete => with_headers!(agent.delete(&req.url)).call(),
            Method::Post => send_body(with_headers!(agent.post(&req.url)), req),
            Method::Put => send_body(with_headers!(agent.put(&req.url)), req),
            Method::Patch => send_body(with_headers!(agent.patch(&req.url)), req),
        }
    }

    fn send_body(
        builder: ureq::RequestBuilder<ureq::typestate::WithBody>,
        req: &HttpsRequest,
    ) -> Result<ureq::http::Response<ureq::Body>, ureq::Error> {
        match &req.body {
            Some(body) => builder.send(body.as_slice()),
            None => builder.send_empty(),
        }
    }

    fn env_proxy_for(req: &HttpsRequest) -> Option<ureq::Proxy> {
        let rest = req.url.split_once("://")?.1;
        let authority = rest.split(['/', '?', '#']).next()?;
        let hostport = authority.rsplit('@').next()?;
        let host = hostport
            .trim_start_matches('[')
            .split([':', ']'])
            .next()?
            .to_ascii_lowercase();
        let no_proxy = std::env::var("NO_PROXY")
            .or_else(|_| std::env::var("no_proxy"))
            .unwrap_or_default();
        for entry in no_proxy.split(',') {
            let entry = entry.trim().trim_start_matches('.').to_ascii_lowercase();
            if !entry.is_empty() && (host == entry || host.ends_with(&format!(".{entry}"))) {
                return None;
            }
        }
        let scheme = req.url.split_once("://")?.0.to_ascii_lowercase();
        let var = if scheme == "https" {
            std::env::var("HTTPS_PROXY").or_else(|_| std::env::var("https_proxy"))
        } else {
            std::env::var("HTTP_PROXY").or_else(|_| std::env::var("http_proxy"))
        };
        var.ok()
            .filter(|v| !v.is_empty())
            .and_then(|v| ureq::Proxy::new(&v).ok())
    }

    fn map_error(e: ureq::Error) -> TransportError {
        match e {
            ureq::Error::Timeout(_) => TransportError::Timeout,
            ureq::Error::BadUri(m) => TransportError::InvalidRequest(m),
            ureq::Error::HostNotFound => {
                TransportError::Network("host not found (DNS)".to_string())
            }
            other => {
                let msg = other.to_string();
                if msg.to_ascii_lowercase().contains("tls")
                    || msg.to_ascii_lowercase().contains("certificate")
                {
                    TransportError::Tls(msg)
                } else {
                    TransportError::Network(msg)
                }
            }
        }
    }
}

#[cfg(not(any(
    all(
        feature = "native",
        not(all(target_arch = "wasm32", target_os = "unknown"))
    ),
    all(target_arch = "wasm32", target_os = "unknown")
)))]
mod native {
    use super::*;
    pub fn send(_req: &HttpsRequest) -> Result<HttpsResponse, TransportError> {
        Err(TransportError::Unsupported(
            "built without the `native` feature and not on wasm32".to_string(),
        ))
    }

    pub fn send_stream_blocking(_req: &HttpsRequest) -> Result<SyncStreamResponse, TransportError> {
        Err(TransportError::Unsupported(
            "built without the `native` feature and not on wasm32".to_string(),
        ))
    }

    pub fn send_stream_async(_req: &HttpsRequest) -> Result<StreamResponse, TransportError> {
        Err(TransportError::Unsupported(
            "built without the `native` feature and not on wasm32".to_string(),
        ))
    }
}

// ---------------------------------------------------------------------
// Wasm backend: host fetch via web-sys (Workers / browser).
// ---------------------------------------------------------------------

#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
mod wasm {
    use super::*;
    use wasm_bindgen::{JsCast, JsValue};
    use wasm_bindgen_futures::JsFuture;

    pub async fn send(req: &HttpsRequest) -> Result<HttpsResponse, TransportError> {
        // The host's global scope: a Window in a browser, a
        // WorkerGlobalScope in a Worker — Cloudflare Workers
        // have no `window`, and a `web_sys::window()` call
        // returns None there, which would make every send
        // `Unsupported` on the very hosts this backend exists
        // for.  `fetch` and `setTimeout` are therefore resolved
        // by name off the global object, which both scopes
        // expose identically.
        let global = js_sys::global();

        let headers = web_sys::Headers::new()
            .map_err(|e| TransportError::Network(format!("Headers::new: {e:?}")))?;
        for (k, v) in &req.headers {
            headers
                .append(k, v)
                .map_err(|e| TransportError::Network(format!("header {k}: {e:?}")))?;
        }

        let init = web_sys::RequestInit::new();
        init.set_method(req.method.as_str());
        init.set_headers(&headers);

        // Timeout: abort the fetch at the deadline.
        let controller = web_sys::AbortController::new()
            .map_err(|e| TransportError::Network(format!("AbortController: {e:?}")))?;
        let signal = controller.signal();
        init.set_signal(Some(&signal));
        let abort = wasm_bindgen::closure::Closure::once_into_js(move || {
            let _ = controller.abort();
        });
        set_timeout(&global, &abort, req.timeout_ms.min(i32::MAX as u64) as i32);

        if let Some(body) = &req.body {
            let arr = js_sys::Uint8Array::from(body.as_slice());
            init.set_body(&arr);
        }

        let request = web_sys::Request::new_with_str_and_init(&req.url, &init)
            .map_err(|e| TransportError::InvalidRequest(format!("Request: {e:?}")))?;

        let fetch = global_fn(&global, "fetch")?;
        let promise = fetch
            .call1(&global, &request)
            .map_err(|e| map_fetch_error(e, req.timeout_ms))?;
        let promise: js_sys::Promise = promise
            .dyn_into()
            .map_err(|v| TransportError::Network(format!("fetch returned a non-Promise: {v:?}")))?;
        let resp_value = JsFuture::from(promise)
            .await
            .map_err(|e| map_fetch_error(e, req.timeout_ms))?;
        let resp: web_sys::Response = resp_value.dyn_into().map_err(|v| {
            TransportError::Network(format!("fetch resolved to non-Response: {v:?}"))
        })?;

        let status = resp.status();
        let mut out_headers: Vec<(String, String)> = vec![];
        let entries = js_sys::Iterator::from(resp.headers().entries());
        for item in entries {
            let value =
                item.map_err(|e| TransportError::Network(format!("headers iterator: {e:?}")))?;
            let pair = js_sys::Array::from(&value);
            if pair.length() == 2 {
                out_headers.push((
                    pair.get(0).as_string().unwrap_or_default(),
                    pair.get(1).as_string().unwrap_or_default(),
                ));
            }
        }

        let buffer = JsFuture::from(
            resp.array_buffer()
                .map_err(|e| TransportError::Network(format!("array_buffer: {e:?}")))?,
        )
        .await
        .map_err(|e| TransportError::Network(format!("read body: {e:?}")))?;
        let bytes = js_sys::Uint8Array::new(&buffer).to_vec();
        let truncated = bytes.len() > req.max_bytes;
        let body = if truncated {
            bytes[..req.max_bytes].to_vec()
        } else {
            bytes
        };
        Ok(HttpsResponse {
            status,
            headers: out_headers,
            body,
            truncated,
        })
    }

    /// Streaming send: the same fetch as `send`, but the abort
    /// timer is cleared the moment the response head lands (the
    /// JS router's semantics — its per-attempt timer never bounds
    /// a stream's body), and the body is exposed as a
    /// `ReadableStream` chunk pull instead of an `array_buffer`
    /// read.
    pub async fn send_stream(req: &HttpsRequest) -> Result<StreamResponse, TransportError> {
        let global = js_sys::global();

        let headers = web_sys::Headers::new()
            .map_err(|e| TransportError::Network(format!("Headers::new: {e:?}")))?;
        for (k, v) in &req.headers {
            headers
                .append(k, v)
                .map_err(|e| TransportError::Network(format!("header {k}: {e:?}")))?;
        }

        let init = web_sys::RequestInit::new();
        init.set_method(req.method.as_str());
        init.set_headers(&headers);

        let controller = web_sys::AbortController::new()
            .map_err(|e| TransportError::Network(format!("AbortController: {e:?}")))?;
        let signal = controller.signal();
        init.set_signal(Some(&signal));
        let abort = wasm_bindgen::closure::Closure::once_into_js(move || {
            let _ = controller.abort();
        });
        let timer_id = set_timeout_id(&global, &abort, req.timeout_ms.min(i32::MAX as u64) as i32);

        if let Some(body) = &req.body {
            let arr = js_sys::Uint8Array::from(body.as_slice());
            init.set_body(&arr);
        }

        let request = web_sys::Request::new_with_str_and_init(&req.url, &init)
            .map_err(|e| TransportError::InvalidRequest(format!("Request: {e:?}")))?;

        let fetch = global_fn(&global, "fetch")?;
        let promise = fetch
            .call1(&global, &request)
            .map_err(|e| map_fetch_error(e, req.timeout_ms))?;
        let promise: js_sys::Promise = promise
            .dyn_into()
            .map_err(|v| TransportError::Network(format!("fetch returned a non-Promise: {v:?}")))?;
        let resp_value = JsFuture::from(promise)
            .await
            .map_err(|e| map_fetch_error(e, req.timeout_ms))?;
        // The head has landed: the deadline's work is done.  A
        // stream body may run past it (the JS clears its timer at
        // exactly this point).
        if let Some(id) = &timer_id {
            clear_timeout(&global, id);
        }
        let resp: web_sys::Response = resp_value.dyn_into().map_err(|v| {
            TransportError::Network(format!("fetch resolved to non-Response: {v:?}"))
        })?;

        let status = resp.status();
        let mut out_headers: Vec<(String, String)> = vec![];
        let entries = js_sys::Iterator::from(resp.headers().entries());
        for item in entries {
            let value =
                item.map_err(|e| TransportError::Network(format!("headers iterator: {e:?}")))?;
            let pair = js_sys::Array::from(&value);
            if pair.length() == 2 {
                out_headers.push((
                    pair.get(0).as_string().unwrap_or_default(),
                    pair.get(1).as_string().unwrap_or_default(),
                ));
            }
        }

        let reader = resp
            .body()
            .map(|stream| stream.get_reader())
            .and_then(|value| {
                value
                    .dyn_into::<web_sys::ReadableStreamDefaultReader>()
                    .ok()
            });
        Ok(StreamResponse {
            status,
            headers: out_headers,
            chunks: Box::pin(FetchChunkStream {
                reader,
                pending: None,
                left: req.max_bytes,
                done: false,
            }),
        })
    }

    /// One host `ReadableStream` reader as a chunk stream.  A
    /// read failure is yielded once as an `Err` chunk (the
    /// consumer's sentinel point) and ends the sequence; dropping
    /// the stream cancels the reader best-effort.
    struct FetchChunkStream {
        reader: Option<web_sys::ReadableStreamDefaultReader>,
        pending: Option<std::pin::Pin<Box<JsFuture>>>,
        left: usize,
        done: bool,
    }

    impl futures_core::Stream for FetchChunkStream {
        type Item = ChunkItem;

        fn poll_next(
            mut self: std::pin::Pin<&mut Self>,
            cx: &mut std::task::Context<'_>,
        ) -> std::task::Poll<Option<ChunkItem>> {
            use std::future::Future as _;
            loop {
                if self.done || self.left == 0 {
                    self.done = true;
                    return std::task::Poll::Ready(None);
                }
                if self.pending.is_none() {
                    let Some(reader) = &self.reader else {
                        self.done = true;
                        return std::task::Poll::Ready(None);
                    };
                    self.pending = Some(Box::pin(JsFuture::from(reader.read())));
                }
                let pending = self.pending.as_mut().expect("pending set above");
                match pending.as_mut().poll(cx) {
                    std::task::Poll::Pending => return std::task::Poll::Pending,
                    std::task::Poll::Ready(Ok(v)) => {
                        self.pending = None;
                        let is_done = js_sys::Reflect::get(&v, &JsValue::from_str("done"))
                            .ok()
                            .and_then(|d| d.as_bool())
                            .unwrap_or(true);
                        if is_done {
                            self.done = true;
                            return std::task::Poll::Ready(None);
                        }
                        let value =
                            js_sys::Reflect::get(&v, &JsValue::from_str("value")).map_err(|_| {
                                TransportError::Network(
                                    "stream read result has no value".to_string(),
                                )
                            });
                        let value = match value.and_then(|v| {
                            v.dyn_into::<js_sys::Uint8Array>().map_err(|_| {
                                TransportError::Network(
                                    "stream read value is not a Uint8Array".to_string(),
                                )
                            })
                        }) {
                            Ok(arr) => arr.to_vec(),
                            Err(e) => {
                                self.done = true;
                                return std::task::Poll::Ready(Some(Err(e)));
                            }
                        };
                        let mut bytes = value;
                        if bytes.len() > self.left {
                            bytes.truncate(self.left);
                        }
                        self.left -= bytes.len();
                        if bytes.is_empty() {
                            // An empty read with done=false: pull
                            // again rather than yield an empty chunk.
                            continue;
                        }
                        return std::task::Poll::Ready(Some(Ok(bytes)));
                    }
                    std::task::Poll::Ready(Err(e)) => {
                        self.pending = None;
                        self.done = true;
                        return std::task::Poll::Ready(Some(Err(map_fetch_error(e, 0))));
                    }
                }
            }
        }
    }

    impl Drop for FetchChunkStream {
        fn drop(&mut self) {
            if let Some(reader) = &self.reader {
                let _ = reader.cancel();
            }
        }
    }

    /// setTimeout that hands back the timer id, for callers that
    /// clear the deadline once the response head lands.
    fn set_timeout_id(global: &JsValue, callback: &JsValue, ms: i32) -> Option<JsValue> {
        let f = global_fn(global, "setTimeout").ok()?;
        f.call2(global, callback, &JsValue::from(ms)).ok()
    }

    fn clear_timeout(global: &JsValue, id: &JsValue) {
        if let Ok(f) = global_fn(global, "clearTimeout") {
            let _ = f.call1(global, id);
        }
    }

    /// Resolve a function off the host global scope by name
    /// (fetch / setTimeout live there in both Window and
    /// WorkerGlobalScope hosts).
    fn global_fn(global: &JsValue, name: &str) -> Result<js_sys::Function, TransportError> {
        let f = js_sys::Reflect::get(global, &JsValue::from_str(name))
            .map_err(|_| TransportError::Unsupported(format!("host global has no {name}")))?;
        f.dyn_into::<js_sys::Function>().map_err(|_| {
            TransportError::Unsupported(format!("host global {name} is not a function"))
        })
    }

    /// Best-effort host setTimeout for the abort deadline: a
    /// host without the timer runs the fetch without the local
    /// deadline — never a reason to fail the send itself.
    fn set_timeout(global: &JsValue, callback: &JsValue, ms: i32) {
        if let Ok(f) = global_fn(global, "setTimeout") {
            let _ = f.call2(global, callback, &JsValue::from(ms));
        }
    }

    fn map_fetch_error(e: JsValue, timeout_ms: u64) -> TransportError {
        let msg = format!("{e:?}");
        if msg.contains("AbortError") {
            let _ = timeout_ms;
            TransportError::Timeout
        } else {
            TransportError::Network(format!("fetch: {msg}"))
        }
    }
}

// ---------------------------------------------------------------------
// Organelle trait surface (codon `ht`).
// ---------------------------------------------------------------------

#[cfg(feature = "organelle")]
fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "https-transport".to_string(),
        codon: "ht".to_string(),
        version: "1.0.0".to_string(),
        description:
            "production HTTPS transport organelle (ureq/rustls native; host fetch on wasm); strict input: missing/null/mistyped fields named by shape, extended invisible characters rejected in url/headers and masked in error echoes, body refused for GET/HEAD/DELETE"
                .to_string(),
        contracts: vec![Contract {
            op: "request".to_string(),
            description:
                "send one HTTPS request; any HTTP status is returned as data, transport failures are errors"
                    .to_string(),
            // Wave122: schema was open (no additionalProperties)
            // with untyped header values and unbounded url/body.
            input_schema: serde_json::json!({
                "type": "object",
                "required": ["url"],
                "additionalProperties": false,
                "properties": {
                    "method": {"type": "string", "enum": ["GET", "HEAD", "POST", "PUT", "PATCH", "DELETE"]},
                    "url": {"type": "string", "minLength": 8, "maxLength": 8192},
                    "headers": {"type": "object",
                        "additionalProperties": {"type": "string", "maxLength": 65536}},
                    "body_text": {"type": "string", "maxLength": 16777216},
                    "timeout_ms": {"type": "integer", "minimum": 1, "maximum": 300000},
                    "max_bytes": {"type": "integer", "minimum": 1, "maximum": 67108864},
                    "allow_http": {"type": "boolean"}
                }
            }),
            mutation_class: Some(MutationClass::ExternalEffect),
            required_capability: Some("net.fetch".to_string()),
        }],
        authority: Authority {
            mutation_class: MutationClass::ExternalEffect,
            declared_valence: Valence::Candidate,
            required_capability: Some("net.fetch".to_string()),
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

#[cfg(feature = "organelle")]
pub struct HttpsTransportOrganelle {
    manifest: OrganelleManifest,
}

#[cfg(feature = "organelle")]
pub fn organelle() -> Arc<dyn Organelle> {
    Arc::new(HttpsTransportOrganelle {
        manifest: manifest(),
    })
}

#[cfg(feature = "organelle")]
impl Organelle for HttpsTransportOrganelle {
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
        if op != "request" {
            return Err(OrganelleError::not_found(format!(
                "unknown op {}",
                echo(op)
            )));
        }
        // Wave122: direct handle must enforce the declared
        // contract itself (host schema gate is bypassable direct):
        // unknown fields refused, mistyped fields named instead of
        // silently defaulted (method 123 previously became GET,
        // mistyped headers/body/timeout/max_bytes were dropped),
        // and the schema bounds applied before egress approval.
        let rejected = |m: String| OrganelleError::new("rejected", m);
        // Wave157: missing vs null vs mistyped named distinctly.
        fn shape(v: &Value) -> &'static str {
            match v {
                Value::Null => "null",
                Value::Bool(_) => "boolean",
                Value::Number(_) => "number",
                Value::String(_) => "string",
                Value::Array(_) => "array",
                Value::Object(_) => "object",
            }
        }
        let obj = input
            .as_object()
            .ok_or_else(|| rejected(format!("input must be an object, got {}", shape(&input))))?;
        for k in obj.keys() {
            if !matches!(
                k.as_str(),
                "method"
                    | "url"
                    | "headers"
                    | "body_text"
                    | "timeout_ms"
                    | "max_bytes"
                    | "allow_http"
            ) {
                return Err(rejected(format!("unknown field {}", echo(k))));
            }
        }
        let url = match input.get("url") {
            None => return Err(rejected("url: missing required field".to_string())),
            Some(Value::String(s)) if s.len() <= 8192 => s.as_str(),
            Some(Value::String(_)) => return Err(rejected("url exceeds 8192 bytes".to_string())),
            Some(v) => return Err(rejected(format!("url must be a string, got {}", shape(v)))),
        };
        let method = match input.get("method") {
            None => Method::Get,
            Some(Value::String(s)) => Method::parse(s).map_err(|e| rejected(e.to_string()))?,
            Some(v) => {
                return Err(rejected(format!(
                    "method must be a string, got {}",
                    shape(v)
                )))
            }
        };
        let mut req = HttpsRequest::new(method, url);
        match input.get("headers") {
            None => {}
            Some(Value::Object(headers)) => {
                if headers.len() > 512 {
                    return Err(rejected("headers exceeds 512 entries".to_string()));
                }
                for (k, v) in headers {
                    match v {
                        Value::String(v) => req.headers.push((k.clone(), v.clone())),
                        _ => {
                            return Err(rejected(format!(
                                "headers value for {} must be a string",
                                echo(k)
                            )))
                        }
                    }
                }
            }
            Some(v) => {
                return Err(rejected(format!(
                    "headers must be an object, got {}",
                    shape(v)
                )))
            }
        }
        match input.get("body_text") {
            None => {}
            Some(Value::String(text)) if text.len() <= 16_777_216 => {
                req.body = Some(text.as_bytes().to_vec())
            }
            Some(Value::String(_)) => {
                return Err(rejected("body_text exceeds 16777216 bytes".to_string()))
            }
            Some(v) => {
                return Err(rejected(format!(
                    "body_text must be a string, got {}",
                    shape(v)
                )))
            }
        }
        match input.get("timeout_ms") {
            None => {}
            Some(v) => match v.as_u64() {
                Some(ms) if (1..=300_000).contains(&ms) => req.timeout_ms = ms,
                _ => {
                    return Err(rejected(format!(
                        "timeout_ms must be an integer in 1..=300000, got {}",
                        shape(v)
                    )))
                }
            },
        }
        match input.get("max_bytes") {
            None => {}
            Some(v) => match v.as_u64() {
                Some(n) if (1..=67_108_864).contains(&n) => req.max_bytes = n as usize,
                _ => {
                    return Err(rejected(format!(
                        "max_bytes must be an integer in 1..=67108864, got {}",
                        shape(v)
                    )))
                }
            },
        }
        match input.get("allow_http") {
            None => {}
            Some(Value::Bool(yes)) => req.allow_http = *yes,
            Some(v) => {
                return Err(rejected(format!(
                    "allow_http must be a boolean, got {}",
                    shape(v)
                )))
            }
        }
        // Wave157: request shape (incl. body-for-GET) refused
        // before egress approval, not after it.
        validate(&req).map_err(|e| rejected(e.to_string()))?;
        // Same policy seam as ref-http-fetch: the host's egress
        // allowlist decides before any socket/fetch happens.
        host.approve_egress(url)?;
        match send_blocking(&req) {
            Ok(r) => Ok(serde_json::json!({
                "status": r.status,
                "headers": r.headers.iter().map(|(k, v)| serde_json::json!({"name": k, "value": v})).collect::<Vec<_>>(),
                "body": r.body_text_lossy(),
                "bytes": r.body.len(),
                "truncated": r.truncated,
            })),
            Err(e) => Err(OrganelleError::failed(e.to_string())),
        }
    }
}

// ---------------------------------------------------------------------
// Tests.  The live tests hit the real network and say so; the fixture
// tests are deterministic and offline.
// ---------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn https_url_validates() {
        let req = HttpsRequest::get("https://example.com/path?q=1");
        assert_eq!(validate(&req).unwrap(), "https");
    }

    #[test]
    fn http_refused_without_allow() {
        let req = HttpsRequest::get("http://127.0.0.1:8080/");
        assert!(matches!(
            validate(&req),
            Err(TransportError::InsecureScheme(_))
        ));
    }

    #[test]
    fn http_allowed_with_flag() {
        let req = HttpsRequest::get("http://127.0.0.1:8080/").allow_http(true);
        assert_eq!(validate(&req).unwrap(), "http");
    }

    #[test]
    fn ssrf_private_hosts_refused_by_default() {
        // Row 24 negative controls: metadata/RFC1918/loopback over
        // https (allow_http does not save them — it is not set).
        for url in [
            "https://169.254.169.254/latest/meta-data/",
            "https://10.0.0.5/admin",
            "https://172.16.1.1/",
            "https://192.168.1.1/",
            "https://127.0.0.1:8443/",
            "https://[::1]/",
            "https://[fd00::1]/",
            "https://localhost/admin",
            "https://user@10.1.2.3/",
        ] {
            assert!(validate(&HttpsRequest::get(url)).is_err(), "{url}");
        }
        // Explicit opt-in and public hosts pass.
        assert!(
            validate(&HttpsRequest::get("https://10.0.0.5/").allow_private_hosts(true)).is_ok()
        );
        assert!(validate(&HttpsRequest::get("https://8.8.8.8/")).is_ok());
        assert!(validate(&HttpsRequest::get("https://example.com/")).is_ok());
    }

    #[test]
    fn header_crlf_and_truncation_are_unignorable() {
        let bad = HttpsRequest::get("https://example.com/").header("X-Test", "ok\r\nInjected: 1");
        assert!(validate(&bad).is_err());
        let bad_name = HttpsRequest::get("https://example.com/").header("X:Bad", "v");
        assert!(validate(&bad_name).is_err());
        let cut = HttpsResponse {
            status: 200,
            headers: vec![],
            body: b"partial".to_vec(),
            truncated: true,
        };
        assert!(cut.require_complete().is_err());
        let whole = HttpsResponse {
            status: 200,
            headers: vec![],
            body: b"full".to_vec(),
            truncated: false,
        };
        assert_eq!(whole.require_complete().unwrap(), b"full");
    }

    #[test]
    fn garbage_url_rejected() {
        assert!(validate(&HttpsRequest::get("example.com/no-scheme")).is_err());
        assert!(validate(&HttpsRequest::get("https://")).is_err());
        assert!(validate(&HttpsRequest::get("ftp://example.com/")).is_err());
    }

    #[test]
    fn method_parse() {
        assert_eq!(Method::parse("post").unwrap(), Method::Post);
        assert!(Method::parse("FETCH").is_err());
    }
}

#[cfg(all(test, not(all(target_arch = "wasm32", target_os = "unknown"))))]
mod native_tests {
    use super::*;
    use std::io::{Read, Write};

    fn serve_once(status_line: &str, body: &'static [u8]) -> u16 {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let status_line = status_line.to_string();
        std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut buf = [0u8; 8192];
            let _ = s.read(&mut buf);
            let resp = format!(
                "HTTP/1.1 {status_line}\r\nContent-Length: {}\r\nX-Fixture: yes\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = s.write_all(resp.as_bytes());
            let _ = s.write_all(body);
        });
        port
    }

    #[test]
    fn local_http_fixture_roundtrip() {
        let port = serve_once("200 OK", b"transport-fixture");
        let req = HttpsRequest::get(format!("http://127.0.0.1:{port}/"))
            .allow_http(true)
            .timeout_ms(5_000);
        let resp = send_blocking(&req).unwrap();
        assert_eq!(resp.status, 200);
        assert_eq!(resp.body, b"transport-fixture");
        assert_eq!(resp.header("x-fixture"), Some("yes"));
        assert!(!resp.truncated);
    }

    #[test]
    fn local_404_is_data_not_error() {
        let port = serve_once("404 Not Found", b"nope");
        let req = HttpsRequest::get(format!("http://127.0.0.1:{port}/missing")).allow_http(true);
        let resp = send_blocking(&req).unwrap();
        assert_eq!(resp.status, 404);
        assert!(!resp.is_success());
    }

    /// Serve a response whose body is written in pieces with
    /// pauses between them, so a streaming reader observes more
    /// than one read.  `declared_len` may exceed the bytes
    /// actually written (the mid-stream death fixture).
    fn serve_pieces(pieces: Vec<&'static [u8]>, declared_len: usize) -> u16 {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut buf = [0u8; 8192];
            let _ = s.read(&mut buf);
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {declared_len}\r\nConnection: close\r\n\r\n"
            );
            let _ = s.write_all(resp.as_bytes());
            for p in pieces {
                let _ = s.write_all(p);
                let _ = s.flush();
                std::thread::sleep(std::time::Duration::from_millis(60));
            }
        });
        port
    }

    fn block_on<F: std::future::Future>(fut: F) -> F::Output {
        use std::task::{Context, Poll, Wake};
        struct ThreadWaker(std::thread::Thread);
        impl Wake for ThreadWaker {
            fn wake(self: std::sync::Arc<Self>) {
                self.0.unpark();
            }
            fn wake_by_ref(self: &std::sync::Arc<Self>) {
                self.0.unpark();
            }
        }
        let waker =
            std::task::Waker::from(std::sync::Arc::new(ThreadWaker(std::thread::current())));
        let mut cx = Context::from_waker(&waker);
        let mut fut = std::pin::pin!(fut);
        loop {
            match fut.as_mut().poll(&mut cx) {
                Poll::Ready(v) => return v,
                Poll::Pending => std::thread::park(),
            }
        }
    }

    #[test]
    fn stream_blocking_yields_body_in_chunks() {
        let pieces: Vec<&'static [u8]> =
            vec![b"data: one\n\n", b"data: two\n\n", b"data: [DONE]\n\n"];
        let total: usize = pieces.iter().map(|p| p.len()).sum();
        let port = serve_pieces(pieces, total);
        let req = HttpsRequest::get(format!("http://127.0.0.1:{port}/"))
            .allow_http(true)
            .timeout_ms(5_000);
        let resp = send_stream_blocking(&req).unwrap();
        assert_eq!(resp.status, 200);
        assert!(resp.is_success());
        let chunks: Vec<Vec<u8>> = resp
            .chunks
            .collect::<Result<Vec<_>, _>>()
            .expect("clean stream");
        assert!(
            chunks.len() >= 2,
            "body arrived in pieces, got {} chunk(s)",
            chunks.len()
        );
        assert_eq!(
            chunks.concat(),
            b"data: one\n\ndata: two\n\ndata: [DONE]\n\n"
        );
    }

    #[test]
    fn stream_async_yields_the_same_chunks() {
        let pieces: Vec<&'static [u8]> = vec![b"data: one\n\n", b"data: two\n\n"];
        let total: usize = pieces.iter().map(|p| p.len()).sum();
        let port = serve_pieces(pieces, total);
        let req = HttpsRequest::get(format!("http://127.0.0.1:{port}/"))
            .allow_http(true)
            .timeout_ms(5_000);
        let resp = block_on(send_stream_async(&req)).unwrap();
        assert_eq!(resp.status, 200);
        let mut chunks = resp.chunks;
        let mut items = vec![];
        loop {
            let next = block_on(std::future::poll_fn(|cx| chunks.as_mut().poll_next(cx)));
            match next {
                Some(item) => items.push(item),
                None => break,
            }
        }
        let body: Vec<u8> = items
            .into_iter()
            .collect::<Result<Vec<_>, _>>()
            .expect("clean stream")
            .concat();
        assert_eq!(body, b"data: one\n\ndata: two\n\n");
    }

    #[test]
    fn stream_mid_body_death_is_an_error_chunk() {
        // Declares 100 bytes, delivers 5, closes: the reader must
        // surface the death as an Err chunk, not a clean end.
        let port = serve_pieces(vec![b"short"], 100);
        let req = HttpsRequest::get(format!("http://127.0.0.1:{port}/"))
            .allow_http(true)
            .timeout_ms(5_000);
        let resp = send_stream_blocking(&req).unwrap();
        let items: Vec<ChunkItem> = resp.chunks.collect();
        let got: Vec<u8> = items
            .iter()
            .filter_map(|i| i.as_ref().ok())
            .flatten()
            .copied()
            .collect();
        let errs = items.iter().filter(|i| i.is_err()).count();
        assert_eq!(got, b"short");
        assert_eq!(errs, 1, "exactly one error chunk: {items:?}");
    }

    #[test]
    fn body_cap_sets_truncated() {
        let port = serve_once("200 OK", b"0123456789abcdef");
        let req = HttpsRequest::get(format!("http://127.0.0.1:{port}/"))
            .allow_http(true)
            .max_bytes(4);
        let resp = send_blocking(&req).unwrap();
        assert_eq!(resp.body, b"0123");
        assert!(resp.truncated);
    }

    /// LIVE NETWORK TEST: a real HTTPS GET through rustls against a
    /// public endpoint.  Fails honestly if the sandbox has no egress.
    #[test]
    #[cfg_attr(
        not(feature = "live-tests"),
        ignore = "live network: enable --features live-tests (or --ignored); default suite is hermetic/offline"
    )]
    fn live_https_get_example_com() {
        let req = HttpsRequest::get("https://example.com/").timeout_ms(20_000);
        let resp = send_blocking(&req).expect("live HTTPS GET to example.com");
        assert_eq!(resp.status, 200);
        assert!(resp.body_text_lossy().contains("Example Domain"));
    }

    /// LIVE NETWORK TEST: honest status mapping over real TLS — a 404
    /// comes back as a response, not a transport error.
    #[test]
    #[cfg_attr(
        not(feature = "live-tests"),
        ignore = "live network: enable --features live-tests (or --ignored); default suite is hermetic/offline"
    )]
    fn live_https_404_is_data() {
        let req = HttpsRequest::get("https://example.com/https-transport-no-such-page")
            .timeout_ms(20_000);
        let resp = send_blocking(&req).expect("live HTTPS GET (404 path)");
        assert_eq!(resp.status, 404);
    }
}

#[cfg(all(test, feature = "organelle"))]
mod organelle_tests {
    use super::*;
    use organelle_host::Host;

    fn egress_host(allow: &[&str]) -> Arc<Host> {
        let h = Host::new();
        h.set_egress_policy(
            organelle_host::EgressPolicy::allowlist(allow).expect("test allowlist parses"),
        );
        h
    }

    #[test]
    fn manifest_validates() {
        let m = serde_json::to_value(manifest()).unwrap();
        assert!(organelle_manifest::validate_manifest_json(&m).is_ok());
    }

    #[test]
    fn http_url_rejected_through_host() {
        let h = egress_host(&["127.0.0.1"]);
        h.register(organelle()).unwrap();
        let ctx = CallContext::new("test", vec!["net.fetch".to_string()]);
        let out = h.call(
            &ctx,
            "ht",
            "request",
            serde_json::json!({"url": "http://127.0.0.1:9/"}),
        );
        // allow_http defaults false in the organelle surface: the
        // transport refuses before connecting (port 9 would fail too,
        // but the error must be the scheme refusal surfacing as a
        // failed call, and egress approval passed first).
        assert!(out.is_err());
    }

    #[test]
    fn egress_denied_host_never_connects() {
        let h = egress_host(&["example.com"]);
        h.register(organelle()).unwrap();
        let ctx = CallContext::new("test", vec!["net.fetch".to_string()]);
        let out = h.call(
            &ctx,
            "ht",
            "request",
            serde_json::json!({"url": "https://127.0.0.1:9/"}),
        );
        assert!(out.is_err());
    }
}
