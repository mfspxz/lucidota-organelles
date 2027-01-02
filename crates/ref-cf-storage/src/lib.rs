//! org-027 — Reference organelle: cf-storage (codon `cs`).
//!
//! Cloudflare storage bindings behind one trait surface (GAP-02 in
//! the 2026-11-22 decomposition map: eight scoped softwares — SUB,
//! PL, WRK, EXC, RTR, TRN, SDX, TEN — hand-roll KV / D1 / R2 / Queues
//! access today, in JS worker shells, Python CLIs, and per-system
//! Rust).  `ref-kv-store` (org-013), `ref-file-cas` (org-024) and
//! `ref-ledger-append` (org-020) are the store contracts; this crate
//! is the Cloudflare edge backend family behind those shapes.
//!
//! Two backends, one operation surface:
//!
//! * **Native — Cloudflare REST API v4** via `ref-https-transport`
//!   (ureq 3 + rustls; no native-tls, no openssl).  Blocking,
//!   synchronous traits ([`KvStore`], [`D1Store`], [`R2Store`],
//!   [`QueueStore`]) implemented by [`CfRestClient`].  Credentials
//!   are *injected* into the client constructor — this crate never
//!   reads a token from disk, from the environment, or from a vault,
//!   and never prints one (the client's `Debug` redacts it).
//! * **`wasm32-unknown-unknown` — Workers runtime bindings**
//!   ([`wasm_bindings::CfBindings`]): the caller hands over the
//!   worker's `env` object; KV / D1 / R2 / Queue bindings are driven
//!   through `wasm-bindgen` / `js-sys` reflection (the
//!   ref-entropy-source pattern, not the workers-rs tree).  Bindings
//!   are promise-based, so this face is `async` — the same honest
//!   split `ref-https-transport` makes between `send_blocking` and
//!   `send_async`.  R2 streaming is exposed at this face: `get`
//!   returns the object handle whose `body` ReadableStream is passed
//!   through untouched, and `put` accepts a raw stream `JsValue`.
//!
//! Honest error taxonomy ([`CfError`]): `Transport` means no HTTP
//! response exists (DNS / TLS / timeout / connection, from the
//! transport layer); `Auth` means Cloudflare answered 401/403;
//! `Api` means Cloudflare answered with `success: false` or another
//! error status, with the API's own error codes preserved;
//! `InvalidRequest` is a client-side refusal before any call;
//! `Binding` is a Workers-binding-layer failure (missing binding,
//! wrong type, JS exception); `Unsupported` is a call shape this
//! target cannot serve.  Nothing in this crate panics on an API
//! response.
//!
//! The organelle surface (feature `organelle`) speaks the REST face:
//! ops take a `binding` field carrying the namespace / database /
//! bucket / queue *id* and run through an injected [`CfRestClient`].
//! On wasm32 the REST face cannot block, so organelle ops there fail
//! with `Unsupported` from the transport — wasm consumers use
//! [`wasm_bindings::CfBindings`] directly.  Values on the organelle
//! surface are text (`value_text`); binary payloads use the Rust API.

#[cfg(feature = "organelle")]
use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
#[cfg(feature = "organelle")]
use organelle_manifest::{
    Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
    MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
};
use ref_https_transport::{HttpsRequest, HttpsTransport, Method, TransportError};
use serde_json::Value;
use std::fmt;
#[cfg(feature = "organelle")]
use std::sync::Arc;

pub const DEFAULT_API_BASE: &str = "https://api.cloudflare.com/client/v4";
pub const DEFAULT_TIMEOUT_MS: u64 = 30_000;
/// REST response cap.  KV values can be 25 MB and R2 objects far
/// larger; the cap is generous and truncation is surfaced, never
/// silent (a truncated D1/KV envelope fails JSON parsing and is
/// reported as an API-shape error, not swallowed).
pub const DEFAULT_MAX_BYTES: usize = 64 * 1_048_576;

// ---------------------------------------------------------------------
// Error taxonomy.
// ---------------------------------------------------------------------

/// One error entry from a Cloudflare v4 API envelope.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CfApiError {
    pub code: i64,
    pub message: String,
}

impl fmt::Display for CfApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "[{}] {}", self.code, self.message)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CfError {
    /// No HTTP response exists (transport layer failure).
    Transport(TransportError),
    /// Cloudflare answered 401 or 403: the injected credential was
    /// rejected or lacks the scope for this call.
    Auth {
        status: u16,
        errors: Vec<CfApiError>,
    },
    /// Cloudflare answered with `success: false` or another error
    /// status.  The API's own error codes are preserved.
    Api {
        status: u16,
        errors: Vec<CfApiError>,
    },
    /// Client-side refusal before any call (empty key, bad id, …).
    InvalidRequest(String),
    /// Workers-binding-layer failure: missing binding, wrong type,
    /// or a JS exception from the runtime object.
    Binding(String),
    /// This target/backend cannot serve the call shape.
    Unsupported(String),
}

impl fmt::Display for CfError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CfError::Transport(e) => write!(f, "cf-storage: transport: {e}"),
            CfError::Auth { status, errors } => {
                write!(
                    f,
                    "cf-storage: auth rejected (HTTP {status}): {}",
                    join_errors(errors)
                )
            }
            CfError::Api { status, errors } => {
                write!(
                    f,
                    "cf-storage: api error (HTTP {status}): {}",
                    join_errors(errors)
                )
            }
            CfError::InvalidRequest(m) => write!(f, "cf-storage: invalid request: {m}"),
            CfError::Binding(m) => write!(f, "cf-storage: binding failure: {m}"),
            CfError::Unsupported(m) => write!(f, "cf-storage: unsupported: {m}"),
        }
    }
}

impl std::error::Error for CfError {}

impl From<TransportError> for CfError {
    fn from(e: TransportError) -> Self {
        CfError::Transport(e)
    }
}

/// Wave155: extended invisible set (variation selectors incl.
/// supplement, tag chars, Hangul fillers, grapheme joiner, braille
/// blank, ...) leaked through error echoes / identity checks;
/// truncation is marked with U+2026.
fn invisible(c: char) -> bool {
    c.is_control()
        || matches!(c,
            '\u{00ad}' | '\u{034f}' | '\u{061c}' | '\u{115f}' | '\u{1160}'
            | '\u{17b4}' | '\u{17b5}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
            | '\u{2028}' | '\u{2029}' | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}' | '\u{2800}' | '\u{3164}'
            | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}'
            | '\u{e0001}' | '\u{e0020}'..='\u{e007f}' | '\u{e0100}'..='\u{e01ef}')
}

/// Bounded, sanitized echo of caller/server strings in errors (wave120:
/// server error messages were echoed unbounded with bidi raw).
fn bounded_echo(s: &str, max_chars: usize) -> String {
    let mut out: String = s
        .chars()
        .take(max_chars)
        .map(|c| if invisible(c) { '?' } else { c })
        .collect();
    if s.chars().count() > max_chars {
        out.push('\u{2026}');
    }
    out
}

/// Wave155: name the actual JSON shape; missing vs null vs mistyped
/// were masked behind a generic "required".
#[cfg(feature = "organelle")]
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

fn join_errors(errors: &[CfApiError]) -> String {
    if errors.is_empty() {
        return "no error detail in response".to_string();
    }
    errors
        .iter()
        .map(|e| e.to_string())
        .collect::<Vec<_>>()
        .join("; ")
}

