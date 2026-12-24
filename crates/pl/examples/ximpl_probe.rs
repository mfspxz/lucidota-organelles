//! XIMPL differential probe: canonicalize each fixture in a directory with
//! `pl::canon::canonical` and emit one JSON line per fixture:
//! {"name":..,"ok":true,"canon":"..."} or {"name":..,"ok":false,"error":"..."}.
//! Used by probes/ximpl_diff.py to compare against the Python ports.
use pl::canon::canonical;
use serde_json::Value;
use std::env;
use std::fs;

fn main() {
    let dir = env::args()
        .nth(1)
        .expect("usage: ximpl_probe <fixtures-dir>");
    let mut names: Vec<String> = fs::read_dir(&dir)
        .expect("read fixtures dir")
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".json"))
        .collect();
    names.sort();
    for name in names {
        let text = fs::read_to_string(format!("{dir}/{name}")).expect("read fixture");
        let out = match serde_json::from_str::<Value>(&text) {
            Err(e) => {
                serde_json::json!({"name": name, "ok": false, "error": format!("parse: {e}")})
            }
            Ok(v) => match canonical(&v) {
                Ok(c) => serde_json::json!({"name": name, "ok": true, "canon": c}),
                Err(e) => serde_json::json!({"name": name, "ok": false, "error": e}),
            },
        };
        println!("{}", serde_json::to_string(&out).unwrap());
    }
}
