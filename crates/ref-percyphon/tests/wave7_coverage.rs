// Wave7 thin-coverage: ref-percyphon had 1 manifest test / 275 src LOC.
// Hash expectations computed independently with python hashlib.
use ref_percyphon::handle_op;
use serde_json::json;

#[test]
fn expansion_and_relevance_exact() {
    let out = handle_op("expansion", &json!({"seed": "s", "n": 3})).unwrap();
    assert_eq!(
        out["expansion"],
        json!(["s:expand:0", "s:expand:1", "s:expand:2"])
    );
    // int(sha256("relevance:alpha")[:4],16) % 10001
    assert_eq!(
        handle_op("relevance", &json!({"seed": "alpha"})).unwrap()["relevance_confidence_bps"],
        2326
    );
    assert_eq!(
        handle_op("relevance", &json!({"seed": "beta"})).unwrap()["relevance_confidence_bps"],
        9036
    );
}

#[test]
fn curator_ranks_by_relevance_desc_topk() {
    // beta 9036 > gamma 7789 > alpha 2326 (independent hashlib values).
    let out = handle_op(
        "curator",
        &json!({"seeds": ["alpha", "beta", "gamma"]}),
    )
    .unwrap();
    assert_eq!(out["ranked"], json!(["beta", "gamma", "alpha"]));
    let top = handle_op(
        "curator",
        &json!({"seeds": ["alpha", "beta", "gamma"], "top_k": 2}),
    )
    .unwrap();
    assert_eq!(top["ranked"], json!(["beta", "gamma"]));
}

#[test]
fn scaffold_counts_seed_uuid_exact() {
    let out = handle_op(
        "scaffold",
        &json!({"villagers": ["a", "b"], "fluid_slots": 2}),
    )
    .unwrap();
    assert_eq!(out["schema"], "lucidota.percyphon.scaffold.v1");
    assert_eq!(out["seed"], "a|b");
    assert_eq!(out["source_count"], 2);
    // 29 fixed slots (idx 1..=29) + 2 fluid (29, 30); fluid_slot_count
    // counts idx >= 29, so the fixed idx-29 slot is counted too (3).
    assert_eq!(out["slot_count"], 31);
    assert_eq!(out["fluid_slot_count"], 3);
    assert_eq!(out["uuid"], "0eab8a0a-3380-abf4-c7d1-fb0b43b66aaf");
    assert_eq!(out["relevance_confidence_bps"], 6332);
    assert_eq!(out["authority"], "procedural_scaffold_candidate_not_truth");
    // Slot 1 derived from sha256("a|b:1") slices.
    let s0 = &out["slots"][0];
    assert_eq!(s0["slot_index"], 1);
    assert_eq!(s0["name"], "Villager-3775");
    assert_eq!(s0["alias"], "Alias-b6ed");
    assert_eq!(s0["persona"], "ledger");
    assert_eq!(out["name"], "Villager-3775");
}

#[test]
fn scaffold_deterministic_and_slot_invariants() {
    let input = json!({"villagers": ["x", "y", "z"], "fluid_slots": 5});
    let a = handle_op("scaffold", &input).unwrap();
    let b = handle_op("scaffold", &input).unwrap();
    assert_eq!(a, b);
    let personas = ["ledger", "runner", "witness", "archivist", "carrier", "scribe"];
    for slot in a["slots"].as_array().unwrap() {
        assert!(personas.contains(&slot["persona"].as_str().unwrap()));
        let t = slot["ternary_offset"].as_i64().unwrap();
        assert!((-1..=1).contains(&t), "{t}");
        // coord_128 is a decimal u128 string.
        assert!(slot["coord_128"].as_str().unwrap().parse::<u128>().is_ok());
        assert_eq!(slot["uuid"].as_str().unwrap().len(), 36);
    }
}

#[test]
fn scaffold_empty_villagers_baseline() {
    let out = handle_op(
        "scaffold",
        &json!({"villagers": [], "fluid_slots": 0}),
    )
    .unwrap();
    assert_eq!(out["seed"], "lucidota-villager-baseline");
    assert_eq!(out["source_count"], 5000);
    assert_eq!(out["slot_count"], 29);
    // idx >= 29 filter counts the fixed idx-29 slot even with 0 fluid.
    assert_eq!(out["fluid_slot_count"], 1);
    assert_eq!(out["uuid"], "9a9e3206-7b4b-3aa0-8440-0d0344bcba68");
    assert_eq!(out["relevance_confidence_bps"], 758);
}

#[test]
fn matrix_summary_boundary_rows_exact() {
    let out = handle_op("matrix_summary", &json!({"villagers": ["x"]})).unwrap();
    assert_eq!(out["row_count"], 129);
    assert_eq!(out["column_count"], 5000);
    assert_eq!(out["seed"].as_str().unwrap().len(), 9999);
    assert_eq!(out["matrix_uuid"], "f494cac5-b8b0-f316-b5a3-da416027db36");
    let rows = out["boundary_rows"].as_array().unwrap();
    assert_eq!(rows.len(), 5);
    assert_eq!(rows[0]["row_label"], "identity_trunk_001");
    assert_eq!(rows[1]["row_label"], "identity_trunk_028");
    assert_eq!(rows[2]["row_label"], "procedural_engine_001");
    assert_eq!(rows[3]["row_label"], "procedural_engine_100");
    assert_eq!(rows[4]["row_label"], "interlock_summary");
    for row in rows {
        assert!(row["first_cell"].as_str().unwrap().starts_with("x:"));
        assert_eq!(row["first_cell"].as_str().unwrap().len(), 14);
    }
    assert!(handle_op("nope", &json!({})).is_err());
}