// ---------------------------------------------------------------------
// Shared types.
// ---------------------------------------------------------------------

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KvPutOptions {
    /// Seconds from now until the key expires (KV minimum 60).
    pub expiration_ttl: Option<u64>,
    /// Absolute unix-seconds expiry.
    pub expiration: Option<u64>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KvListOptions {
    pub prefix: Option<String>,
    pub limit: Option<u32>,
    pub cursor: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KvKey {
    pub name: String,
    pub expiration: Option<i64>,
    pub metadata: Option<Value>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KvListPage {
    pub keys: Vec<KvKey>,
    pub list_complete: bool,
    /// Pass back as `cursor` for the next page; `None` when complete.
    pub cursor: Option<String>,
}

/// D1 statement metadata (the REST `meta` object; fields absent from
/// a response stay `None` rather than being invented).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct D1Meta {
    pub changed_db: Option<bool>,
    pub changes: Option<i64>,
    pub last_row_id: Option<i64>,
    pub rows_read: Option<i64>,
    pub rows_written: Option<i64>,
    pub duration_ms: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct D1Result {
    pub results: Vec<Value>,
    pub meta: D1Meta,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct R2Object {
    pub body: Vec<u8>,
    pub content_type: Option<String>,
    pub etag: Option<String>,
    pub size: Option<u64>,
}

impl R2Object {
    pub fn body_text_lossy(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

// ---------------------------------------------------------------------
// The trait surface (synchronous; implemented by the REST client).
// ---------------------------------------------------------------------

/// Key/value storage (Cloudflare KV semantics): `binding` is the
/// namespace id on the REST face.
pub trait KvStore {
    fn kv_get(&self, binding: &str, key: &str) -> Result<Option<Vec<u8>>, CfError>;
    fn kv_put(
        &self,
        binding: &str,
        key: &str,
        value: &[u8],
        opts: &KvPutOptions,
    ) -> Result<(), CfError>;
    fn kv_delete(&self, binding: &str, key: &str) -> Result<(), CfError>;
    fn kv_list(&self, binding: &str, opts: &KvListOptions) -> Result<KvListPage, CfError>;

    fn kv_get_text(&self, binding: &str, key: &str) -> Result<Option<String>, CfError> {
        Ok(self
            .kv_get(binding, key)?
            .map(|b| String::from_utf8_lossy(&b).into_owned()))
    }
}

/// Row 22 — read-capability enforcement for D1. `cf.d1.read` must not
/// be able to write: the D1 endpoint executes any SQL it is given, so
/// read intent enforced only by caller contract is no enforcement.
/// This validator runs before any network/binding call on every
/// `d1_query` path (REST and wasm). It is deliberately conservative
/// (fail-closed): a single SELECT / WITH…SELECT / VALUES /
/// EXPLAIN QUERY PLAN statement, no mutation or DDL keyword anywhere
/// outside string literals and comments, no multi-statement input.
/// False positives (a column literally named `delete`, the `replace()`
/// function) are refused rather than risked; writes belong on
/// `d1_execute` under `cf.d1.write`. This is a client-side guard, not
/// a provider credential scope — a read-only provider credential,
/// where Cloudflare offers one, remains the stronger boundary.
pub fn validate_read_only_sql(sql: &str) -> Result<(), CfError> {
    // Strip string literals, quoted identifiers and comments so a
    // keyword inside data ('delete me') is not a false positive and
    // a keyword hidden in a comment cannot smuggle a statement.
    let bytes = sql.as_bytes();
    let mut cleaned = String::with_capacity(sql.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'\'' | b'"' | b'`' => {
                let quote = bytes[i];
                i += 1;
                let mut terminated = false;
                while i < bytes.len() {
                    if bytes[i] == quote {
                        if i + 1 < bytes.len() && bytes[i + 1] == quote {
                            i += 2; // escaped quote
                            continue;
                        }
                        i += 1;
                        terminated = true;
                        break;
                    }
                    i += 1;
                }
                // Wave120: an unterminated literal swallowed the rest of
                // the statement and still validated as read-only.
                if !terminated {
                    return Err(CfError::InvalidRequest(
                        "d1_query refused (cf.d1.read is read-only): unterminated quoted literal/identifier"
                            .to_string(),
                    ));
                }
                cleaned.push(' ');
            }
            b'[' => {
                while i < bytes.len() && bytes[i] != b']' {
                    i += 1;
                }
                if i >= bytes.len() {
                    return Err(CfError::InvalidRequest(
                        "d1_query refused (cf.d1.read is read-only): unterminated [identifier]"
                            .to_string(),
                    ));
                }
                i += 1;
                cleaned.push(' ');
            }
            b'-' if i + 1 < bytes.len() && bytes[i + 1] == b'-' => {
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
                cleaned.push(' ');
            }
            b'/' if i + 1 < bytes.len() && bytes[i + 1] == b'*' => {
                i += 2;
                let mut terminated = false;
                while i + 1 < bytes.len() {
                    if bytes[i] == b'*' && bytes[i + 1] == b'/' {
                        terminated = true;
                        break;
                    }
                    i += 1;
                }
                if !terminated {
                    return Err(CfError::InvalidRequest(
                        "d1_query refused (cf.d1.read is read-only): unterminated block comment"
                            .to_string(),
                    ));
                }
                i = (i + 2).min(bytes.len());
                cleaned.push(' ');
            }
            b => {
                cleaned.push(b as char);
                i += 1;
            }
        }
    }
    let refuse = |why: &str| {
        Err(CfError::InvalidRequest(format!(
            "d1_query refused (cf.d1.read is read-only): {why}"
        )))
    };
    let trimmed = cleaned.trim().trim_end_matches(';').trim();
    if trimmed.is_empty() {
        return refuse("empty statement");
    }
    if trimmed.contains(';') {
        return refuse("multi-statement input");
    }
    let words: Vec<String> = trimmed
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .filter(|w| !w.is_empty())
        .map(|w| w.to_ascii_uppercase())
        .collect();
    const MUTATION: &[&str] = &[
        "INSERT",
        "UPDATE",
        "DELETE",
        "DROP",
        "ALTER",
        "CREATE",
        "REPLACE",
        "VACUUM",
        "ATTACH",
        "DETACH",
        "REINDEX",
        "ANALYZE",
        "PRAGMA",
        "TRIGGER",
        "INTO",
        "UPSERT",
        "GRANT",
        "REVOKE",
        "BEGIN",
        "COMMIT",
        "ROLLBACK",
        "SAVEPOINT",
        "RELEASE",
    ];
    if let Some(w) = words.iter().find(|w| MUTATION.contains(&w.as_str())) {
        return refuse(&format!("mutation/DDL keyword {w}"));
    }
    // NIM-296 row 22: SQLite file/extension functions and pragma_*
    // table-valued functions are reads in syntax only — load_extension
    // is code execution, readfile/writefile are filesystem access.
    if let Some(w) = words.iter().find(|w| {
        matches!(w.as_str(), "LOAD_EXTENSION" | "READFILE" | "WRITEFILE")
            || w.starts_with("PRAGMA_")
    }) {
        return refuse(&format!("forbidden function {w}"));
    }
    match words.first().map(|s| s.as_str()) {
        Some("SELECT") | Some("VALUES") => Ok(()),
        Some("WITH") if words.iter().any(|w| w == "SELECT") => Ok(()),
        Some("EXPLAIN")
            if words.get(1).map(|s| s.as_str()) == Some("QUERY")
                && words.get(2).map(|s| s.as_str()) == Some("PLAN") =>
        {
            Ok(())
        }
        _ => refuse("statement must start with SELECT, WITH…SELECT, VALUES or EXPLAIN QUERY PLAN"),
    }
}

/// SQL storage (Cloudflare D1 semantics): `binding` is the database
/// id (uuid) on the REST face.
pub trait D1Store {
    /// Run a read-only statement. Implementations must refuse
    /// mutation/DDL/multi-statement SQL via [`validate_read_only_sql`]
    /// before any network or binding call (row 22: a `cf.d1.read`
    /// grant cannot write).
    fn d1_query(&self, binding: &str, sql: &str, params: &[Value]) -> Result<D1Result, CfError>;
    /// Run a statement for its effects; returns statement metadata.
    fn d1_execute(&self, binding: &str, sql: &str, params: &[Value]) -> Result<D1Meta, CfError>;
}

/// Object storage (Cloudflare R2 semantics): `binding` is the bucket
/// name on the REST face.
pub trait R2Store {
    fn r2_get(&self, binding: &str, key: &str) -> Result<Option<R2Object>, CfError>;
    fn r2_put(
        &self,
        binding: &str,
        key: &str,
        body: &[u8],
        content_type: Option<&str>,
    ) -> Result<(), CfError>;
    fn r2_delete(&self, binding: &str, key: &str) -> Result<(), CfError>;
}

/// Message queues (Cloudflare Queues semantics): `binding` is the
/// queue id on the REST face.
pub trait QueueStore {
    fn queue_send(&self, binding: &str, body: &Value) -> Result<(), CfError>;
    fn queue_send_text(&self, binding: &str, body: &str) -> Result<(), CfError>;
}

// ---------------------------------------------------------------------
// Percent-encoding for path segments (keys are caller data; never let
// one reshape the URL).
// ---------------------------------------------------------------------

fn pct_encode(s: &str, keep_slash: bool) -> String {
    let mut out = String::with_capacity(s.len());
    for &b in s.as_bytes() {
        let unreserved = b.is_ascii_alphanumeric()
            || matches!(b, b'-' | b'.' | b'_' | b'~')
            || (keep_slash && b == b'/');
        if unreserved {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Wave120: KV put options were unvalidated (ttl below the documented
/// 60s minimum, ttl+expiration both sent, epoch expiration).
fn validate_kv_put_options(opts: &KvPutOptions) -> Result<(), CfError> {
    if let Some(ttl) = opts.expiration_ttl {
        if ttl < 60 {
            return Err(CfError::InvalidRequest(
                "expiration_ttl must be at least 60 seconds".to_string(),
            ));
        }
    }
    if opts.expiration_ttl.is_some() && opts.expiration.is_some() {
        return Err(CfError::InvalidRequest(
            "expiration_ttl and expiration are mutually exclusive".to_string(),
        ));
    }
    if opts.expiration == Some(0) {
        return Err(CfError::InvalidRequest(
            "expiration must be a positive unix timestamp".to_string(),
        ));
    }
    Ok(())
}

/// Wave120: KV list limit was unvalidated (0 / over the 1000 maximum).
fn validate_kv_list_options(opts: &KvListOptions) -> Result<(), CfError> {
    if let Some(limit) = opts.limit {
        if !(1..=1000).contains(&limit) {
            return Err(CfError::InvalidRequest(
                "limit must be in 1..=1000".to_string(),
            ));
        }
    }
    Ok(())
}

fn require_nonempty(what: &str, v: &str) -> Result<(), CfError> {
    if v.is_empty() {
        return Err(CfError::InvalidRequest(format!("{what} must not be empty")));
    }
    Ok(())
}

// ---------------------------------------------------------------------
// Native backend: Cloudflare REST API v4 via ref-https-transport.
// ---------------------------------------------------------------------

/// Cloudflare REST API client.  The account id and API token are
/// injected by the caller at construction; the crate never sources
/// them itself and never prints them.
pub struct CfRestClient {
    account_id: String,
    token: String,
    api_base: String,
    transport: std::sync::Arc<dyn HttpsTransport + Send + Sync>,
    timeout_ms: u64,
    max_bytes: usize,
}

// The token is a secret: Debug shows the shape, never the value.
impl fmt::Debug for CfRestClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CfRestClient")
            .field("account_id", &self.account_id)
            .field("token", &"<redacted>")
            .field("api_base", &self.api_base)
            .finish()
    }
}

impl CfRestClient {
    /// Client on the platform default transport (ureq/rustls native;
    /// `Unsupported` from the transport on wasm32).
    pub fn new(account_id: impl Into<String>, token: impl Into<String>) -> Self {
        Self::with_transport(
            account_id,
            token,
            std::sync::Arc::new(ref_https_transport::HostTransport),
        )
    }

    /// Client on a caller-supplied transport (fixtures, recorders,
    /// tests).  This is the seam the recorded-shape tests use.
    pub fn with_transport(
        account_id: impl Into<String>,
        token: impl Into<String>,
        transport: std::sync::Arc<dyn HttpsTransport + Send + Sync>,
    ) -> Self {
        CfRestClient {
            account_id: account_id.into(),
            token: token.into(),
            api_base: DEFAULT_API_BASE.to_string(),
            transport,
            timeout_ms: DEFAULT_TIMEOUT_MS,
            max_bytes: DEFAULT_MAX_BYTES,
        }
    }

    /// Override the API base (local fixtures / recorded endpoints).
    pub fn api_base(mut self, base: impl Into<String>) -> Self {
        self.api_base = base.into().trim_end_matches('/').to_string();
        self
    }

    pub fn timeout_ms(mut self, ms: u64) -> Self {
        self.timeout_ms = ms;
        self
    }

    pub fn account_id(&self) -> &str {
        &self.account_id
    }

    fn url(&self, path: &str) -> String {
        // Wave120: account_id was interpolated unencoded; a crafted id
        // reshaped the path/query. One percent-encoded segment.
        format!(
            "{}/accounts/{}{}",
            self.api_base,
            pct_encode(&self.account_id, false),
            path
        )
    }

    /// Wave120: empty/whitespace/control credentials and a malformed
    /// api_base failed only at the transport (or reshaped the URL);
    /// refuse before any request. The token goes in a header, so
    /// control/invisible/whitespace in it is header injection.
    fn validate_identity(&self) -> Result<(), CfError> {
        if self.account_id.is_empty()
            || self
                .account_id
                .chars()
                .any(|c| invisible(c) || c.is_whitespace())
        {
            return Err(CfError::InvalidRequest(
                "account_id must be non-empty without whitespace/control/invisible characters"
                    .to_string(),
            ));
        }
        if self.token.is_empty()
            || self
                .token
                .chars()
                .any(|c| invisible(c) || c.is_whitespace())
        {
            return Err(CfError::InvalidRequest(
                "api token must be non-empty without whitespace/control/invisible characters"
                    .to_string(),
            ));
        }
        let base_ok = (self.api_base.starts_with("https://")
            || self.api_base.starts_with("http://"))
            && !self
                .api_base
                .chars()
                .any(|c| invisible(c) || c.is_whitespace() || c == '?' || c == '#');
        if !base_ok {
            return Err(CfError::InvalidRequest(
                "api_base must be an http(s) URL without query/fragment/whitespace".to_string(),
            ));
        }
        Ok(())
    }

    /// One HTTP round trip.  Any status comes back as an outcome;
    /// classification is the caller's step (KV/R2 reads treat 404 as
    /// data, envelope endpoints do not).
    #[allow(clippy::type_complexity)] // local type shape; alias would obscure the contract at this site
    fn round_trip(
        &self,
        method: Method,
        path: &str,
        body: Option<Vec<u8>>,
        content_type: Option<&str>,
    ) -> Result<(u16, Vec<(String, String)>, Vec<u8>), CfError> {
        self.validate_identity()?;
        let mut req = HttpsRequest::new(method, self.url(path))
            .header("Authorization", format!("Bearer {}", self.token))
            .timeout_ms(self.timeout_ms)
            .max_bytes(self.max_bytes);
        // Local fixtures speak plain http; the real API base is
        // https and never takes this branch.
        if self.api_base.starts_with("http://") {
            req = req.allow_http(true);
        }
        if let Some(ct) = content_type {
            req = req.header("Content-Type", ct);
        }
        if let Some(b) = body {
            req = req.body(b);
        }
        let resp = self.transport.send(&req)?;
        // Wave155: a body cut at max_bytes was presented as the
        // complete KV/R2 value; the truncated flag was discarded.
        if resp.truncated {
            return Err(CfError::Api {
                status: resp.status,
                errors: vec![CfApiError {
                    code: 0,
                    message: format!(
                        "response body truncated at {} bytes; refusing to present as complete",
                        resp.body.len()
                    ),
                }],
            });
        }
        Ok((resp.status, resp.headers, resp.body))
    }

    /// Round trip for a JSON-envelope endpoint: returns the envelope's
    /// `result` on success; classifies 401/403 as `Auth`, any other
    /// failure envelope or error status as `Api`.
    fn envelope(
        &self,
        method: Method,
        path: &str,
        body: Option<Vec<u8>>,
        content_type: Option<&str>,
    ) -> Result<Value, CfError> {
        let (status, _headers, bytes) = self.round_trip(method, path, body, content_type)?;
        parse_envelope(status, &bytes)
    }

    fn json_body(v: &Value) -> Vec<u8> {
        serde_json::to_vec(v).unwrap_or_default()
    }
}

/// Classify one v4 envelope response.  `Ok(result)` only when the
/// status is 2xx AND the envelope says `success: true`.
fn parse_envelope(status: u16, bytes: &[u8]) -> Result<Value, CfError> {
    let parsed: Option<Value> = serde_json::from_slice(bytes).ok();
    let errors: Vec<CfApiError> = parsed
        .as_ref()
        .and_then(|v| v["errors"].as_array().cloned())
        .unwrap_or_default()
        .iter()
        .take(16)
        .map(|e| CfApiError {
            code: e["code"].as_i64().unwrap_or(0),
            message: bounded_echo(e["message"].as_str().unwrap_or(""), 256),
        })
        .collect();
    if status == 401 || status == 403 {
        return Err(CfError::Auth { status, errors });
    }
    let success = parsed
        .as_ref()
        .and_then(|v| v["success"].as_bool())
        .unwrap_or(false);
    if !(200..300).contains(&status) || !success {
        let errors = if errors.is_empty() {
            vec![CfApiError {
                code: 0,
                message: format!(
                    "HTTP {status} without a Cloudflare error envelope: {}",
                    bounded_echo(
                        &String::from_utf8_lossy(&bytes[..bytes.len().min(200)]),
                        200
                    )
                ),
            }]
        } else {
            errors
        };
        return Err(CfError::Api { status, errors });
    }
    Ok(parsed
        .and_then(|v| v.get("result").cloned())
        .unwrap_or(Value::Null))
}

fn meta_from(v: &Value) -> D1Meta {
    D1Meta {
        changed_db: v["changed_db"].as_bool(),
        changes: v["changes"].as_i64(),
        last_row_id: v["last_row_id"].as_i64(),
        rows_read: v["rows_read"].as_i64(),
        rows_written: v["rows_written"].as_i64(),
        duration_ms: v["duration"].as_f64(),
    }
}

/// Wave120: a present-but-mistyped meta field was indistinguishable from
/// an absent one (both became None). Absent stays None; mistyped or
/// negative-count meta is a malformed success shape.
fn validate_meta(v: &Value) -> Result<(), CfError> {
    let bad = |what: &str| {
        Err(CfError::Api {
            status: 200,
            errors: vec![CfApiError {
                code: 0,
                message: format!("malformed D1 meta: {what}"),
            }],
        })
    };
    if v.is_null() {
        return Ok(());
    }
    let Some(obj) = v.as_object() else {
        return bad("meta is not an object");
    };
    if let Some(x) = obj.get("changed_db") {
        if !x.is_boolean() && !x.is_null() {
            return bad("changed_db is not a boolean");
        }
    }
    for field in ["changes", "rows_read", "rows_written"] {
        if let Some(x) = obj.get(field) {
            match x.as_i64() {
                Some(n) if n >= 0 => {}
                _ if x.is_null() => {}
                _ => return bad(field),
            }
        }
    }
    if let Some(x) = obj.get("last_row_id") {
        if x.as_i64().is_none() && !x.is_null() {
            return bad("last_row_id is not an integer");
        }
    }
    if let Some(x) = obj.get("duration") {
        match x.as_f64() {
            Some(d) if d.is_finite() && d >= 0.0 => {}
            _ if x.is_null() => {}
            _ => return bad("duration"),
        }
    }
    Ok(())
}

/// Wave120: kv_list silently invented an empty page from a malformed
/// success shape (mistyped keys/cursor/list_complete, nameless keys).
fn parse_kv_list_page(result: &Value) -> Result<KvListPage, CfError> {
    let bad = |what: &str| {
        Err(CfError::Api {
            status: 200,
            errors: vec![CfApiError {
                code: 0,
                message: format!("malformed KV list result: {what}"),
            }],
        })
    };
    let Some(raw_keys) = result["keys"].as_array() else {
        return bad("keys is not an array");
    };
    let mut keys = Vec::with_capacity(raw_keys.len());
    for k in raw_keys {
        let Some(name) = k["name"].as_str().filter(|n| !n.is_empty()) else {
            return bad("key without a non-empty name");
        };
        let expiration = match k.get("expiration") {
            None | Some(Value::Null) => None,
            Some(x) => match x.as_i64() {
                Some(n) => Some(n),
                None => return bad("key expiration is not an integer"),
            },
        };
        keys.push(KvKey {
            name: name.to_string(),
            expiration,
            metadata: if k["metadata"].is_null() {
                None
            } else {
                Some(k["metadata"].clone())
            },
        });
    }
    let Some(list_complete) = result["list_complete"].as_bool() else {
        return bad("list_complete is not a boolean");
    };
    let cursor = match result.get("cursor") {
        None | Some(Value::Null) => None,
        Some(x) => match x.as_str().filter(|c| !c.is_empty()) {
            Some(c) => Some(c.to_string()),
            None => return bad("cursor is not a non-empty string"),
        },
    };
    if !list_complete && cursor.is_none() {
        return bad("incomplete page without a cursor");
    }
    Ok(KvListPage {
        keys,
        list_complete,
        cursor,
    })
}

/// Parse one D1 statement result out of the envelope `result` array.
fn d1_statement(result: Value, status_what: &str) -> Result<(Vec<Value>, D1Meta), CfError> {
    // Wave120: an empty/mistyped statement result silently became zero
    // rows with default meta. A success shape must say so.
    let bad = |what: &str| {
        Err(CfError::Api {
            status: 200,
            errors: vec![CfApiError {
                code: 0,
                message: format!("{status_what}: malformed D1 statement result: {what}"),
            }],
        })
    };
    let Some(arr) = result.as_array() else {
        return bad("result is not an array");
    };
    let Some(first) = arr.first() else {
        return bad("result array is empty");
    };
    if first["success"].as_bool() == Some(false) {
        let msg = bounded_echo(
            first["error"]
                .as_str()
                .unwrap_or("D1 statement failed without an error message"),
            256,
        );
        return Err(CfError::Api {
            status: 200,
            errors: vec![CfApiError {
                code: 0,
                message: format!("{status_what}: {msg}"),
            }],
        });
    }
    if first["success"].as_bool() != Some(true) {
        return bad("statement success is not true");
    }
    let Some(rows) = first["results"].as_array() else {
        return bad("results is not an array");
    };
    validate_meta(&first["meta"])?;
    Ok((rows.clone(), meta_from(&first["meta"])))
}

impl KvStore for CfRestClient {
    fn kv_get(&self, binding: &str, key: &str) -> Result<Option<Vec<u8>>, CfError> {
        require_nonempty("namespace id", binding)?;
        require_nonempty("key", key)?;
        let path = format!(
            "/storage/kv/namespaces/{}/values/{}",
            pct_encode(binding, false),
            pct_encode(key, false)
        );
        let (status, _h, bytes) = self.round_trip(Method::Get, &path, None, None)?;
        match status {
            200 => Ok(Some(bytes)),
            // KV answers a missing key with 404 (error 10009): that is
            // a miss, not a failure.
            404 => Ok(None),
            _ => {
                // Wave120: an unexpected 2xx success envelope was read
                // as a miss. Only 200 is a value, only 404 is a miss.
                parse_envelope(status, &bytes)?;
                Err(CfError::Api {
                    status,
                    errors: vec![CfApiError {
                        code: 0,
                        message: format!("unexpected HTTP {status} for KV get"),
                    }],
                })
            }
        }
    }

    fn kv_put(
        &self,
        binding: &str,
        key: &str,
        value: &[u8],
        opts: &KvPutOptions,
    ) -> Result<(), CfError> {
        require_nonempty("namespace id", binding)?;
        require_nonempty("key", key)?;
        validate_kv_put_options(opts)?;
        let mut path = format!(
            "/storage/kv/namespaces/{}/values/{}",
            pct_encode(binding, false),
            pct_encode(key, false)
        );
        let mut q: Vec<String> = vec![];
        if let Some(ttl) = opts.expiration_ttl {
            q.push(format!("expiration_ttl={ttl}"));
        }
        if let Some(exp) = opts.expiration {
            q.push(format!("expiration={exp}"));
        }
        if !q.is_empty() {
            path = format!("{path}?{}", q.join("&"));
        }
        self.envelope(
            Method::Put,
            &path,
            Some(value.to_vec()),
            Some("application/octet-stream"),
        )?;
        Ok(())
    }

    fn kv_delete(&self, binding: &str, key: &str) -> Result<(), CfError> {
        require_nonempty("namespace id", binding)?;
        require_nonempty("key", key)?;
        let path = format!(
            "/storage/kv/namespaces/{}/values/{}",
            pct_encode(binding, false),
            pct_encode(key, false)
        );
        let (status, _h, bytes) = self.round_trip(Method::Delete, &path, None, None)?;
        // Delete is idempotent here: a 404 for an already-absent key
        // is the desired end state, not an error.
        if status == 404 {
            return Ok(());
        }
        parse_envelope(status, &bytes)?;
        Ok(())
    }

    fn kv_list(&self, binding: &str, opts: &KvListOptions) -> Result<KvListPage, CfError> {
        require_nonempty("namespace id", binding)?;
        validate_kv_list_options(opts)?;
        let mut path = format!("/storage/kv/namespaces/{}/keys", pct_encode(binding, false));
        let mut q: Vec<String> = vec![];
        if let Some(p) = &opts.prefix {
            q.push(format!("prefix={}", pct_encode(p, false)));
        }
        if let Some(l) = opts.limit {
            q.push(format!("limit={l}"));
        }
        if let Some(c) = &opts.cursor {
            q.push(format!("cursor={}", pct_encode(c, false)));
        }
        if !q.is_empty() {
            path = format!("{path}?{}", q.join("&"));
        }
        let result = self.envelope(Method::Get, &path, None, None)?;
        parse_kv_list_page(&result)
    }
}

impl D1Store for CfRestClient {
    fn d1_query(&self, binding: &str, sql: &str, params: &[Value]) -> Result<D1Result, CfError> {
        require_nonempty("database id", binding)?;
        require_nonempty("sql", sql)?;
        validate_read_only_sql(sql)?;
        let path = format!("/d1/database/{}/query", pct_encode(binding, false));
        let body = serde_json::json!({"sql": sql, "params": params});
        let result = self.envelope(
            Method::Post,
            &path,
            Some(Self::json_body(&body)),
            Some("application/json"),
        )?;
        let (results, meta) = d1_statement(result, "d1 query")?;
        Ok(D1Result { results, meta })
    }

    fn d1_execute(&self, binding: &str, sql: &str, params: &[Value]) -> Result<D1Meta, CfError> {
        require_nonempty("database id", binding)?;
        require_nonempty("sql", sql)?;
        let path = format!("/d1/database/{}/execute", pct_encode(binding, false));
        let body = serde_json::json!({"sql": sql, "params": params});
        let result = self.envelope(
            Method::Post,
            &path,
            Some(Self::json_body(&body)),
            Some("application/json"),
        )?;
        let (_rows, meta) = d1_statement(result, "d1 execute")?;
        Ok(meta)
    }
}

impl R2Store for CfRestClient {
    fn r2_get(&self, binding: &str, key: &str) -> Result<Option<R2Object>, CfError> {
        require_nonempty("bucket", binding)?;
        require_nonempty("key", key)?;
        let path = format!(
            "/r2/buckets/{}/objects/{}",
            pct_encode(binding, false),
            pct_encode(key, true)
        );
        let (status, headers, bytes) = self.round_trip(Method::Get, &path, None, None)?;
        match status {
            200 => {
                let header = |name: &str| {
                    headers
                        .iter()
                        .find(|(k, _)| k.eq_ignore_ascii_case(name))
                        .map(|(_, v)| v.clone())
                };
                Ok(Some(R2Object {
                    size: Some(bytes.len() as u64),
                    body: bytes,
                    content_type: header("content-type"),
                    etag: header("etag"),
                }))
            }
            404 => Ok(None),
            _ => {
                parse_envelope(status, &bytes)?;
                Err(CfError::Api {
                    status,
                    errors: vec![CfApiError {
                        code: 0,
                        message: format!("unexpected HTTP {status} for R2 get"),
                    }],
                })
            }
        }
    }

    fn r2_put(
        &self,
        binding: &str,
        key: &str,
        body: &[u8],
        content_type: Option<&str>,
    ) -> Result<(), CfError> {
        require_nonempty("bucket", binding)?;
        require_nonempty("key", key)?;
        if let Some(ct) = content_type {
            if ct.is_empty() || ct.chars().count() > 256 || ct.chars().any(invisible) {
                return Err(CfError::InvalidRequest(
                    "content_type must be non-empty, <=256 chars, no control/invisible characters"
                        .to_string(),
                ));
            }
        }
        let path = format!(
            "/r2/buckets/{}/objects/{}",
            pct_encode(binding, false),
            pct_encode(key, true)
        );
        let (status, _h, bytes) = self.round_trip(
            Method::Put,
            &path,
            Some(body.to_vec()),
            Some(content_type.unwrap_or("application/octet-stream")),
        )?;
        if (200..300).contains(&status) {
            // The object PUT answers with a JSON envelope on success,
            // but a bare 2xx is success whatever the body shape; only
            // an explicit success:false demotes it.
            if let Ok(v) = serde_json::from_slice::<Value>(&bytes) {
                if v["success"].as_bool() == Some(false) {
                    parse_envelope(status, &bytes)?;
                }
            }
            return Ok(());
        }
        parse_envelope(status, &bytes)?;
        Ok(())
    }

    fn r2_delete(&self, binding: &str, key: &str) -> Result<(), CfError> {
        require_nonempty("bucket", binding)?;
        require_nonempty("key", key)?;
        let path = format!(
            "/r2/buckets/{}/objects/{}",
            pct_encode(binding, false),
            pct_encode(key, true)
        );
        let (status, _h, bytes) = self.round_trip(Method::Delete, &path, None, None)?;
        if status == 404 {
            return Ok(());
        }
        if (200..300).contains(&status) {
            // Wave120: an explicit success:false on a 200 was ignored
            // (r2_put already checked; delete did not).
            if let Ok(v) = serde_json::from_slice::<Value>(&bytes) {
                if v["success"].as_bool() == Some(false) {
                    parse_envelope(status, &bytes)?;
                }
            }
            return Ok(());
        }
        parse_envelope(status, &bytes)?;
        Ok(())
    }
}

impl QueueStore for CfRestClient {
    fn queue_send(&self, binding: &str, body: &Value) -> Result<(), CfError> {
        require_nonempty("queue id", binding)?;
        let path = format!("/queues/{}/messages", pct_encode(binding, false));
        let payload = serde_json::json!({"body": body});
        self.envelope(
            Method::Post,
            &path,
            Some(Self::json_body(&payload)),
            Some("application/json"),
        )?;
        Ok(())
    }

    fn queue_send_text(&self, binding: &str, body: &str) -> Result<(), CfError> {
        require_nonempty("queue id", binding)?;
        let path = format!("/queues/{}/messages", pct_encode(binding, false));
        let payload = serde_json::json!({"body": body, "content_type": "text"});
        self.envelope(
            Method::Post,
            &path,
            Some(Self::json_body(&payload)),
            Some("application/json"),
        )?;
        Ok(())
    }
}

// ---------------------------------------------------------------------
// Wasm backend: Workers runtime bindings via wasm-bindgen / js-sys.
//
// The caller (the worker's entry point) owns the `env` object and
// hands it over once: `CfBindings::new(env)`.  Each accessor resolves
// one named binding off it and checks the expected methods exist, so
// a missing or mistyped binding fails as `CfError::Binding` at
// lookup time, not as a JS TypeError mid-operation.
// ---------------------------------------------------------------------

#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
pub mod wasm_bindings {
    use super::*;
    use wasm_bindgen::{JsCast, JsValue};
    use wasm_bindgen_futures::JsFuture;

    fn binding_err(what: &str, e: JsValue) -> CfError {
        CfError::Binding(format!("{what}: {e:?}"))
    }

    fn get_prop(obj: &JsValue, name: &str) -> Result<JsValue, CfError> {
        js_sys::Reflect::get(obj, &JsValue::from_str(name))
            .map_err(|e| binding_err(&format!("read property {name}"), e))
    }

    fn call0(obj: &JsValue, method: &str) -> Result<JsValue, CfError> {
        call(obj, method, &js_sys::Array::new())
    }

    fn call1(obj: &JsValue, method: &str, a: &JsValue) -> Result<JsValue, CfError> {
        let args = js_sys::Array::new();
        args.push(a);
        call(obj, method, &args)
    }

    fn call2(obj: &JsValue, method: &str, a: &JsValue, b: &JsValue) -> Result<JsValue, CfError> {
        let args = js_sys::Array::new();
        args.push(a);
        args.push(b);
        call(obj, method, &args)
    }

    fn call(obj: &JsValue, method: &str, args: &js_sys::Array) -> Result<JsValue, CfError> {
        let f = get_prop(obj, method)?;
        let func: &js_sys::Function = f.dyn_ref().ok_or_else(|| {
            CfError::Binding(format!("binding member {method} is not a function"))
        })?;
        js_sys::Reflect::apply(func, obj, args)
            .map_err(|e| binding_err(&format!("call {method}"), e))
    }

    async fn awaited(v: JsValue, what: &str) -> Result<JsValue, CfError> {
        let promise: js_sys::Promise = v
            .dyn_into()
            .map_err(|_| CfError::Binding(format!("{what} did not return a promise")))?;
        JsFuture::from(promise)
            .await
            .map_err(|e| binding_err(what, e))
    }

    fn json_parse(text: &str) -> Result<JsValue, CfError> {
        js_sys::JSON::parse(text).map_err(|e| binding_err("JSON.parse", e))
    }

    fn value_to_js(v: &Value) -> Result<JsValue, CfError> {
        json_parse(&serde_json::to_string(v).unwrap_or_else(|_| "null".to_string()))
    }

    fn js_to_value(v: &JsValue) -> Value {
        let text = js_sys::JSON::stringify(v)
            .ok()
            .map(|s| String::from(s))
            .unwrap_or_else(|| "null".to_string());
        serde_json::from_str(&text).unwrap_or(Value::Null)
    }

    fn resolve_binding(env: &JsValue, name: &str, methods: &[&str]) -> Result<JsValue, CfError> {
        if name.is_empty() {
            return Err(CfError::InvalidRequest(
                "binding name must not be empty".to_string(),
            ));
        }
        let b = get_prop(env, name)?;
        if b.is_undefined() || b.is_null() {
            return Err(CfError::Binding(format!(
                "no binding named {name} on the worker env"
            )));
        }
        for m in methods {
            let f = get_prop(&b, m)?;
            if f.dyn_ref::<js_sys::Function>().is_none() {
                return Err(CfError::Binding(format!(
                    "binding {name} has no method {m} (wrong binding type?)"
                )));
            }
        }
        Ok(b)
    }

    /// The worker's binding set.  Construct once from the `env`
    /// object the runtime passes to the fetch/scheduled handler.
    pub struct CfBindings {
        env: JsValue,
    }

    impl CfBindings {
        pub fn new(env: JsValue) -> Self {
            CfBindings { env }
        }

        pub fn kv(&self, binding: &str) -> Result<WasmKv, CfError> {
            Ok(WasmKv {
                inner: resolve_binding(&self.env, binding, &["get", "put", "delete", "list"])?,
            })
        }

        pub fn d1(&self, binding: &str) -> Result<WasmD1, CfError> {
            Ok(WasmD1 {
                inner: resolve_binding(&self.env, binding, &["prepare"])?,
            })
        }

        pub fn r2(&self, binding: &str) -> Result<WasmR2, CfError> {
            Ok(WasmR2 {
                inner: resolve_binding(&self.env, binding, &["get", "put", "delete", "head"])?,
            })
        }

        pub fn queue(&self, binding: &str) -> Result<WasmQueue, CfError> {
            Ok(WasmQueue {
                inner: resolve_binding(&self.env, binding, &["send"])?,
            })
        }
    }

    // -- KV ------------------------------------------------------------

    pub struct WasmKv {
        inner: JsValue,
    }

    impl WasmKv {
        pub async fn get_text(&self, key: &str) -> Result<Option<String>, CfError> {
            require_nonempty("key", key)?;
            let p = call2(
                &self.inner,
                "get",
                &JsValue::from_str(key),
                &JsValue::from_str("text"),
            )?;
            let v = awaited(p, "kv.get").await?;
            if v.is_null() || v.is_undefined() {
                return Ok(None);
            }
            // Wave120: a non-string resolution was read as a miss.
            match v.as_string() {
                Some(text) => Ok(Some(text)),
                None => Err(CfError::Binding(
                    "kv.get resolved to a non-string".to_string(),
                )),
            }
        }

        pub async fn get_bytes(&self, key: &str) -> Result<Option<Vec<u8>>, CfError> {
            require_nonempty("key", key)?;
            let p = call2(
                &self.inner,
                "get",
                &JsValue::from_str(key),
                &JsValue::from_str("arrayBuffer"),
            )?;
            let v = awaited(p, "kv.get").await?;
            if v.is_null() || v.is_undefined() {
                return Ok(None);
            }
            Ok(Some(js_sys::Uint8Array::new(&v).to_vec()))
        }

        pub async fn put_text(
            &self,
            key: &str,
            value: &str,
            opts: &KvPutOptions,
        ) -> Result<(), CfError> {
            self.put_js(key, &JsValue::from_str(value), opts).await
        }

        pub async fn put_bytes(
            &self,
            key: &str,
            value: &[u8],
            opts: &KvPutOptions,
        ) -> Result<(), CfError> {
            let arr = js_sys::Uint8Array::from(value);
            self.put_js(key, &arr.into(), opts).await
        }

        async fn put_js(
            &self,
            key: &str,
            value: &JsValue,
            opts: &KvPutOptions,
        ) -> Result<(), CfError> {
            require_nonempty("key", key)?;
            validate_kv_put_options(opts)?;
            let options = js_sys::Object::new();
            if let Some(ttl) = opts.expiration_ttl {
                js_sys::Reflect::set(
                    &options,
                    &JsValue::from_str("expirationTtl"),
                    &JsValue::from_f64(ttl as f64),
                )
                .map_err(|e| binding_err("set expirationTtl", e))?;
            }
            if let Some(exp) = opts.expiration {
                js_sys::Reflect::set(
                    &options,
                    &JsValue::from_str("expiration"),
                    &JsValue::from_f64(exp as f64),
                )
                .map_err(|e| binding_err("set expiration", e))?;
            }
            let args = js_sys::Array::new();
            args.push(&JsValue::from_str(key));
            args.push(value);
            args.push(&options.into());
            let p = call(&self.inner, "put", &args)?;
            awaited(p, "kv.put").await?;
            Ok(())
        }

        pub async fn delete(&self, key: &str) -> Result<(), CfError> {
            require_nonempty("key", key)?;
            let p = call1(&self.inner, "delete", &JsValue::from_str(key))?;
            awaited(p, "kv.delete").await?;
            Ok(())
        }

        pub async fn list(&self, opts: &KvListOptions) -> Result<KvListPage, CfError> {
            validate_kv_list_options(opts)?;
            let options = js_sys::Object::new();
            if let Some(p) = &opts.prefix {
                js_sys::Reflect::set(
                    &options,
                    &JsValue::from_str("prefix"),
                    &JsValue::from_str(p),
                )
                .map_err(|e| binding_err("set prefix", e))?;
            }
            if let Some(l) = opts.limit {
                js_sys::Reflect::set(
                    &options,
                    &JsValue::from_str("limit"),
                    &JsValue::from_f64(l as f64),
                )
                .map_err(|e| binding_err("set limit", e))?;
            }
            if let Some(c) = &opts.cursor {
                js_sys::Reflect::set(
                    &options,
                    &JsValue::from_str("cursor"),
                    &JsValue::from_str(c),
                )
                .map_err(|e| binding_err("set cursor", e))?;
            }
            let p = call1(&self.inner, "list", &options.into())?;
            let v = awaited(p, "kv.list").await?;
            let page = js_to_value(&v);
            parse_kv_list_page(&page)
        }
    }

    // -- D1 ------------------------------------------------------------

    pub struct WasmD1 {
        inner: JsValue,
    }

    impl WasmD1 {
        fn prepare_bound(&self, sql: &str, params: &[Value]) -> Result<JsValue, CfError> {
            require_nonempty("sql", sql)?;
            let stmt = call1(&self.inner, "prepare", &JsValue::from_str(sql))?;
            if params.is_empty() {
                return Ok(stmt);
            }
            let args = js_sys::Array::new();
            for p in params {
                args.push(&value_to_js(p)?);
            }
            call(&stmt, "bind", &args)
        }

        pub async fn query(&self, sql: &str, params: &[Value]) -> Result<D1Result, CfError> {
            validate_read_only_sql(sql)?;
            let stmt = self.prepare_bound(sql, params)?;
            let p = call0(&stmt, "all")?;
            let v = awaited(p, "d1.all").await?;
            let out = js_to_value(&v);
            if out["success"].as_bool() == Some(false) {
                return Err(CfError::Binding(format!(
                    "d1 query failed: {}",
                    out["error"].as_str().unwrap_or("unknown error")
                )));
            }
            let Some(results) = out["results"].as_array() else {
                return Err(CfError::Binding(
                    "d1 query results is not an array".to_string(),
                ));
            };
            validate_meta(&out["meta"])?;
            Ok(D1Result {
                results: results.clone(),
                meta: meta_from(&out["meta"]),
            })
        }

        pub async fn execute(&self, sql: &str, params: &[Value]) -> Result<D1Meta, CfError> {
            let stmt = self.prepare_bound(sql, params)?;
            let p = call0(&stmt, "run")?;
            let v = awaited(p, "d1.run").await?;
            let out = js_to_value(&v);
            if out["success"].as_bool() == Some(false) {
                return Err(CfError::Binding(format!(
                    "d1 execute failed: {}",
                    out["error"].as_str().unwrap_or("unknown error")
                )));
            }
            validate_meta(&out["meta"])?;
            Ok(meta_from(&out["meta"]))
        }
    }

    // -- R2 ------------------------------------------------------------

    pub struct WasmR2 {
        inner: JsValue,
    }

    /// A live R2 object handle.  Metadata is read synchronously off
    /// the object; the body is available as bytes, as text, or as the
    /// raw ReadableStream (`body_stream`) for streaming consumers —
    /// the stream is passed through untouched, never buffered here.
    pub struct WasmR2Object {
        inner: JsValue,
    }

    impl WasmR2Object {
        pub fn key(&self) -> String {
            get_prop(&self.inner, "key")
                .ok()
                .and_then(|v| v.as_string())
                .unwrap_or_default()
        }

        pub fn size(&self) -> Option<u64> {
            get_prop(&self.inner, "size")
                .ok()
                .and_then(|v| v.as_f64())
                .filter(|n| n.is_finite() && *n >= 0.0)
                .map(|n| n as u64)
        }

        pub fn etag(&self) -> Option<String> {
            get_prop(&self.inner, "etag")
                .ok()
                .and_then(|v| v.as_string())
        }

        pub fn content_type(&self) -> Option<String> {
            let meta = get_prop(&self.inner, "httpMetadata").ok()?;
            get_prop(&meta, "contentType")
                .ok()
                .and_then(|v| v.as_string())
        }

        /// The raw `ReadableStream` body, for streaming consumers.
        pub fn body_stream(&self) -> Result<JsValue, CfError> {
            get_prop(&self.inner, "body")
        }

        pub async fn bytes(&self) -> Result<Vec<u8>, CfError> {
            let p = call0(&self.inner, "arrayBuffer")?;
            let v = awaited(p, "r2.arrayBuffer").await?;
            Ok(js_sys::Uint8Array::new(&v).to_vec())
        }

        pub async fn text(&self) -> Result<String, CfError> {
            let p = call0(&self.inner, "text")?;
            let v = awaited(p, "r2.text").await?;
            v.as_string()
                .ok_or_else(|| CfError::Binding("r2.text resolved to a non-string".to_string()))
        }
    }

    /// What a wasm `r2_put` can carry: buffered bytes/text, or a raw
    /// stream/value handed straight to the binding (streaming puts).
    pub enum R2PutData<'a> {
        Bytes(&'a [u8]),
        Text(&'a str),
        Raw(JsValue),
    }

    impl WasmR2 {
        pub async fn get(&self, key: &str) -> Result<Option<WasmR2Object>, CfError> {
            require_nonempty("key", key)?;
            let p = call1(&self.inner, "get", &JsValue::from_str(key))?;
            let v = awaited(p, "r2.get").await?;
            if v.is_null() || v.is_undefined() {
                return Ok(None);
            }
            Ok(Some(WasmR2Object { inner: v }))
        }

        /// Metadata only (`head`): `Some` without a body stream.
        pub async fn head(&self, key: &str) -> Result<Option<WasmR2Object>, CfError> {
            require_nonempty("key", key)?;
            let p = call1(&self.inner, "head", &JsValue::from_str(key))?;
            let v = awaited(p, "r2.head").await?;
            if v.is_null() || v.is_undefined() {
                return Ok(None);
            }
            Ok(Some(WasmR2Object { inner: v }))
        }

        pub async fn put(
            &self,
            key: &str,
            data: R2PutData<'_>,
            content_type: Option<&str>,
        ) -> Result<(), CfError> {
            require_nonempty("key", key)?;
            let value: JsValue = match data {
                R2PutData::Bytes(b) => js_sys::Uint8Array::from(b).into(),
                R2PutData::Text(t) => JsValue::from_str(t),
                R2PutData::Raw(v) => v,
            };
            let args = js_sys::Array::new();
            args.push(&JsValue::from_str(key));
            args.push(&value);
            if let Some(ct) = content_type {
                let meta = js_sys::Object::new();
                js_sys::Reflect::set(
                    &meta,
                    &JsValue::from_str("contentType"),
                    &JsValue::from_str(ct),
                )
                .map_err(|e| binding_err("set contentType", e))?;
                let options = js_sys::Object::new();
                js_sys::Reflect::set(&options, &JsValue::from_str("httpMetadata"), &meta.into())
                    .map_err(|e| binding_err("set httpMetadata", e))?;
                args.push(&options.into());
            }
            let p = call(&self.inner, "put", &args)?;
            awaited(p, "r2.put").await?;
            Ok(())
        }

        pub async fn delete(&self, key: &str) -> Result<(), CfError> {
            require_nonempty("key", key)?;
            let p = call1(&self.inner, "delete", &JsValue::from_str(key))?;
            awaited(p, "r2.delete").await?;
            Ok(())
        }
    }

    // -- Queues --------------------------------------------------------

    pub struct WasmQueue {
        inner: JsValue,
    }

    impl WasmQueue {
        pub async fn send(&self, body: &Value) -> Result<(), CfError> {
            let js = value_to_js(body)?;
            let p = call1(&self.inner, "send", &js)?;
            awaited(p, "queue.send").await?;
            Ok(())
        }

        pub async fn send_text(&self, body: &str) -> Result<(), CfError> {
            let options = js_sys::Object::new();
            js_sys::Reflect::set(
                &options,
                &JsValue::from_str("contentType"),
                &JsValue::from_str("text"),
            )
            .map_err(|e| binding_err("set contentType", e))?;
            let p = call2(
                &self.inner,
                "send",
                &JsValue::from_str(body),
                &options.into(),
            )?;
            awaited(p, "queue.send").await?;
            Ok(())
        }
    }
}

// ---------------------------------------------------------------------
// Organelle trait surface (codon `cs`).
// ---------------------------------------------------------------------

#[cfg(feature = "organelle")]
fn manifest() -> OrganelleManifest {
    // Wave120: schemas were open (no additionalProperties), key was
    // declared optional for ops that require it, and queue body was
    // required but undeclared.
    let binding_key = serde_json::json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["binding", "key"],
        "properties": {
            "binding": {"type": "string", "minLength": 1, "maxLength": 4096},
            "key": {"type": "string", "minLength": 1, "maxLength": 4096}
        }
    });
    let binding_sql = serde_json::json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["binding", "sql"],
        "properties": {
            "binding": {"type": "string", "minLength": 1, "maxLength": 4096},
            "sql": {"type": "string", "minLength": 1},
            "params": {"type": "array"}
        }
    });
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "cf-storage".to_string(),
        codon: "cs".to_string(),
        version: "1.0.0".to_string(),
        description:
            "Cloudflare storage backends (KV / D1 / R2 / Queues) behind the estate store contracts, via the REST API; truncated responses refused; binding/account identities no whitespace/invisible/control; missing/null/mistyped fields distinct"
                .to_string(),
        contracts: vec![
            Contract {
                op: "kv_get".to_string(),
                description: "read a KV value by key (binding = namespace id); value returned as text".to_string(),
                input_schema: binding_key.clone(),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: Some("cf.kv.read".to_string()),
            },
            Contract {
                op: "kv_put".to_string(),
                description: "write a KV value (binding = namespace id); value_text, optional expiration_ttl seconds".to_string(),
                input_schema: serde_json::json!({
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["binding", "key", "value_text"],
                    "properties": {
                        "binding": {"type": "string", "minLength": 1, "maxLength": 4096},
                        "key": {"type": "string", "minLength": 1, "maxLength": 4096},
                        "value_text": {"type": "string"},
                        "expiration_ttl": {"type": "integer", "minimum": 60}
                    }
                }),
                mutation_class: Some(MutationClass::Write),
                required_capability: Some("cf.kv.write".to_string()),
            },
            Contract {
                op: "kv_delete".to_string(),
                description: "delete a KV key (binding = namespace id); idempotent".to_string(),
                input_schema: binding_key.clone(),
                mutation_class: Some(MutationClass::Write),
                required_capability: Some("cf.kv.write".to_string()),
            },
            Contract {
                op: "kv_list".to_string(),
                description: "list KV keys (binding = namespace id); optional prefix / limit / cursor".to_string(),
                input_schema: serde_json::json!({
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["binding"],
                    "properties": {
                        "binding": {"type": "string", "minLength": 1, "maxLength": 4096},
                        "prefix": {"type": "string", "maxLength": 4096},
                        "limit": {"type": "integer", "minimum": 1, "maximum": 1000},
                        "cursor": {"type": "string", "minLength": 1, "maxLength": 4096}
                    }
                }),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: Some("cf.kv.read".to_string()),
            },
            Contract {
                op: "d1_query".to_string(),
                description: "run a read-only D1 statement (binding = database id); mutation/DDL/multi-statement SQL is refused before any network call".to_string(),
                input_schema: binding_sql.clone(),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: Some("cf.d1.read".to_string()),
            },
            Contract {
                op: "d1_execute".to_string(),
                description: "run a D1 statement for its effects (binding = database id); returns statement metadata".to_string(),
                input_schema: binding_sql.clone(),
                mutation_class: Some(MutationClass::Write),
                required_capability: Some("cf.d1.write".to_string()),
            },
            Contract {
                op: "r2_get".to_string(),
                description: "read an R2 object (binding = bucket name); body returned as text".to_string(),
                input_schema: binding_key.clone(),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: Some("cf.r2.read".to_string()),
            },
            Contract {
                op: "r2_put".to_string(),
                description: "write an R2 object (binding = bucket name); value_text, optional content_type".to_string(),
                input_schema: serde_json::json!({
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["binding", "key", "value_text"],
                    "properties": {
                        "binding": {"type": "string", "minLength": 1, "maxLength": 4096},
                        "key": {"type": "string", "minLength": 1, "maxLength": 4096},
                        "value_text": {"type": "string"},
                        "content_type": {"type": "string", "minLength": 1, "maxLength": 256}
                    }
                }),
                mutation_class: Some(MutationClass::Write),
                required_capability: Some("cf.r2.write".to_string()),
            },
            Contract {
                op: "r2_delete".to_string(),
                description: "delete an R2 object (binding = bucket name); idempotent".to_string(),
                input_schema: binding_key.clone(),
                mutation_class: Some(MutationClass::Write),
                required_capability: Some("cf.r2.write".to_string()),
            },
            Contract {
                op: "queue_send".to_string(),
                description: "send one message to a Queue (binding = queue id); body is any JSON value".to_string(),
                input_schema: serde_json::json!({
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["binding", "body"],
                    "properties": {
                        "binding": {"type": "string", "minLength": 1, "maxLength": 4096},
                        "body": {}
                    }
                }),
                mutation_class: Some(MutationClass::Write),
                required_capability: Some("cf.queue.send".to_string()),
            },
        ],
        authority: Authority {
            mutation_class: MutationClass::Write,
            declared_valence: Valence::Candidate,
            required_capability: None,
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
pub struct CfStorage {
    manifest: OrganelleManifest,
    client: Option<std::sync::Arc<CfRestClient>>,
}

#[cfg(feature = "organelle")]
pub fn organelle() -> Arc<dyn Organelle> {
    // Configuration is injected by the host process through its
    // environment: CF_ACCOUNT_ID + CF_API_TOKEN.  The crate reads
    // nothing else and nothing from disk.  Absent either, the
    // organelle registers unconfigured and every op fails honestly.
    let client = match (
        std::env::var("CF_ACCOUNT_ID"),
        std::env::var("CF_API_TOKEN"),
    ) {
        (Ok(acct), Ok(token)) if !acct.is_empty() && !token.is_empty() => {
            Some(std::sync::Arc::new(CfRestClient::new(acct, token)))
        }
        _ => None,
    };
    Arc::new(CfStorage {
        manifest: manifest(),
        client,
    })
}

#[cfg(feature = "organelle")]
pub fn organelle_with_client(client: std::sync::Arc<CfRestClient>) -> Arc<dyn Organelle> {
    Arc::new(CfStorage {
        manifest: manifest(),
        client: Some(client),
    })
}

#[cfg(feature = "organelle")]
impl CfStorage {
    fn client(&self) -> Result<&CfRestClient, OrganelleError> {
        self.client.as_deref().ok_or_else(|| {
            OrganelleError::failed(
                "cf-storage: not configured (inject a CfRestClient or set CF_ACCOUNT_ID + CF_API_TOKEN in the host environment)",
            )
        })
    }
}

#[cfg(feature = "organelle")]
fn meta_json(m: &D1Meta) -> Value {
    serde_json::json!({
        "changed_db": m.changed_db,
        "changes": m.changes,
        "last_row_id": m.last_row_id,
        "rows_read": m.rows_read,
        "rows_written": m.rows_written,
        "duration_ms": m.duration_ms,
    })
}

#[cfg(feature = "organelle")]
impl Organelle for CfStorage {
    fn manifest(&self) -> OrganelleManifest {
        self.manifest.clone()
    }

    fn handle(
        &self,
        _ctx: &CallContext,
        _host: &dyn HostRef,
        op: &str,
        input: Value,
    ) -> Result<Value, OrganelleError> {
        // Wave120: the surface silently defaulted missing/mistyped
        // fields (missing value_text wrote "", mistyped params became
        // [], missing queue body sent null, limit truncated through
        // `as u32`, unknown fields ignored, unknown-op echo unbounded).
        // Validate exactly, before the client/config check, so invalid
        // input never reaches the transport.
        fn rejected(msg: impl Into<String>) -> OrganelleError {
            OrganelleError::new("rejected", msg)
        }
        let allowed: &[&str] = match op {
            "kv_get" | "kv_delete" | "r2_get" | "r2_delete" => &["binding", "key"],
            "kv_put" => &["binding", "key", "value_text", "expiration_ttl"],
            "kv_list" => &["binding", "prefix", "limit", "cursor"],
            "d1_query" | "d1_execute" => &["binding", "sql", "params"],
            "r2_put" => &["binding", "key", "value_text", "content_type"],
            "queue_send" => &["binding", "body"],
            _ => {
                return Err(OrganelleError::not_found(format!(
                    "unknown op {}",
                    bounded_echo(op, 64)
                )))
            }
        };
        let obj = input
            .as_object()
            .ok_or_else(|| rejected(format!("input must be an object, got {}", shape(&input))))?;
        for k in obj.keys() {
            if !allowed.contains(&k.as_str()) {
                return Err(rejected(format!("unknown field {}", bounded_echo(k, 64))));
            }
        }
        let req_str =
            |field: &str, allow_empty: bool, max_chars: usize| -> Result<&str, OrganelleError> {
                let raw = obj
                    .get(field)
                    .ok_or_else(|| rejected(format!("{field}: missing required field")))?;
                let v = raw.as_str().ok_or_else(|| {
                    rejected(format!("{field} must be a string, got {}", shape(raw)))
                })?;
                if (!allow_empty && v.is_empty()) || v.chars().count() > max_chars {
                    return Err(rejected(format!("{field} out of range")));
                }
                Ok(v)
            };
        let opt_str = |field: &str,
                       allow_empty: bool,
                       max_chars: usize|
         -> Result<Option<&str>, OrganelleError> {
            match obj.get(field) {
                None => Ok(None),
                Some(v) => {
                    let v = v.as_str().ok_or_else(|| {
                        rejected(format!("{field} must be a string, got {}", shape(v)))
                    })?;
                    if (!allow_empty && v.is_empty()) || v.chars().count() > max_chars {
                        return Err(rejected(format!("{field} out of range")));
                    }
                    Ok(Some(v))
                }
            }
        };
        let binding = req_str("binding", false, 4096)?;
        // Wave155: binding is an identity; extended invisibles /
        // padding were percent-encoded and sent.
        if binding.trim() != binding || binding.chars().any(|c| invisible(c) || c.is_whitespace()) {
            return Err(rejected(
                "binding must be non-blank, unpadded, no whitespace/invisible/control",
            ));
        }
        let fail = |e: CfError| OrganelleError::failed(e.to_string());
        match op {
            "kv_get" => {
                let key = req_str("key", false, 4096)?;
                let v = self.client()?.kv_get(binding, key).map_err(fail)?;
                match v {
                    Some(bytes) => Ok(serde_json::json!({
                        "found": true,
                        "value_text": String::from_utf8_lossy(&bytes),
                        "bytes": bytes.len(),
                    })),
                    None => Ok(serde_json::json!({"found": false})),
                }
            }
            "kv_put" => {
                let key = req_str("key", false, 4096)?;
                let value = req_str("value_text", true, usize::MAX)?;
                let expiration_ttl = match obj.get("expiration_ttl") {
                    None => None,
                    Some(v) => Some(v.as_u64().filter(|ttl| *ttl >= 60).ok_or_else(|| {
                        rejected(format!(
                            "expiration_ttl must be an integer >= 60, got {}",
                            shape(v)
                        ))
                    })?),
                };
                let opts = KvPutOptions {
                    expiration_ttl,
                    expiration: None,
                };
                self.client()?
                    .kv_put(binding, key, value.as_bytes(), &opts)
                    .map_err(fail)?;
                Ok(serde_json::json!({"ok": true, "bytes": value.len()}))
            }
            "kv_delete" => {
                let key = req_str("key", false, 4096)?;
                self.client()?.kv_delete(binding, key).map_err(fail)?;
                Ok(serde_json::json!({"ok": true}))
            }
            "kv_list" => {
                let limit = match obj.get("limit") {
                    None => None,
                    Some(v) => Some(v.as_u64().filter(|n| (1..=1000).contains(n)).ok_or_else(
                        || {
                            rejected(format!(
                                "limit must be an integer in 1..=1000, got {}",
                                shape(v)
                            ))
                        },
                    )? as u32),
                };
                let opts = KvListOptions {
                    prefix: opt_str("prefix", true, 4096)?.map(|s| s.to_string()),
                    limit,
                    cursor: opt_str("cursor", false, 4096)?.map(|s| s.to_string()),
                };
                let page = self.client()?.kv_list(binding, &opts).map_err(fail)?;
                Ok(serde_json::json!({
                    "keys": page.keys.iter().map(|k| serde_json::json!({
                        "name": k.name,
                        "expiration": k.expiration,
                        "metadata": k.metadata,
                    })).collect::<Vec<_>>(),
                    "list_complete": page.list_complete,
                    "cursor": page.cursor,
                }))
            }
            "d1_query" | "d1_execute" => {
                let sql = req_str("sql", false, usize::MAX)?;
                let params: Vec<Value> = match obj.get("params") {
                    None => Vec::new(),
                    Some(v) => v.as_array().cloned().ok_or_else(|| {
                        rejected(format!("params must be an array, got {}", shape(v)))
                    })?,
                };
                if op == "d1_query" {
                    let r = self
                        .client()?
                        .d1_query(binding, sql, &params)
                        .map_err(fail)?;
                    Ok(serde_json::json!({
                        "results": r.results,
                        "meta": meta_json(&r.meta),
                    }))
                } else {
                    let m = self
                        .client()?
                        .d1_execute(binding, sql, &params)
                        .map_err(fail)?;
                    Ok(serde_json::json!({"meta": meta_json(&m)}))
                }
            }
            "r2_get" => {
                let key = req_str("key", false, 4096)?;
                let v = self.client()?.r2_get(binding, key).map_err(fail)?;
                match v {
                    Some(obj) => Ok(serde_json::json!({
                        "found": true,
                        "value_text": obj.body_text_lossy(),
                        "bytes": obj.body.len(),
                        "content_type": obj.content_type,
                        "etag": obj.etag,
                    })),
                    None => Ok(serde_json::json!({"found": false})),
                }
            }
            "r2_put" => {
                let key = req_str("key", false, 4096)?;
                let value = req_str("value_text", true, usize::MAX)?;
                let content_type = opt_str("content_type", false, 256)?;
                if let Some(ct) = content_type {
                    if ct.chars().any(invisible) {
                        return Err(rejected(
                            "content_type contains control/invisible characters",
                        ));
                    }
                }
                self.client()?
                    .r2_put(binding, key, value.as_bytes(), content_type)
                    .map_err(fail)?;
                Ok(serde_json::json!({"ok": true, "bytes": value.len()}))
            }
            "r2_delete" => {
                let key = req_str("key", false, 4096)?;
                self.client()?.r2_delete(binding, key).map_err(fail)?;
                Ok(serde_json::json!({"ok": true}))
            }
            "queue_send" => {
                // Explicit null is a real body; missing is not.
                let body = obj
                    .get("body")
                    .ok_or_else(|| rejected("body: missing required field"))?;
                self.client()?.queue_send(binding, body).map_err(fail)?;
                Ok(serde_json::json!({"ok": true}))
            }
            _ => unreachable!("op checked above"),
        }
    }
}

// ---------------------------------------------------------------------
// Tests.  Deterministic and offline: a recorded transport replays
// Cloudflare-shaped responses and records every request, so URL
// construction, the auth header, envelope parsing and the error
// taxonomy are all exercised without the live account.  The live
// proof is examples/live_d1.rs (env-gated, read-only).
// ---------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use ref_https_transport::HttpsResponse;
    use std::sync::Mutex;

    #[derive(Debug)]
    struct Recorded {
        method: String,
        url: String,
        headers: Vec<(String, String)>,
        body: Vec<u8>,
    }

    pub(crate) struct Rule {
        pub(crate) method: &'static str,
        pub(crate) path_part: &'static str,
        pub(crate) status: u16,
        pub(crate) headers: Vec<(String, String)>,
        pub(crate) body: Vec<u8>,
    }

    pub(crate) struct RecordedTransport {
        rules: Vec<Rule>,
        seen: Mutex<Vec<Recorded>>,
    }

    impl RecordedTransport {
        pub(crate) fn new(rules: Vec<Rule>) -> std::sync::Arc<Self> {
            std::sync::Arc::new(RecordedTransport {
                rules,
                seen: Mutex::new(vec![]),
            })
        }

        fn count(&self) -> usize {
            self.seen.lock().unwrap().len()
        }

        fn last(&self) -> Recorded {
            let seen = self.seen.lock().unwrap();
            let r = seen.last().expect("at least one request recorded");
            Recorded {
                method: r.method.clone(),
                url: r.url.clone(),
                headers: r.headers.clone(),
                body: r.body.clone(),
            }
        }
    }

    impl HttpsTransport for RecordedTransport {
        fn send(&self, req: &HttpsRequest) -> Result<HttpsResponse, TransportError> {
            self.seen.lock().unwrap().push(Recorded {
                method: req.method.as_str().to_string(),
                url: req.url.clone(),
                headers: req.headers.clone(),
                body: req.body.clone().unwrap_or_default(),
            });
            for rule in &self.rules {
                if rule.method == req.method.as_str() && req.url.contains(rule.path_part) {
                    return Ok(HttpsResponse {
                        status: rule.status,
                        headers: rule.headers.clone(),
                        body: rule.body.clone(),
                        truncated: false,
                    });
                }
            }
            Err(TransportError::Network(format!(
                "recorded transport: no rule for {} {}",
                req.method.as_str(),
                req.url
            )))
        }
    }

    pub(crate) fn envelope_ok(result: Value) -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({
            "success": true, "errors": [], "messages": [], "result": result
        }))
        .unwrap()
    }

    pub(crate) fn envelope_err(code: i64, message: &str) -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({
            "success": false,
            "errors": [{"code": code, "message": message}],
            "messages": [],
            "result": null
        }))
        .unwrap()
    }

    fn client(t: std::sync::Arc<RecordedTransport>) -> CfRestClient {
        CfRestClient::with_transport("acct-test", "test-token", t)
            .api_base("https://api.cloudflare.com/client/v4")
    }

    #[test]
    fn pct_encode_keeps_keys_out_of_the_path() {
        assert_eq!(pct_encode("a b/c", false), "a%20b%2Fc");
        assert_eq!(pct_encode("a b/c", true), "a%20b/c");
        assert_eq!(pct_encode("plain-key_1.~", false), "plain-key_1.~");
    }

    #[test]
    fn kv_roundtrip_and_request_shape() {
        let t = RecordedTransport::new(vec![
            Rule {
                method: "PUT",
                path_part: "/values/k1",
                status: 200,
                headers: vec![],
                body: envelope_ok(Value::Null),
            },
            Rule {
                method: "GET",
                path_part: "/values/k1",
                status: 200,
                headers: vec![],
                body: b"hello kv".to_vec(),
            },
            Rule {
                method: "DELETE",
                path_part: "/values/k1",
                status: 200,
                headers: vec![],
                body: envelope_ok(Value::Null),
            },
        ]);
        let c = client(t.clone());
        c.kv_put(
            "ns1",
            "k1",
            b"hello kv",
            &KvPutOptions {
                expiration_ttl: Some(120),
                expiration: None,
            },
        )
        .unwrap();
        let put = t.last();
        assert_eq!(put.method, "PUT");
        assert!(put.url.contains("expiration_ttl=120"), "{}", put.url);
        assert!(put
            .headers
            .iter()
            .any(|(k, v)| k == "Authorization" && v == "Bearer test-token"));
        assert_eq!(put.body, b"hello kv");

        let got = c.kv_get("ns1", "k1").unwrap();
        assert_eq!(got, Some(b"hello kv".to_vec()));
        c.kv_delete("ns1", "k1").unwrap();
    }

    #[test]
    fn kv_missing_key_is_none_not_error() {
        let t = RecordedTransport::new(vec![Rule {
            method: "GET",
            path_part: "/values/nope",
            status: 404,
            headers: vec![],
            body: envelope_err(10009, "key not found"),
        }]);
        let c = client(t);
        assert_eq!(c.kv_get("ns1", "nope").unwrap(), None);
    }

    #[test]
    fn kv_list_parses_page_and_cursor() {
        let t = RecordedTransport::new(vec![Rule {
            method: "GET",
            path_part: "/keys",
            status: 200,
            headers: vec![],
            body: envelope_ok(serde_json::json!({
                "keys": [
                    {"name": "a", "expiration": 1893456000, "metadata": {"x": 1}},
                    {"name": "b"}
                ],
                "list_complete": false,
                "cursor": "cursor-2"
            })),
        }]);
        let c = client(t.clone());
        let page = c
            .kv_list(
                "ns1",
                &KvListOptions {
                    prefix: Some("a".to_string()),
                    limit: Some(2),
                    cursor: None,
                },
            )
            .unwrap();
        assert_eq!(page.keys.len(), 2);
        assert_eq!(page.keys[0].name, "a");
        assert_eq!(page.keys[0].expiration, Some(1893456000));
        assert_eq!(page.keys[1].metadata, None);
        assert!(!page.list_complete);
        assert_eq!(page.cursor.as_deref(), Some("cursor-2"));
        assert!(t.last().url.contains("prefix=a"), "{}", t.last().url);
    }

    #[test]
    fn d1_query_parses_rows_and_meta() {
        let t = RecordedTransport::new(vec![Rule {
            method: "POST",
            path_part: "/d1/database/db1/query",
            status: 200,
            headers: vec![],
            body: envelope_ok(serde_json::json!([{
                "success": true,
                "results": [{"one": 1}, {"one": 2}],
                "meta": {
                    "changed_db": false, "changes": 0, "last_row_id": 0,
                    "rows_read": 2, "rows_written": 0, "duration": 0.42
                }
            }])),
        }]);
        let c = client(t.clone());
        let r = c
            .d1_query(
                "db1",
                "SELECT one FROM t WHERE x = ?",
                &[serde_json::json!(7)],
            )
            .unwrap();
        assert_eq!(r.results.len(), 2);
        assert_eq!(r.results[1]["one"], serde_json::json!(2));
        assert_eq!(r.meta.rows_read, Some(2));
        assert_eq!(r.meta.duration_ms, Some(0.42));
        let sent: Value = serde_json::from_slice(&t.last().body).unwrap();
        assert_eq!(
            sent["sql"],
            serde_json::json!("SELECT one FROM t WHERE x = ?")
        );
        assert_eq!(sent["params"], serde_json::json!([7]));
    }

    #[test]
    fn d1_statement_failure_is_api_error() {
        let t = RecordedTransport::new(vec![Rule {
            method: "POST",
            path_part: "/query",
            status: 200,
            headers: vec![],
            body: envelope_ok(serde_json::json!([{
                "success": false,
                "error": "no such table: nope",
                "results": [],
                "meta": {}
            }])),
        }]);
        let c = client(t);
        let e = c.d1_query("db1", "SELECT * FROM nope", &[]).unwrap_err();
        match e {
            CfError::Api { errors, .. } => {
                assert!(errors[0].message.contains("no such table"), "{errors:?}")
            }
            other => panic!("expected Api error, got {other:?}"),
        }
    }

    #[test]
    fn d1_execute_returns_meta() {
        let t = RecordedTransport::new(vec![Rule {
            method: "POST",
            path_part: "/execute",
            status: 200,
            headers: vec![],
            body: envelope_ok(serde_json::json!([{
                "success": true,
                "results": [],
                "meta": {"changed_db": true, "changes": 3, "last_row_id": 9,
                          "rows_read": 0, "rows_written": 3, "duration": 1.5}
            }])),
        }]);
        let c = client(t);
        let m = c
            .d1_execute("db1", "INSERT INTO t VALUES (1)", &[])
            .unwrap();
        assert_eq!(m.changes, Some(3));
        assert_eq!(m.last_row_id, Some(9));
        assert_eq!(m.changed_db, Some(true));
    }

    /// Row 22 exit: INSERT (and every other write shape) under the
    /// read path is refused pre-network — recorded transport sees
    /// zero requests. Negative control: SELECT still reaches it.
    #[test]
    fn d1_query_refuses_writes_pre_network() {
        let t = RecordedTransport::new(vec![]);
        let c = client(t.clone());
        for sql in [
            "INSERT INTO t VALUES (1)",
            "insert into t values (1)",
            "UPDATE t SET x = 1",
            "DELETE FROM t",
            "DROP TABLE t",
            "CREATE TABLE t (x)",
            "REPLACE INTO t VALUES (1)",
            "WITH x AS (SELECT 1) INSERT INTO t SELECT * FROM x",
            "SELECT 1; DELETE FROM t",
            "SELECT * INTO t2 FROM t",
            "PRAGMA user_version = 1",
            "/*c*/ DELETE FROM t",
            "-- comment\nDELETE FROM t",
            "VACUUM",
            "",
        ] {
            let e = c.d1_query("db1", sql, &[]).unwrap_err();
            assert!(matches!(e, CfError::InvalidRequest(_)), "{sql:?} -> {e:?}");
        }
        assert_eq!(t.count(), 0, "write SQL reached the transport");
        // Read shapes pass validation (transport then has no rule,
        // which is a Transport error — proof it got past the guard).
        for sql in [
            "SELECT one FROM t WHERE x = ?",
            "select 'delete me' as note",
            "WITH x AS (SELECT 1) SELECT * FROM x",
            "VALUES (1), (2)",
            "EXPLAIN QUERY PLAN SELECT * FROM t",
            "SELECT * FROM t;",
        ] {
            let e = c.d1_query("db1", sql, &[]).unwrap_err();
            assert!(
                matches!(e, CfError::Transport(_)),
                "{sql:?} should pass read guard, got {e:?}"
            );
        }
        assert!(t.count() > 0);
    }

    #[test]
    fn r2_get_put_delete() {
        let t = RecordedTransport::new(vec![
            Rule {
                method: "PUT",
                path_part: "/objects/dir/file.txt",
                status: 200,
                headers: vec![],
                body: envelope_ok(serde_json::json!({"key": "dir/file.txt"})),
            },
            Rule {
                method: "GET",
                path_part: "/objects/dir/file.txt",
                status: 200,
                headers: vec![
                    ("content-type".to_string(), "text/plain".to_string()),
                    ("etag".to_string(), "\"abc\"".to_string()),
                ],
                body: b"object body".to_vec(),
            },
            Rule {
                method: "DELETE",
                path_part: "/objects/dir/file.txt",
                status: 200,
                headers: vec![],
                body: envelope_ok(Value::Null),
            },
            Rule {
                method: "GET",
                path_part: "/objects/absent",
                status: 404,
                headers: vec![],
                body: envelope_err(10007, "object not found"),
            },
        ]);
        let c = client(t.clone());
        c.r2_put(
            "bucket1",
            "dir/file.txt",
            b"object body",
            Some("text/plain"),
        )
        .unwrap();
        let put = t.last();
        assert!(put
            .headers
            .iter()
            .any(|(k, v)| k.eq_ignore_ascii_case("content-type") && v == "text/plain"));
        let obj = c.r2_get("bucket1", "dir/file.txt").unwrap().unwrap();
        assert_eq!(obj.body, b"object body");
        assert_eq!(obj.content_type.as_deref(), Some("text/plain"));
        assert_eq!(obj.etag.as_deref(), Some("\"abc\""));
        assert_eq!(c.r2_get("bucket1", "absent").unwrap(), None);
        c.r2_delete("bucket1", "dir/file.txt").unwrap();
    }

    #[test]
    fn queue_send_shapes() {
        let t = RecordedTransport::new(vec![Rule {
            method: "POST",
            path_part: "/queues/q1/messages",
            status: 200,
            headers: vec![],
            body: envelope_ok(Value::Null),
        }]);
        let c = client(t.clone());
        c.queue_send("q1", &serde_json::json!({"kind": "push"}))
            .unwrap();
        let sent: Value = serde_json::from_slice(&t.last().body).unwrap();
        assert_eq!(sent["body"], serde_json::json!({"kind": "push"}));
        c.queue_send_text("q1", "plain").unwrap();
        let sent: Value = serde_json::from_slice(&t.last().body).unwrap();
        assert_eq!(sent["body"], serde_json::json!("plain"));
        assert_eq!(sent["content_type"], serde_json::json!("text"));
    }

    #[test]
    fn auth_and_api_taxonomy() {
        let t = RecordedTransport::new(vec![
            Rule {
                method: "GET",
                path_part: "/values/auth",
                status: 401,
                headers: vec![],
                body: envelope_err(10000, "Authentication error"),
            },
            Rule {
                method: "GET",
                path_part: "/keys",
                status: 400,
                headers: vec![],
                body: envelope_err(10048, "invalid namespace"),
            },
        ]);
        let c = client(t);
        // kv_get only special-cases 404; 401 must surface as Auth.
        match c.kv_get("ns1", "auth") {
            Err(CfError::Auth {
                status: 401,
                errors,
            }) => {
                assert_eq!(errors[0].code, 10000);
            }
            other => panic!("expected Auth error, got {other:?}"),
        }
        match c.kv_list("ns1", &KvListOptions::default()) {
            Err(CfError::Api {
                status: 400,
                errors,
            }) => {
                assert_eq!(errors[0].code, 10048);
                assert!(errors[0].message.contains("invalid namespace"));
            }
            other => panic!("expected Api error, got {other:?}"),
        }
    }

    #[test]
    fn transport_failure_is_transport_variant() {
        let t = RecordedTransport::new(vec![]);
        let c = client(t);
        match c.kv_get("ns1", "k") {
            Err(CfError::Transport(_)) => {}
            other => panic!("expected Transport error, got {other:?}"),
        }
    }

    #[test]
    fn empty_names_are_invalid_requests() {
        let t = RecordedTransport::new(vec![]);
        let c = client(t);
        assert!(matches!(c.kv_get("", "k"), Err(CfError::InvalidRequest(_))));
        assert!(matches!(
            c.d1_query("db", "", &[]),
            Err(CfError::InvalidRequest(_))
        ));
        assert!(matches!(c.r2_get("b", ""), Err(CfError::InvalidRequest(_))));
    }

    #[test]
    fn client_debug_redacts_token() {
        let t = RecordedTransport::new(vec![]);
        let c = client(t);
        let dbg = format!("{c:?}");
        assert!(dbg.contains("<redacted>"), "{dbg}");
        assert!(!dbg.contains("test-token"), "{dbg}");
    }
}

#[cfg(all(test, feature = "organelle"))]
mod organelle_tests {
    use super::tests::{envelope_ok, RecordedTransport, Rule};
    use super::*;
    use organelle_host::Host;

    #[test]
    fn manifest_validates() {
        let m = serde_json::to_value(manifest()).unwrap();
        assert!(organelle_manifest::validate_manifest_json(&m).is_ok());
    }

    #[test]
    fn unconfigured_organelle_fails_honestly() {
        let h = Host::new();
        h.register(Arc::new(CfStorage {
            manifest: manifest(),
            client: None,
        }))
        .unwrap();
        let ctx = CallContext::new("test", vec!["cf.kv.read".to_string()]);
        let e = h
            .call(
                &ctx,
                "cs",
                "kv_get",
                serde_json::json!({"binding": "ns1", "key": "k"}),
            )
            .unwrap_err();
        assert_eq!(e.verdict, organelle_host::CallVerdict::Failed);
        assert!(e.reason.contains("not configured"), "{}", e.reason);
    }

    #[test]
    fn ops_roundtrip_through_host() {
        let t = RecordedTransport::new(vec![
            Rule {
                method: "PUT",
                path_part: "/values/k1",
                status: 200,
                headers: vec![],
                body: envelope_ok(Value::Null),
            },
            Rule {
                method: "GET",
                path_part: "/values/k1",
                status: 200,
                headers: vec![],
                body: b"via organelle".to_vec(),
            },
        ]);
        let client =
            std::sync::Arc::new(CfRestClient::with_transport("acct-test", "test-token", t));
        let h = Host::new();
        h.register(organelle_with_client(client)).unwrap();

        let writer = CallContext::new("writer", vec!["cf.kv.write".to_string()]);
        let put = h
            .call(
                &writer,
                "cs",
                "kv_put",
                serde_json::json!({"binding": "ns1", "key": "k1", "value_text": "via organelle"}),
            )
            .unwrap()
            .output;
        assert_eq!(put["ok"], serde_json::json!(true));

        let reader = CallContext::new("reader", vec!["cf.kv.read".to_string()]);
        let got = h
            .call(
                &reader,
                "cs",
                "kv_get",
                serde_json::json!({"binding": "ns1", "key": "k1"}),
            )
            .unwrap()
            .output;
        assert_eq!(got["found"], serde_json::json!(true));
        assert_eq!(got["value_text"], serde_json::json!("via organelle"));

        // Write without the write capability is denied by the host
        // before the organelle runs.
        let e = h
            .call(
                &reader,
                "cs",
                "kv_put",
                serde_json::json!({"binding": "ns1", "key": "k1", "value_text": "x"}),
            )
            .unwrap_err();
        assert_eq!(e.verdict, organelle_host::CallVerdict::Denied);
    }
}
