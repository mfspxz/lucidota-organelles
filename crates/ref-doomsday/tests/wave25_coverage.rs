use ref_doomsday::{handle_op, weekday_sunday0};
use serde_json::json;
#[test]
fn known_weekdays() {
    assert_eq!(weekday_sunday0(2026, 12, 29).unwrap(), 2);
    assert_eq!(weekday_sunday0(2000, 1, 1).unwrap(), 6);
    assert_eq!(weekday_sunday0(1900, 1, 1).unwrap(), 1);
    assert_eq!(weekday_sunday0(1, 1, 1).unwrap(), 1);
    assert_eq!(weekday_sunday0(9999, 12, 31).unwrap(), 5);
}
#[test]
fn name_matches_and_week_cycle() {
    let names = [
        "Sunday",
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
    ];
    for (i, d) in (27..=31).enumerate() {
        let v = handle_op("weekday", &json!({"year":2026,"month":12,"day":d})).unwrap();
        assert_eq!(v["weekday"], json!(i));
        assert_eq!(v["name"], json!(names[i]));
    }
    assert_eq!(
        handle_op("weekday", &json!({"year":2027,"month":1,"day":1})).unwrap()["name"],
        json!("Friday")
    );
    assert_eq!(
        handle_op("weekday", &json!({"year":2027,"month":1,"day":2})).unwrap()["name"],
        json!("Saturday")
    );
}
#[test]
fn leap_rules() {
    assert_eq!(weekday_sunday0(2000, 2, 29).unwrap(), 2);
    assert_eq!(weekday_sunday0(2024, 2, 29).unwrap(), 4);
    assert!(weekday_sunday0(1900, 2, 29).is_err());
    assert!(weekday_sunday0(2023, 2, 29).is_err());
    assert!(weekday_sunday0(2100, 2, 29).is_err());
}
#[test]
fn invalid_dates_rejected_no_panic() {
    for (y, m, d) in [
        (2026, 0, 1),
        (2026, 13, 1),
        (2026, 1, 0),
        (2026, 1, 32),
        (2026, 4, 31),
        (0, 1, 1),
        (10000, 1, 1),
        (-1, 1, 1),
        (2026, -1, 1),
    ] {
        assert!(weekday_sunday0(y, m, d).is_err(), "{y}-{m}-{d}");
    }
}
#[test]
fn mistyped_rejected() {
    for bad in [
        json!({"year":2026.0,"month":1,"day":1}),
        json!({"year":"2026","month":1,"day":1}),
        json!({"year":2026,"month":true,"day":1}),
        json!({"year":2026,"month":1}),
        json!({}),
    ] {
        assert!(handle_op("weekday", &bad).is_err(), "{bad}");
    }
}
#[test]
fn unknown_op_not_found() {
    assert_eq!(handle_op("nope", &json!({})).unwrap_err().code, "not_found");
    let v = handle_op("weekday", &json!({"year":2026,"month":12,"day":29})).unwrap();
    assert_eq!(v["year"], json!(2026));
    assert_eq!(v["month"], json!(12));
    assert_eq!(v["day"], json!(29));
}
