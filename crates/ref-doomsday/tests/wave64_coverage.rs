//! Wave64: closed schema defect; guard/property for fail-closed semantics.
//! Composition: 1 valid + 1 defect + 4 guard/property (no defects invented).
use ref_doomsday::{handle_op, manifest, weekday_sunday0};
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    let o = handle_op("weekday", &json!({"year":2026,"month":12,"day":29})).unwrap();
    assert_eq!(o["weekday"], json!(2));
    assert_eq!(o["name"], json!("Tuesday"));
}
#[test]
fn schema_closed_with_properties() {
    for c in manifest().contracts {
        assert_eq!(c.input_schema["additionalProperties"], false, "{}", c.op);
        assert!(c.input_schema["properties"].is_object(), "{}", c.op);
        for f in c.input_schema["required"].as_array().unwrap() {
            assert!(
                c.input_schema["properties"]
                    .get(f.as_str().unwrap())
                    .is_some(),
                "{} {f}",
                c.op
            );
        }
    }
}
#[test]
fn guard_direct_api_out_of_range_month_no_panic() {
    for (y, m, d) in [
        (2026, 0, 1),
        (2026, 13, 1),
        (2026, -1, 1),
        (0, 1, 1),
        (10000, 1, 1),
        (2026, 1, 0),
        (2026, 1, 32),
        (i64::MIN, 1, 1),
        (i64::MAX, 12, 31),
    ] {
        assert!(weekday_sunday0(y, m, d).is_err(), "{y}-{m}-{d}");
    }
}
#[test]
fn property_consecutive_days_cycle_across_leap_boundary() {
    // 2024-02-27..2024-03-02 consecutive, weekday advances by 1 mod 7.
    let dates = [
        (2024, 2, 27),
        (2024, 2, 28),
        (2024, 2, 29),
        (2024, 3, 1),
        (2024, 3, 2),
    ];
    let w: Vec<i64> = dates
        .iter()
        .map(|&(y, m, d)| weekday_sunday0(y, m, d).unwrap())
        .collect();
    for i in 1..w.len() {
        assert_eq!(w[i], (w[i - 1] + 1) % 7);
    }
    // Non-leap century: 1900-02-28 -> 1900-03-01 also consecutive.
    assert_eq!(
        weekday_sunday0(1900, 3, 1).unwrap(),
        (weekday_sunday0(1900, 2, 28).unwrap() + 1) % 7
    );
}
#[test]
fn guard_integral_float_and_string_fields_rejected() {
    // Pinned pre-existing semantics (wave25): integral floats refused.
    for bad in [
        json!({"year":2026.0,"month":1,"day":1}),
        json!({"year":"2026","month":1,"day":1}),
        json!({"year":2026,"month":1,"day":null}),
    ] {
        assert!(handle_op("weekday", &bad).is_err(), "{bad}");
    }
}
#[test]
fn property_year_length_weekday_shift() {
    // Jan 1 shifts by 1 after a common year, 2 after a leap year.
    assert_eq!(
        weekday_sunday0(2024, 1, 1).unwrap(),
        (weekday_sunday0(2023, 1, 1).unwrap() + 1) % 7
    );
    assert_eq!(
        weekday_sunday0(2025, 1, 1).unwrap(),
        (weekday_sunday0(2024, 1, 1).unwrap() + 2) % 7
    );
    assert_eq!(
        weekday_sunday0(2001, 1, 1).unwrap(),
        (weekday_sunday0(2000, 1, 1).unwrap() + 2) % 7
    );
}
