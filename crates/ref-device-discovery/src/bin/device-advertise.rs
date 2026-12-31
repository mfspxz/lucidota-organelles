//! Production consumer binary for ref-device-discovery.
//! Usage: device-advertise emit <out_path> [passphrase]
//!        device-advertise verify <path>
//! Emit creates a fresh in-memory keystore for this run (advertisement
//! carries the signer pubkey; verify is standalone). Persistent signing
//! identity belongs to embedders via `organelle_with_signer`.
use ref_device_discovery::{verify_advertisement, write_advertisement};
use ref_keystore::{KeyRole, Keystore};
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
                let v: serde_json::Value =
                    serde_json::from_str(&text).map_err(|e| e.to_string())?;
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
