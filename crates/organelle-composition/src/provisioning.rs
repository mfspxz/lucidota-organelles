//! Host provisioning enrollment for the fail-closed shells (`cb`,
//! `cs`, `m0`, `ml`, `dd`) — the `vc` trust pattern generalized.
//!
//! Each of these organelles ships a fail-closed default (NoBackend
//! broker, unconfigured client, no lanes, no signer) and a
//! provisioned constructor (`organelle_with_broker`,
//! `organelle_with_client`, `organelle_with_caller`,
//! `organelle_with_signer`). Before this module, production
//! composition could only register the shells: the provisioned
//! variants were unreachable from any surface, so 22 ops were
//! blocked by composition, not by their crates.
//!
//! Enrollment is host config only, never op input, and follows the
//! vc discipline exactly: absent enrollment registers the
//! fail-closed shell; present-but-bad enrollment (unreadable file,
//! malformed JSON, wrong version, partial credential pair, empty
//! value) refuses startup — it never silently downgrades to the
//! shell. Secret values live in operator-named files (or, for
//! Cloudflare, the two long-standing env vars the `cs` crate
//! already read); this module never logs a value and never puts
//! one in an error string.
//!
//! Env seams (all optional, Full36 only):
//! - `cb`: `ORGANELLE_CB_CREDENTIALS_FILE` — JSON
//!   `{"version":1,"credentials":[{"name","scope","path",
//!   "placement":"bearer"|{"header":"x-api-key"}}]}`; each `path`
//!   is a file whose content is the credential value
//!   (`FileBackend` reads it at resolve time).
//! - `cs`: `CF_ACCOUNT_ID` + `CF_API_TOKEN` (both or neither),
//!   optional `CF_API_BASE` override (local fixtures / recorded
//!   endpoints; the crate's `api_base` seam).
//! - `m0`: `ORGANELLE_M0_CONFIG_FILE` — JSON
//!   `{"version":1,"base_url","api_version":"v1"|"v3",
//!   "timeout_ms","max_response_bytes","api_key_file"}`.
//! - `ml`: `ORGANELLE_ML_ROUTER_CONFIG_FILE` — a `RouterConfig`
//!   JSON document (lanes/aliases/failover), plus optional
//!   `ORGANELLE_ML_CREDENTIALS_FILE` in the `cb` file shape for
//!   lanes that name a credential ref. A credentials file without
//!   a router config is refused (operator intent must not be
//!   silently dropped).
//! - `dd`: `ORGANELLE_DD_KEYSTORE_FILE` (encrypted keystore JSON)
//!   + `ORGANELLE_DD_KEYSTORE_PASSPHRASE_FILE` +
//!     `ORGANELLE_DD_ROLE` (`master`|`personal`|`void`) — all three
//!     or none.

use organelle_host::Organelle;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Provisioned organelles for the fail-closed shells. `None` =
/// register the shell (every op fails closed, receipted). The
/// fields hold constructed organelles because each provisioned
/// constructor returns a different concrete type; composition only
/// registers them, so the trait object is the honest type.
#[derive(Default)]
pub struct Provisioning {
    pub cb: Option<Arc<dyn Organelle>>,
    pub cs: Option<Arc<dyn Organelle>>,
    pub m0: Option<Arc<dyn Organelle>>,
    pub ml: Option<Arc<dyn Organelle>>,
    pub dd: Option<Arc<dyn Organelle>>,
}

impl Provisioning {
    /// True when any shell was provisioned. Mcp13 registers none of
    /// these codons, so supplying provisioning there refuses startup
    /// rather than silently dropping operator intent (vc rule).
    pub fn any(&self) -> bool {
        self.cb.is_some()
            || self.cs.is_some()
            || self.m0.is_some()
            || self.ml.is_some()
            || self.dd.is_some()
    }
}

const MAX_CONFIG_BYTES: u64 = 256 * 1024;

