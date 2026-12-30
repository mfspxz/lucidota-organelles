use organelle_host::{CallContext, Host, Organelle};
use ref_gtfs_rt_decode::{decode_alerts, decode_trips, decode_vehicles, organelle};
use serde_json::{json, Value};
use std::sync::Arc;

fn call(op: &str, input: Value) -> Result<Value, organelle_host::OrganelleError> {
    let h = Host::new();
    let o: Arc<dyn Organelle> = organelle();
    o.handle(&CallContext::new("t", vec![]), &*h, op, input)
}
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[test]
fn valid_semantics_preserved() {
    // Empty feed, empty hex, uppercase hex all stay valid.
    assert_eq!(
        call("decode_vehicles", json!({"bytes_hex":""})).unwrap(),
        json!({"feed_ts":null,"vehicles":[]})
    );
    // One entity with an empty VehiclePosition submessage.
    let feed = [0x12u8, 0x02, 0x22, 0x00];
    let out = call("decode_vehicles", json!({"bytes_hex":hex(&feed)})).unwrap();
    assert_eq!(out["vehicles"].as_array().unwrap().len(), 1);
    let upper = hex(&feed).to_uppercase();
    assert!(call("decode_vehicles", json!({"bytes_hex":upper})).is_ok());
    // Clamped length-delimited parity behaviour is preserved.
    assert_eq!(
        decode_vehicles(&[0x12, 100, 0x00, 0x00])
            .unwrap()
            .vehicles
            .len(),
        0
    );
    assert!(decode_trips(&[]).unwrap().trips.is_empty());
    assert!(decode_alerts(&[]).unwrap().alerts.is_empty());
}

#[test]
fn unknown_fields_rejected() {
    for input in [
        json!({"bytes_hex":"","feed":"vehicles"}),
        json!({"bytes_hex":"","limit":10}),
        json!({"byteshex":""}),
    ] {
        assert!(call("decode_vehicles", input.clone()).is_err(), "{input}");
    }
    assert!(call("decode_trips", json!({"bytes_hex":"","route":"99"})).is_err());
    assert!(call("decode_alerts", json!({"bytes_hex":"","lang":"en"})).is_err());
}

#[test]
fn unknown_op_is_not_found_before_input_validation() {
    // Unknown op must report not_found even when the input is missing
    // or malformed; input validation must not mask it as rejected.
    for input in [
        json!({}),
        json!({"bytes_hex":"zz"}),
        json!({"bytes_hex":42}),
    ] {
        let e = call("decode_ferries", input.clone()).unwrap_err();
        assert_eq!(e.code, "not_found", "{input}: {e:?}");
    }
    // Known op with bad hex still reports rejected.
    let e = call("decode_vehicles", json!({"bytes_hex":"zz"})).unwrap_err();
    assert_eq!(e.code, "rejected");
}

#[test]
fn oversize_payload_rejected() {
    // One length-delimited unknown field (100) carrying 8MiB+1 bytes:
    // cheap to parse, but over the payload cap.
    let payload_len = 8 * 1024 * 1024 + 1usize;
    let mut buf = vec![0xa2u8, 0x06]; // tag: field 100, wire 2
    let mut n = payload_len as u64;
    loop {
        let b = (n & 0x7f) as u8;
        n >>= 7;
        if n == 0 {
            buf.push(b);
            break;
        }
        buf.push(b | 0x80);
    }
    buf.resize(buf.len() + payload_len, 0);
    assert!(call("decode_vehicles", json!({"bytes_hex":hex(&buf)})).is_err());
}

#[test]
fn entity_count_bounded() {
    // 100_001 entities, each an empty VehiclePosition: 4 bytes each
    // on the wire, a full Vehicle struct each in the output.
    let mut buf = Vec::with_capacity(4 * 100_001);
    for _ in 0..100_001 {
        buf.extend_from_slice(&[0x12, 0x02, 0x22, 0x00]);
    }
    assert!(decode_vehicles(&buf).is_err());
    // Same bound on trips (entity field 3 = TripUpdate) and alerts (5).
    let mut buf = Vec::with_capacity(4 * 100_001);
    for _ in 0..100_001 {
        buf.extend_from_slice(&[0x12, 0x02, 0x1a, 0x00]);
    }
    assert!(decode_trips(&buf).is_err());
    let mut buf = Vec::with_capacity(4 * 100_001);
    for _ in 0..100_001 {
        buf.extend_from_slice(&[0x12, 0x02, 0x2a, 0x00]);
    }
    assert!(decode_alerts(&buf).is_err());
    // At the bound it still decodes.
    let mut buf = Vec::with_capacity(4 * 100_000);
    for _ in 0..100_000 {
        buf.extend_from_slice(&[0x12, 0x02, 0x22, 0x00]);
    }
    assert_eq!(decode_vehicles(&buf).unwrap().vehicles.len(), 100_000);
}

#[test]
fn manifest_schemas_closed_and_bounded() {
    let h = Host::new();
    let o: Arc<dyn Organelle> = organelle();
    let _ = &h;
    let m = serde_json::to_value(o.manifest()).unwrap();
    let contracts = m["contracts"].as_array().unwrap();
    assert_eq!(contracts.len(), 3);
    for c in contracts {
        let s = &c["input_schema"];
        assert_eq!(s["additionalProperties"], json!(false), "op {}", c["op"]);
        assert_eq!(
            s["properties"]["bytes_hex"]["pattern"],
            json!("^([0-9a-fA-F]{2})*$"),
            "op {}",
            c["op"]
        );
        assert_eq!(
            s["properties"]["bytes_hex"]["maxLength"],
            json!(16_777_216),
            "op {}",
            c["op"]
        );
    }
}
