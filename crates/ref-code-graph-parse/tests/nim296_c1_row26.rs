//! NIM-296 C1 row26 adjudication pin (P160): parser finds real
//! symbols deterministically; empty layer config and oversize file
//! are refused, not truncated (negative controls).
use ref_code_graph_parse::{parse_files, Layer, ParseConfig, SourceFile};
use std::collections::BTreeSet;

fn cfg(max: usize) -> ParseConfig {
    ParseConfig::new(
        [Layer::CallGraph].into_iter().collect::<BTreeSet<_>>(),
        max,
        true,
    )
    .unwrap()
}

#[test]
fn row26_parse_finds_symbol_deterministically() {
    let files = vec![SourceFile {
        path: "src/lib.rs".into(),
        crate_name: "demo".into(),
        source: "pub fn alpha() -> i32 { beta() }\nfn beta() -> i32 { 1 }\n".into(),
    }];
    let g1 = parse_files(&cfg(100_000), &files).unwrap();
    let g2 = parse_files(&cfg(100_000), &files).unwrap();
    assert!(g1.nodes.iter().any(|n| n.name == "alpha"));
    assert_eq!(
        g1.nodes.iter().map(|n| &n.id).collect::<Vec<_>>(),
        g2.nodes.iter().map(|n| &n.id).collect::<Vec<_>>()
    );
}

#[test]
fn row26_negative_controls() {
    assert!(ParseConfig::new(BTreeSet::new(), 100, true).is_err());
    let big = vec![SourceFile {
        path: "src/lib.rs".into(),
        crate_name: "demo".into(),
        source: "pub fn x() {}\n".repeat(100),
    }];
    assert!(parse_files(&cfg(10), &big).is_err());
}
