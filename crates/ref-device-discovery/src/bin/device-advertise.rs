//! Production consumer binary for ref-device-discovery.
//! Usage: device-advertise emit <out_path> [passphrase]
//!        device-advertise verify <path>
//! Emit creates a fresh in-memory keystore for this run (advertisement
//! carries the signer pubkey; verify is standalone). Persistent signing
//! identity belongs to embedders via `organelle_with_signer`.
use ref_device_discovery::{verify_advertisement, write_advertisement};
use ref_keystore::{KeyRole, Keystore};

/// Wave153 (CLI): duplicate object keys were silently last-wins in
/// serde_json::Value parsing; reject them at any depth.
struct StrictValue(serde_json::Value);
impl<'de> serde::Deserialize<'de> for StrictValue {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        struct V;
        impl<'de> serde::de::Visitor<'de> for V {
            type Value = StrictValue;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("any JSON value without duplicate object keys")
            }
            fn visit_bool<E: serde::de::Error>(self, v: bool) -> Result<StrictValue, E> {
                Ok(StrictValue(serde_json::Value::Bool(v)))
            }
            fn visit_i64<E: serde::de::Error>(self, v: i64) -> Result<StrictValue, E> {
                Ok(StrictValue(serde_json::json!(v)))
            }
            fn visit_u64<E: serde::de::Error>(self, v: u64) -> Result<StrictValue, E> {
                Ok(StrictValue(serde_json::json!(v)))
            }
            fn visit_f64<E: serde::de::Error>(self, v: f64) -> Result<StrictValue, E> {
                serde_json::Number::from_f64(v)
                    .map(|n| StrictValue(serde_json::Value::Number(n)))
                    .ok_or_else(|| E::custom("non-finite number"))
            }
            fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<StrictValue, E> {
                Ok(StrictValue(serde_json::Value::String(v.to_string())))
            }
            fn visit_string<E: serde::de::Error>(self, v: String) -> Result<StrictValue, E> {
                Ok(StrictValue(serde_json::Value::String(v)))
            }
            fn visit_unit<E: serde::de::Error>(self) -> Result<StrictValue, E> {
                Ok(StrictValue(serde_json::Value::Null))
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> Result<StrictValue, A::Error> {
                let mut out = Vec::new();
                while let Some(StrictValue(v)) = seq.next_element()? {
                    out.push(v);
                }
                Ok(StrictValue(serde_json::Value::Array(out)))
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> Result<StrictValue, A::Error> {
                let mut out = serde_json::Map::new();
                while let Some((k, StrictValue(v))) = map.next_entry::<String, StrictValue>()? {
                    if out.insert(k, v).is_some() {
                        return Err(serde::de::Error::custom("duplicate JSON object key"));
                    }
                }
                Ok(StrictValue(serde_json::Value::Object(out)))
            }
        }
        deserializer.deserialize_any(V)
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let run = || -> Result<String, String> {
        match args.as_slice() {
            [c, out] if c == "emit" => emit(out, "device-advertise-demo-passphrase"),
            [c, out, pass] if c == "emit" => emit(out, pass),
            [c, path] if c == "verify" => {
                // Wave119: verify read the file unbounded.
                let mut text = String::new();
                use std::io::Read;
                std::fs::File::open(path)
                    .map_err(|e| e.to_string())?
                    .take(16 * 1024 * 1024 + 1)
                    .read_to_string(&mut text)
                    .map_err(|e| e.to_string())?;
                if text.len() > 16 * 1024 * 1024 {
                    return Err("advertisement file exceeds 16MiB cap".into());
                }
                let v: serde_json::Value = serde_json::from_str::<StrictValue>(&text)
                    .map(|StrictValue(v)| v)
                    .map_err(|e| e.to_string())?;
                let verified = verify_advertisement(&v).map_err(|e| e.to_string())?;
                Ok(format!(
                    "verified devices={} accelerators={}",
                    verified.devices.len(),
                    verified.accelerators.len()
                ))
            }
            _ => Err("usage: device-advertise emit <out> [passphrase] | verify <path>".into()),
        }
    };
    match run() {
        Ok(out) => println!("{out}"),
        Err(e) => {
            eprintln!("device-advertise: {e}");
            std::process::exit(1);
        }
    }
}
fn emit(out: &str, passphrase: &str) -> Result<String, String> {
    let ks = Keystore::create(passphrase).map_err(|e| e.to_string())?;
    let signed = write_advertisement(std::path::Path::new(out), &ks, KeyRole::Personal)
        .map_err(|e| e.to_string())?;
    Ok(format!(
        "wrote {out} signer={}",
        signed["signature"]["pubkey_hex"].as_str().unwrap_or("?")
    ))
}