fn read_config_file(env_name: &str, path: &str) -> Result<String, String> {
    let p = Path::new(path.trim());
    let meta = std::fs::metadata(p)
        .map_err(|e| format!("{env_name}: cannot stat {}: {e}", p.display()))?;
    if meta.len() > MAX_CONFIG_BYTES {
        return Err(format!(
            "{env_name}: {} is {} bytes (limit {MAX_CONFIG_BYTES}); not a config file",
            p.display(),
            meta.len()
        ));
    }
    std::fs::read_to_string(p).map_err(|e| format!("{env_name}: cannot read {}: {e}", p.display()))
}

/// Read a secret value file: content with one trailing newline (or
/// CRLF) trimmed — the `~/workspace/keys/*` shape. Empty is refused.
/// The value is never included in any error.
fn read_secret_file(what: &str, path: &Path) -> Result<String, String> {
    let raw = std::fs::read_to_string(path)
        .map_err(|e| format!("{what}: cannot read {}: {e}", path.display()))?;
    let value = raw
        .strip_suffix("\r\n")
        .or_else(|| raw.strip_suffix('\n'))
        .unwrap_or(&raw)
        .to_string();
    if value.is_empty() {
        return Err(format!("{what}: {} is empty", path.display()));
    }
    Ok(value)
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct CredentialsFile {
    version: u32,
    credentials: Vec<CredentialEntry>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct CredentialEntry {
    name: String,
    scope: String,
    path: PathBuf,
    placement: PlacementWire,
}

#[derive(serde::Deserialize)]
#[serde(untagged)]
enum PlacementWire {
    Bearer(BearerTag),
    Header { header: String },
}

#[derive(serde::Deserialize)]
enum BearerTag {
    #[serde(rename = "bearer")]
    Bearer,
}

fn parse_credentials_file(env_name: &str, path: &str) -> Result<Vec<CredentialEntry>, String> {
    let text = read_config_file(env_name, path)?;
    let file: CredentialsFile = serde_json::from_str(&text)
        .map_err(|e| format!("{env_name}: malformed credentials file: {e}"))?;
    if file.version != 1 {
        return Err(format!(
            "{env_name}: credentials file version {} is not 1",
            file.version
        ));
    }
    if file.credentials.is_empty() {
        return Err(format!(
            "{env_name}: credentials file lists no credentials; absent enrollment is the shell, empty enrollment is a config error"
        ));
    }
    Ok(file.credentials)
}

fn credential_ref(
    env_name: &str,
    entry: &CredentialEntry,
) -> Result<ref_credential_broker::CredentialRef, String> {
    ref_credential_broker::CredentialRef::new(entry.name.clone(), entry.scope.clone())
        .map_err(|e| format!("{env_name}: invalid credential ref: {e}"))
}

fn provision_cb(
    get: &dyn Fn(&str) -> Option<String>,
) -> Result<Option<Arc<dyn Organelle>>, String> {
    let Some(path) = get("ORGANELLE_CB_CREDENTIALS_FILE") else {
        return Ok(None);
    };
    if path.trim().is_empty() {
        return Err("ORGANELLE_CB_CREDENTIALS_FILE must name a credentials file".into());
    }
    let entries = parse_credentials_file("ORGANELLE_CB_CREDENTIALS_FILE", &path)?;
    let mut backend_entries = Vec::new();
    for entry in &entries {
        let placement = match &entry.placement {
            PlacementWire::Bearer(_) => ref_credential_broker::Placement::BearerHeader,
            PlacementWire::Header { header } => {
                if header.trim().is_empty() {
                    return Err(
                        "ORGANELLE_CB_CREDENTIALS_FILE: placement header name is empty".into(),
                    );
                }
                ref_credential_broker::Placement::CustomHeader(header.clone())
            }
        };
        backend_entries.push((
            credential_ref("ORGANELLE_CB_CREDENTIALS_FILE", entry)?,
            entry.path.clone(),
            placement,
        ));
    }
    let broker = ref_credential_broker::Broker::with_host_transport(
        ref_credential_broker::FileBackend::new(backend_entries),
    );
    Ok(Some(ref_credential_broker::organelle_with_broker(
        Arc::new(broker),
    )))
}

fn provision_cs(
    get: &dyn Fn(&str) -> Option<String>,
) -> Result<Option<Arc<dyn Organelle>>, String> {
    let account = get("CF_ACCOUNT_ID");
    let token = get("CF_API_TOKEN");
    let api_base = get("CF_API_BASE");
    match (account, token) {
        (None, None) => {
            if api_base.is_some() {
                return Err(
                    "CF_API_BASE is set but CF_ACCOUNT_ID + CF_API_TOKEN are absent; refusing to silently drop the override"
                        .into(),
                );
            }
            Ok(None)
        }
        (Some(account), Some(token)) => {
            if account.trim().is_empty() || token.trim().is_empty() {
                return Err("CF_ACCOUNT_ID and CF_API_TOKEN must both be non-empty".into());
            }
            let mut client = ref_cf_storage::CfRestClient::new(account.trim(), token.trim());
            if let Some(base) = api_base {
                if base.trim().is_empty() {
                    return Err("CF_API_BASE must name an API base URL".into());
                }
                client = client.api_base(base.trim());
            }
            Ok(Some(ref_cf_storage::organelle_with_client(Arc::new(
                client,
            ))))
        }
        _ => Err(
            "CF_ACCOUNT_ID and CF_API_TOKEN must be set together (partial Cloudflare enrollment refuses startup)"
                .into(),
        ),
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct M0ConfigFile {
    version: u32,
    base_url: String,
    api_version: ref_mem0_client::ApiVersion,
    timeout_ms: u64,
    max_response_bytes: usize,
    api_key_file: PathBuf,
}

fn provision_m0(
    get: &dyn Fn(&str) -> Option<String>,
) -> Result<Option<Arc<dyn Organelle>>, String> {
    let Some(path) = get("ORGANELLE_M0_CONFIG_FILE") else {
        return Ok(None);
    };
    if path.trim().is_empty() {
        return Err("ORGANELLE_M0_CONFIG_FILE must name a config file".into());
    }
    let text = read_config_file("ORGANELLE_M0_CONFIG_FILE", &path)?;
    let file: M0ConfigFile = serde_json::from_str(&text)
        .map_err(|e| format!("ORGANELLE_M0_CONFIG_FILE: malformed config: {e}"))?;
    if file.version != 1 {
        return Err(format!(
            "ORGANELLE_M0_CONFIG_FILE: config version {} is not 1",
            file.version
        ));
    }
    if file.base_url.trim().is_empty() || file.timeout_ms == 0 || file.max_response_bytes == 0 {
        return Err(
            "ORGANELLE_M0_CONFIG_FILE: base_url, timeout_ms and max_response_bytes must be stated non-empty/non-zero"
                .into(),
        );
    }
    let key = read_secret_file("ORGANELLE_M0_CONFIG_FILE api_key_file", &file.api_key_file)?;
    let config = ref_mem0_client::Mem0Config::new(
        file.base_url,
        file.api_version,
        file.timeout_ms,
        file.max_response_bytes,
    );
    let client = ref_mem0_client::Mem0Client::host(
        config,
        ref_mem0_client::Mem0ApiKey::new(key),
        ref_mem0_client::NoopSink,
    );
    Ok(Some(ref_mem0_client::organelle_with_client(Arc::new(
        client,
    ))))
}

fn provision_ml(
    get: &dyn Fn(&str) -> Option<String>,
) -> Result<Option<Arc<dyn Organelle>>, String> {
    let router_path = get("ORGANELLE_ML_ROUTER_CONFIG_FILE");
    let credentials_path = get("ORGANELLE_ML_CREDENTIALS_FILE");
    let Some(router_path) = router_path else {
        if credentials_path.is_some() {
            return Err(
                "ORGANELLE_ML_CREDENTIALS_FILE is set but ORGANELLE_ML_ROUTER_CONFIG_FILE is absent; refusing to silently drop the credentials"
                    .into(),
            );
        }
        return Ok(None);
    };
    if router_path.trim().is_empty() {
        return Err("ORGANELLE_ML_ROUTER_CONFIG_FILE must name a router config file".into());
    }
    let text = read_config_file("ORGANELLE_ML_ROUTER_CONFIG_FILE", &router_path)?;
    let config: ref_model_call_live::RouterConfig = serde_json::from_str(&text)
        .map_err(|e| format!("ORGANELLE_ML_ROUTER_CONFIG_FILE: malformed router config: {e}"))?;
    let mut credentials = ref_model_call_live::MemoryCredentials::new();
    if let Some(path) = credentials_path {
        if path.trim().is_empty() {
            return Err("ORGANELLE_ML_CREDENTIALS_FILE must name a credentials file".into());
        }
        for entry in parse_credentials_file("ORGANELLE_ML_CREDENTIALS_FILE", &path)? {
            let style = match &entry.placement {
                PlacementWire::Bearer(_) => ref_model_call_live::AuthStyle::Bearer,
                PlacementWire::Header { header } => {
                    if header.trim().is_empty() {
                        return Err(
                            "ORGANELLE_ML_CREDENTIALS_FILE: placement header name is empty".into(),
                        );
                    }
                    ref_model_call_live::AuthStyle::Header(header.clone())
                }
            };
            let value =
                read_secret_file("ORGANELLE_ML_CREDENTIALS_FILE credential file", &entry.path)?;
            credentials.insert(
                credential_ref("ORGANELLE_ML_CREDENTIALS_FILE", &entry)?,
                style,
                value,
            );
        }
    }
    let caller = ref_model_call_live::ModelCaller::new(
        config,
        ref_https_transport::HostTransport,
        credentials,
        ref_model_call_live::NoGuard,
        ref_model_call_live::NoopSink,
    )
    .map_err(|e| format!("ORGANELLE_ML_ROUTER_CONFIG_FILE: invalid router config: {e}"))?;
    Ok(Some(ref_model_call_live::organelle_with_caller(Arc::new(
        caller,
    ))))
}

fn provision_dd(
    get: &dyn Fn(&str) -> Option<String>,
) -> Result<Option<Arc<dyn Organelle>>, String> {
    let keystore_path = get("ORGANELLE_DD_KEYSTORE_FILE");
    let passphrase_path = get("ORGANELLE_DD_KEYSTORE_PASSPHRASE_FILE");
    let role = get("ORGANELLE_DD_ROLE");
    let (Some(keystore_path), Some(passphrase_path), Some(role)) =
        (keystore_path, passphrase_path, role)
    else {
        if get("ORGANELLE_DD_KEYSTORE_FILE").is_some()
            || get("ORGANELLE_DD_KEYSTORE_PASSPHRASE_FILE").is_some()
            || get("ORGANELLE_DD_ROLE").is_some()
        {
            return Err(
                "ORGANELLE_DD_KEYSTORE_FILE, ORGANELLE_DD_KEYSTORE_PASSPHRASE_FILE and ORGANELLE_DD_ROLE must be set together (partial signer enrollment refuses startup)"
                    .into(),
            );
        }
        return Ok(None);
    };
    if keystore_path.trim().is_empty() || passphrase_path.trim().is_empty() {
        return Err(
            "ORGANELLE_DD_KEYSTORE_FILE and ORGANELLE_DD_KEYSTORE_PASSPHRASE_FILE must name files"
                .into(),
        );
    }
    let role = match role.trim() {
        "master" => ref_keystore::KeyRole::Master,
        "personal" => ref_keystore::KeyRole::Personal,
        "void" => ref_keystore::KeyRole::Void,
        other => {
            return Err(format!(
                "ORGANELLE_DD_ROLE must be master, personal or void, got {other:?}"
            ))
        }
    };
    let keystore_json = read_config_file("ORGANELLE_DD_KEYSTORE_FILE", &keystore_path)?;
    let passphrase = read_secret_file(
        "ORGANELLE_DD_KEYSTORE_PASSPHRASE_FILE",
        Path::new(passphrase_path.trim()),
    )?;
    let keystore = ref_keystore::Keystore::from_json(&keystore_json, &passphrase)
        .map_err(|e| format!("ORGANELLE_DD_KEYSTORE_FILE: cannot load keystore: {e}"))?;
    // Prove the enrolled role exists at startup, not at first sign.
    keystore
        .pubkey(role)
        .map_err(|e| format!("ORGANELLE_DD_ROLE: enrolled keystore has no usable key: {e}"))?;
    Ok(Some(ref_device_discovery::organelle_with_signer(
        keystore, role,
    )))
}

/// Parse every provisioning seam from an injectable env lookup.
/// Absent seams stay `None` (fail-closed shells); any present-but-bad
/// seam refuses the whole composition.
pub fn provisioning_from_map(get: &dyn Fn(&str) -> Option<String>) -> Result<Provisioning, String> {
    Ok(Provisioning {
        cb: provision_cb(get)?,
        cs: provision_cs(get)?,
        m0: provision_m0(get)?,
        ml: provision_ml(get)?,
        dd: provision_dd(get)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn lookup<'a>(map: &'a HashMap<&'a str, String>) -> impl Fn(&str) -> Option<String> + 'a {
        move |name| map.get(name).cloned()
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("provisioning-test-{}-{tag}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn absent_enrollment_is_all_shells() {
        let map = HashMap::new();
        let p = provisioning_from_map(&lookup(&map)).unwrap();
        assert!(!p.any());
    }

    #[test]
    fn partial_cs_enrollment_refuses() {
        let mut map = HashMap::new();
        map.insert("CF_ACCOUNT_ID", "acct".to_string());
        let err = provisioning_from_map(&lookup(&map)).err().unwrap();
        assert!(err.contains("set together"), "{err}");
    }

    #[test]
    fn cb_credentials_file_provisions_and_bad_version_refuses() {
        let dir = temp_dir("cb");
        let secret = dir.join("secret.txt");
        std::fs::write(&secret, "fixture-value\n").unwrap();
        let creds = dir.join("creds.json");
        std::fs::write(
            &creds,
            format!(
                r#"{{"version":1,"credentials":[{{"name":"mass-proof-ref","scope":"default","path":"{}","placement":"bearer"}}]}}"#,
                secret.display()
            ),
        )
        .unwrap();
        let mut map = HashMap::new();
        map.insert(
            "ORGANELLE_CB_CREDENTIALS_FILE",
            creds.to_string_lossy().into_owned(),
        );
        let p = provisioning_from_map(&lookup(&map)).unwrap();
        assert_eq!(p.cb.as_ref().unwrap().manifest().codon, "cb");

        std::fs::write(&creds, r#"{"version":2,"credentials":[]}"#).unwrap();
        let err = provisioning_from_map(&lookup(&map)).err().unwrap();
        assert!(err.contains("version 2"), "{err}");
    }

    #[test]
    fn ml_credentials_without_router_refuses() {
        let mut map = HashMap::new();
        map.insert("ORGANELLE_ML_CREDENTIALS_FILE", "/tmp/x.json".to_string());
        let err = provisioning_from_map(&lookup(&map)).err().unwrap();
        assert!(err.contains("ROUTER_CONFIG"), "{err}");
    }

    #[test]
    fn dd_keystore_enrollment_provisions() {
        let dir = temp_dir("dd");
        let ks = ref_keystore::Keystore::create("test-passphrase").unwrap();
        let ks_path = dir.join("keystore.json");
        std::fs::write(&ks_path, ks.to_json().unwrap()).unwrap();
        let pass_path = dir.join("passphrase.txt");
        std::fs::write(&pass_path, "test-passphrase\n").unwrap();
        let mut map = HashMap::new();
        map.insert(
            "ORGANELLE_DD_KEYSTORE_FILE",
            ks_path.to_string_lossy().into_owned(),
        );
        map.insert(
            "ORGANELLE_DD_KEYSTORE_PASSPHRASE_FILE",
            pass_path.to_string_lossy().into_owned(),
        );
        map.insert("ORGANELLE_DD_ROLE", "personal".to_string());
        let p = provisioning_from_map(&lookup(&map)).unwrap();
        assert_eq!(p.dd.as_ref().unwrap().manifest().codon, "dd");
    }
}
