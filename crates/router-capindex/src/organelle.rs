//! Membrane adapter (codon `ci`) over vendored router-capindex
//! (registry row 182): typed compatibility (can_feed), tokenize, and
//! capability-index build+retrieve / SQLite round-trip over
//! caller-supplied registry+draft rows materialized in a fresh temp
//! dir per call (removed after). No caller paths are read or written.
use crate::{
    build_index, can_feed, canonical_dump, load_sqlite, retrieve, sql_candidates_by_tag, tokenize,
    write_sqlite, Compat, Index, Query, TypeExpr,
};
use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
use organelle_manifest::{
    Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
    MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

fn err(m: impl Into<String>) -> OrganelleError {
    OrganelleError::new("rejected", m)
}
static SEQ: AtomicU64 = AtomicU64::new(0);
fn compat_str(c: Compat) -> &'static str {
    match c {
        Compat::Exact => "Exact",
        Compat::Compatible => "Compatible",
        Compat::NeedsCheck => "NeedsCheck",
        Compat::Unknown => "Unknown",
        Compat::Incompatible => "Incompatible",
    }
}
fn parse_type(input: &Value, field: &str) -> Result<TypeExpr, OrganelleError> {
    let s = input[field]
        .as_str()
        .ok_or_else(|| err(format!("{field} required")))?;
    TypeExpr::parse(s).map_err(err)
}

/// Materialize caller rows as jsonl in a fresh temp dir, build the
/// real index, run `f`, always clean up.
fn with_index<T>(
    input: &Value,
    f: impl FnOnce(&Index, &std::path::Path) -> Result<T, OrganelleError>,
) -> Result<T, OrganelleError> {
    let registry = input["registry_rows"]
        .as_array()
        .ok_or_else(|| err("registry_rows array required"))?;
    // Present-but-mistyped draft_rows silently became empty (wave32).
    let drafts = match input.get("draft_rows") {
        None => Vec::new(),
        Some(v) => v
            .as_array()
            .cloned()
            .ok_or_else(|| err("draft_rows array required"))?,
    };
    if registry
        .iter()
        .chain(drafts.iter())
        .any(|r| r.to_string().len() > 65_536)
    {
        return Err(err("row capped at 64KiB"));
    }
    if registry.len() > 4096 || drafts.len() > 4096 {
        return Err(err("rows capped at 4096 each"));
    }
    let n = SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("ci-index-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let run = (|| -> Result<T, OrganelleError> {
        std::fs::create_dir_all(&dir).map_err(|e| err(e.to_string()))?;
        let to_jsonl = |rows: &[Value]| {
            rows.iter()
                .map(|r| r.to_string())
                .collect::<Vec<_>>()
                .join("\n")
        };
        std::fs::write(dir.join("registry.jsonl"), to_jsonl(registry))
            .map_err(|e| err(e.to_string()))?;
        std::fs::write(dir.join("drafts.jsonl"), to_jsonl(&drafts))
            .map_err(|e| err(e.to_string()))?;
        let index =
            build_index(&dir.join("registry.jsonl"), &dir.join("drafts.jsonl")).map_err(err)?;
        f(&index, &dir)
    })();
    let _ = std::fs::remove_dir_all(&dir);
    run
}
fn query_of(input: &Value) -> Result<Query, OrganelleError> {
    let required_output = parse_type(input, "required_output")?;
    let mut available_inputs = Vec::new();
    let avail = match input.get("available_inputs") {
        None => Vec::new(),
        Some(v) => v
            .as_array()
            .cloned()
            .ok_or_else(|| err("available_inputs array required"))?,
    };
    if avail.len() > 64 {
        return Err(err("available_inputs capped at 64"));
    }
    for t in avail {
        available_inputs.push(
            TypeExpr::parse(
                t.as_str()
                    .ok_or_else(|| err("available_inputs[] must be type strings"))?,
            )
            .map_err(err)?,
        );
    }
    // Mistyped problem_class silently widened the query to all classes.
    let problem_class = match input.get("problem_class") {
        None => None,
        Some(v) => Some(
            v.as_str()
                .filter(|s| s.len() <= 128)
                .ok_or_else(|| err("problem_class must be string <=128 bytes"))?
                .to_string(),
        ),
    };
    Ok(Query {
        problem_class,
        required_output,
        available_inputs,
    })
}
fn hits_json(index: &Index, q: &Query) -> Value {
    json!(retrieve(index, q)
        .iter()
        .map(|h| json!({"id": h.id,
        "output_grade": compat_str(h.output_grade), "input_grade": compat_str(h.input_grade),
        "via_check": h.via_check, "cautioned": h.cautioned, "state": h.state}))
        .collect::<Vec<_>>())
}

pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "can_feed" => {
            let producer = parse_type(input, "producer")?;
            let consumer = parse_type(input, "consumer")?;
            Ok(
                json!({"producer": producer.to_string(), "consumer": consumer.to_string(),
                "compat": compat_str(can_feed(&producer, &consumer))}),
            )
        }
        "tokenize" => {
            let text = input["text"].as_str().ok_or_else(|| err("text required"))?;
            if text.len() > 262_144 {
                return Err(err("text capped at 256KiB"));
            }
            Ok(json!({"tokens": tokenize(text)}))
        }
        "index_query" => {
            let q = query_of(input)?;
            with_index(input, |index, _dir| {
                let dump = canonical_dump(index);
                Ok(
                    json!({"coverage": serde_json::to_value(&index.coverage).unwrap(),
                    "capabilities": index.capabilities.len(),
                    "hits": hits_json(index, &q),
                    "canonical_dump_lines": dump.lines().count()}),
                )
            })
        }
        "sqlite_roundtrip" => {
            let tag = match input.get("tag") {
                None => String::new(),
                Some(v) => v
                    .as_str()
                    .filter(|s| s.len() <= 128)
                    .ok_or_else(|| err("tag must be string <=128 bytes"))?
                    .to_string(),
            };
            with_index(input, |index, dir| {
                let db = dir.join("index.sqlite");
                write_sqlite(index, &db).map_err(err)?;
                let loaded = load_sqlite(&db).map_err(err)?;
                let candidates = if tag.is_empty() {
                    Vec::new()
                } else {
                    sql_candidates_by_tag(&db, &tag).map_err(err)?
                };
                Ok(json!({"capabilities": index.capabilities.len(),
                    "loaded_capabilities": loaded.capabilities.len(),
                    "dump_equal": canonical_dump(index) == canonical_dump(&loaded),
                    "tag": tag, "tag_candidates": candidates}))
            })
        }
        _ => Err(OrganelleError::not_found(format!("unknown op {op}"))),
    }
}
fn contract(op: &str, d: &str) -> Contract {
    Contract {
        op: op.into(),
        description: d.into(),
        input_schema: json!({"type":"object"}),
        mutation_class: Some(MutationClass::ReadOnly),
        required_capability: None,
    }
}
pub fn manifest() -> OrganelleManifest {
    OrganelleManifest { schema_version: MANIFEST_SCHEMA_VERSION.to_string(), name: "router-capindex".to_string(), codon: "ci".to_string(), version: "0.1.0".to_string(),
        description: "router-capindex typed capability index: can_feed compatibility, tokenize, index build+retrieve and SQLite round-trip over caller-supplied rows in temp dir (registry row 182)".to_string(),
        contracts: vec![contract("can_feed","typed compatibility: producer type -> consumer type (Exact/Compatible/NeedsCheck/Unknown/Incompatible)"),
            contract("tokenize","deterministic lowercase tokenization with camelCase splitting"),
            contract("index_query","build index from registry_rows+draft_rows, retrieve by problem_class/required_output/available_inputs, coverage + canonical dump size"),
            contract("sqlite_roundtrip","build index, write SQLite, reload, canonical dump equality + tag candidates via SQL index")],
        authority: Authority { mutation_class: MutationClass::ReadOnly, declared_valence: Valence::Candidate, required_capability: None, granted_capabilities: vec![] },
        transports: Transport::all().to_vec(),
        receipt_policy: ReceiptPolicy { content_addressed: true, algorithm: RECEIPT_ALGORITHM.to_string(), chain: true } }
}
pub struct Wrapped {
    manifest: OrganelleManifest,
}
pub fn organelle() -> Arc<dyn Organelle> {
    Arc::new(Wrapped {
        manifest: manifest(),
    })
}
impl Organelle for Wrapped {
    fn manifest(&self) -> OrganelleManifest {
        self.manifest.clone()
    }
    fn handle(
        &self,
        _c: &CallContext,
        _h: &dyn HostRef,
        op: &str,
        input: Value,
    ) -> Result<Value, OrganelleError> {
        handle_op(op, &input)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> Value {
        json!({"registry_rows":[
            {"id":"cap/a","name":"digest maker","state":"proven"},
            {"id":"cap/b","name":"text thing","state":"installed"}],
          "draft_rows":[
            {"id":"cap/a","contract":"INPUTS: text | OUTPUTS: digest receipt | DOES NOT GUARANTEE: nothing; ever"},
            {"id":"cap/b","contract":"INPUTS: digest | OUTPUTS: text"}]})
    }
    #[test]
    fn manifest_validates() {
        assert!(organelle_manifest::validate_manifest_json(
            &serde_json::to_value(manifest()).unwrap()
        )
        .is_ok());
    }
    #[test]
    fn feed_and_tokenize() {
        assert_eq!(
            handle_op(
                "can_feed",
                &json!({"producer":"Verified<Text>","consumer":"Text"})
            )
            .unwrap()["compat"],
            "Compatible"
        );
        assert_eq!(
            handle_op(
                "can_feed",
                &json!({"producer":"Proposal<Text>","consumer":"Verified<Text>"})
            )
            .unwrap()["compat"],
            "NeedsCheck"
        );
        assert_eq!(
            handle_op(
                "can_feed",
                &json!({"producer":"Text","consumer":"Verified<Text>"})
            )
            .unwrap()["compat"],
            "Incompatible"
        );
        assert_eq!(
            handle_op("can_feed", &json!({"producer":"Unknown","consumer":"Text"})).unwrap()
                ["compat"],
            "Unknown"
        );
        assert!(handle_op("can_feed", &json!({"producer":"Nope","consumer":"Text"})).is_err());
        assert_eq!(
            handle_op("tokenize", &json!({"text":"camelCase Digest"})).unwrap()["tokens"],
            json!(["camel", "case", "digest"])
        );
    }
    #[test]
    fn index_and_sqlite() {
        let mut q = fixture();
        q["required_output"] = json!("Digest");
        q["available_inputs"] = json!(["Text"]);
        let r = handle_op("index_query", &q).unwrap();
        assert_eq!(r["capabilities"], 2);
        assert_eq!(r["hits"][0]["id"], "cap/a");
        assert_eq!(r["hits"][0]["output_grade"], "Exact");
        let s = handle_op("sqlite_roundtrip", &fixture()).unwrap();
        assert_eq!(s["dump_equal"], true);
        assert_eq!(s["loaded_capabilities"], 2);
    }
}
