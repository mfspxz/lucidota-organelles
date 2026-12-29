use luci2ota_forge::command::{dispatch, dispatch_line, run_op};
use luci2ota_forge::{generate_fleet_bundle, preset_just_works};
use serde_json::json;
fn hw() -> serde_json::Value {
    json!({"name":"n1","kind":"linux_laptop","ram_mb":4096,"disk_gb":128,"has_gpu":false,"always_online":true,"trusted_host":true})
}
#[test]
fn mistyped_cloud_flag_rejected_absent_defaults() {
    for bad in [json!("yes"), json!(1), json!(null)] {
        assert!(
            run_op(
                "recommend",
                &json!({"hardware":hw(),"cloud_peer_present":bad})
            )
            .is_err(),
            "{bad}"
        );
    }
    assert!(run_op("recommend", &json!({"hardware":hw()})).is_ok());
}
#[test]
fn mistyped_full_flag_rejected_absent_summary() {
    for bad in [json!("yes"), json!(1), json!(null)] {
        assert!(run_op("bundle", &json!({"full":bad})).is_err(), "{bad}");
    }
    let o = run_op("bundle", &json!({})).unwrap();
    assert!(o.get("files").is_some() && o.get("bundle_digest").is_some());
}
#[test]
fn duplicate_node_names_rejected() {
    let mut fleet = preset_just_works();
    let dup = fleet.nodes[0].clone();
    fleet.nodes.push(dup);
    assert!(generate_fleet_bundle(&fleet).is_err());
}
#[test]
fn unsafe_names_rejected() {
    for bad in [
        "",
        "../evil",
        "a/b",
        "a\\b",
        "a\nb",
        ".hidden",
        "x".repeat(65).as_str(),
    ] {
        let mut fleet = preset_just_works();
        fleet.nodes[0].hardware.name = bad.to_string();
        assert!(generate_fleet_bundle(&fleet).is_err(), "{bad:?}");
    }
    for bad in ["", "a\nb", "x".repeat(129).as_str()] {
        let mut fleet = preset_just_works();
        fleet.fleet_name = bad.to_string();
        assert!(generate_fleet_bundle(&fleet).is_err(), "fleet {bad:?}");
    }
}
#[test]
fn node_count_bounded() {
    let mut fleet = preset_just_works();
    let base = fleet.nodes[0].clone();
    fleet.nodes = (0..65)
        .map(|i| {
            let mut n = base.clone();
            n.hardware.name = format!("node-{i}");
            n
        })
        .collect();
    assert!(generate_fleet_bundle(&fleet).is_err());
}
#[test]
fn dispatch_line_shape_and_determinism() {
    for bad in [
        "{\"op\":\"preset\",\"input\":\"x\"}",
        "{\"op\":\"\",\"input\":{}}",
        "{\"input\":{}}",
        "[]",
        "{\"op\":42}",
    ] {
        let o = dispatch_line(bad);
        assert_eq!(o["ok"], json!(false), "{bad}: {o}");
    }
    let a = dispatch("preset", &json!({}));
    let b = dispatch("preset", &json!({}));
    assert_eq!(a, b);
    assert_eq!(a["ok"], json!(true));
    assert_eq!(a["receipt_hash"].as_str().unwrap().len(), 64);
    assert_eq!(a["output"]["fleet_name"], json!("just-works"));
}
