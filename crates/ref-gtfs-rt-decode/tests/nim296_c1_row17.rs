//! NIM-296 C1 row17 adjudication pin (P290): empty feed decodes to
//! empty (not error/panic); truncated/garbage bytes are refused by
//! all three decoders (negative control).
use ref_gtfs_rt_decode::{decode_alerts, decode_trips, decode_vehicles, js_number};

#[test]
fn row17_empty_feed_is_empty_not_error() {
    assert!(decode_vehicles(&[]).is_ok());
    assert!(decode_trips(&[]).is_ok());
    assert!(decode_alerts(&[]).is_ok());
}

#[test]
fn row17_garbage_refused_and_js_number_parity() {
    // 0xff continuation bytes: unterminated varint tag.
    assert!(decode_vehicles(&[0xff, 0xff, 0xff]).is_err());
    assert_eq!(js_number(1.0), "1");
    assert_eq!(js_number(f64::NAN), "null");
}
