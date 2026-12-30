use ref_doomsday::{handle_op, weekday_sunday0};
use serde_json::json;
#[test]
fn known_weekdays_exact() {
    assert_eq!(weekday_sunday0(2026, 12, 29).unwrap(), 2);
    assert_eq!(weekday_sunday0(2000, 2, 29).unwrap(), 2);
    assert_eq!(weekday_sunday0(1900, 3, 1).unwrap(), 4);
    assert_eq!(weekday_sunday0(1, 1, 1).unwrap(), 1);
    assert_eq!(weekday_sunday0(9999, 12, 31).unwrap(), 5);
}
#[test]
fn week_cycle_property() {
    // 2024 is a leap year: Jan 1 2024 Monday(1), Jan 1 2025 Wednesday(3).
    assert_eq!(weekday_sunday0(2024, 1, 1).unwrap(), 1);
    assert_eq!(weekday_sunday0(2025, 1, 1).unwrap(), 3);
    for d in 1..=7 {
        assert_eq!(weekday_sunday0(2026, 1, d).unwrap(), (3 + d) % 7);
    }
}
#[test]
fn unknown_field_rejected_not_ignored() {
    assert!(handle_op(
        "weekday",
        &json!({"year":2026,"month":12,"day":29,"calendar":"julian"})
    )
    .is_err());
    assert!(handle_op(
        "weekday",
        &json!({"year":2026,"month":12,"day":29,"yaer":2025})
    )
    .is_err());
}
#[test]
fn non_object_and_mistyped_rejected() {
    for bad in [
        json!([]),
        json!("2026-12-29"),
        json!(null),
        json!({"year":2026,"month":12,"day":"29"}),
    ] {
        assert!(handle_op("weekday", &bad).is_err(), "{bad}");
    }
    assert_eq!(
        handle_op("bogus", &json!({})).unwrap_err().code,
        "not_found"
    );
}
#[test]
fn leap_century_rules() {
    assert!(weekday_sunday0(2000, 2, 29).is_ok());
    assert!(weekday_sunday0(2400, 2, 29).is_ok());
    for y in [1800, 1900, 2100, 2200, 2300] {
        assert!(weekday_sunday0(y, 2, 29).is_err(), "{y}");
    }
}
#[test]
fn extremes_no_panic() {
    for (y, m, d) in [
        (i64::MIN, 1, 1),
        (i64::MAX, 1, 1),
        (2026, i64::MIN, 1),
        (2026, 1, i64::MAX),
        (0, 2, 29),
    ] {
        assert!(weekday_sunday0(y, m, d).is_err(), "{y}-{m}-{d}");
    }
    let o = handle_op("weekday", &json!({"year":2026,"month":12,"day":29})).unwrap();
    assert_eq!(o["name"], json!("Tuesday"));
}
