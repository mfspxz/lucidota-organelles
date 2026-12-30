//! Wave66: closed schemas, padded/blank document ids refused, linear-time
//! verification. Composition: 1 valid + 2 defect + 3 guard/property.
use ref_trigram_search::{handle_op, manifest, search};
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    let o = handle_op(
        "search",
        &json!({"documents":[{"id":"a","text":"Capability gap"}],"query":"gap"}),
    )
    .unwrap();
    assert_eq!(o["matched_docs"], json!(1));
    assert_eq!(o["matches"][0]["positions"][0], json!(11));
}
#[test]
fn schema_closed_required_declared() {
    let want: [(&str, &[&str]); 2] = [("search", &["documents", "query"]), ("trigrams", &["text"])];
    for c in manifest().contracts {
        assert_eq!(c.input_schema["additionalProperties"], false, "{}", c.op);
        let fields = want.iter().find(|(op, _)| *op == c.op).unwrap().1;
        for f in fields {
            assert!(
                c.input_schema["properties"].get(f).is_some(),
                "{} {f}",
                c.op
            );
            assert!(
                c.input_schema["required"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|r| r == f),
                "{} required {f}",
                c.op
            );
        }
        if c.op == "search" {
            assert_eq!(
                c.input_schema["properties"]["documents"]["maxItems"],
                100000
            );
        }
    }
}
#[test]
fn padded_or_blank_document_ids_refused() {
    assert!(search(&[("a".into(), "x".into()), (" a ".into(), "y".into())], "x").is_err());
    assert!(search(&[("   ".into(), "x".into())], "x").is_err());
}
#[test]
fn guard_repetitive_text_positions_exact() {
    // Verification must stay exact (and not quadratic-blow-up) on
    // repetitive text: every overlapping position reported.
    let docs: Vec<(String, String)> = (0..50)
        .map(|i| (format!("d{i}"), "a".repeat(10_000)))
        .collect();
    let o = search(&docs, &"a".repeat(5_000)).unwrap();
    assert_eq!(o["matched_docs"], json!(50));
    assert_eq!(o["matches"][0]["occurrences"], json!(5001));
    assert_eq!(o["matches"][0]["positions"][5000], json!(5000));
}
#[test]
fn guard_query_longer_than_doc_and_short_text() {
    let o = search(&[("a".into(), "ab".into())], "abcdef").unwrap();
    assert_eq!(o["matched_docs"], json!(0));
    let t = handle_op("trigrams", &json!({"text":"ab"})).unwrap();
    assert_eq!(t["count"], json!(0));
}
#[test]
fn guard_positions_are_char_indices() {
    let o = search(&[("a".into(), "héllo wörld".into())], "WÖR").unwrap();
    assert_eq!(o["matches"][0]["positions"][0], json!(6));
}
