//! Production consumer CLI for ref-truth-store.
//! Usage: truth-store <path> upsert <entity> <payload-json>
//!        truth-store <path> read <id> | by-entity <entity> | len
use ref_truth_store::FileTruthStore;
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let run = || -> Result<String, String> {
        let (path, cmd, rest) = match args.as_slice() {
            [p, c, r @ ..] => (p.clone(), c.clone(), r.to_vec()),
            _ => return Err("usage: truth-store <path> upsert|read|by-entity|len ...".into()),
        };
        let mut store = FileTruthStore::open(&path).map_err(|e| e.to_string())?;
        match (cmd.as_str(), rest.as_slice()) {
            ("upsert", [entity, payload]) => {
                let v: serde_json::Value = serde_json::from_str(payload).map_err(|e| e.to_string())?;
                store.upsert_durable(entity, v).map_err(|e| e.to_string())
            }
            ("read", [id]) => store.read(id)
                .map(|r| serde_json::to_string(r).unwrap())
                .ok_or_else(|| format!("not found: {id}")),
            ("by-entity", [entity]) => Ok(serde_json::to_string(&store.read_by_entity(entity)).unwrap()),
            ("len", []) => Ok(store.len().to_string()),
            _ => Err("usage: truth-store <path> upsert <entity> <json> | read <id> | by-entity <entity> | len".into()),
        }
    };
    match run() {
        Ok(out) => println!("{out}"),
        Err(e) => {
            eprintln!("truth-store: {e}");
            std::process::exit(1);
        }
    }
}
