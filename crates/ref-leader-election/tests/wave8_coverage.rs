use ref_leader_election::{broadcast_probability, handle_op, PyRandom};
use serde_json::json;

#[test]
fn broadcast_exact_and_huge_phase() {
    assert_eq!(broadcast_probability(8, 1).unwrap(), 0.0078125);
    assert_eq!(broadcast_probability(3, 3).unwrap(), 1.0);
    assert_eq!(broadcast_probability(2, 5).unwrap(), 1.0);
    assert!(broadcast_probability(0, 1).is_err());
    assert!(broadcast_probability(1, 0).is_err());
    // Defect: (phase-step) as i32 wrapped, giving p=1.0 for huge phase.
    assert_eq!(broadcast_probability(i64::MAX, 1).unwrap(), 0.0);
    let v = handle_op("broadcast", &json!({"phase": 4, "step": 2})).unwrap();
    assert_eq!(v["p"].as_f64().unwrap(), 0.25);
}

#[test]
fn pyrandom_matches_cpython_seed42() {
    let mut r = PyRandom::new(42);
    assert_eq!(r.random(), 0.6394267984578837);
    assert_eq!(r.random(), 0.025010755222666936);
    assert_eq!(r.random(), 0.27502931836911926);
}

fn mis(graph: serde_json::Value, seed: i64) -> Vec<i64> {
    let v = handle_op("mis", &json!({"graph": graph, "seed": seed})).unwrap();
    let leaders: Vec<i64> = serde_json::from_value(v["leaders"].clone()).unwrap();
    assert_eq!(v["n_leaders"].as_u64().unwrap() as usize, leaders.len());
    leaders
}

#[test]
fn mis_path_and_star_exact() {
    let path = json!({"0":[1],"1":[0,2],"2":[1,3],"3":[2,4],"4":[3]});
    assert_eq!(mis(path.clone(), 1), vec![0, 3]);
    assert_eq!(mis(path, 42), vec![0, 2, 4]);
    let star = json!({"0":[1,2,3,4],"1":[0],"2":[0],"3":[0],"4":[0]});
    assert_eq!(mis(star.clone(), 0), vec![0]);
    assert_eq!(mis(star, 1), vec![1, 2, 3, 4]);
}

#[test]
fn mis_complete_disconnected_empty_exact() {
    let k4 = json!({"0":[1,2,3],"1":[0,2,3],"2":[0,1,3],"3":[0,1,2]});
    assert_eq!(mis(k4, 42), vec![1]);
    let disc = json!({"0":[1],"1":[0],"2":[3],"3":[2],"4":[]});
    assert_eq!(mis(disc, 42), vec![1, 2, 4]);
    assert_eq!(mis(json!({}), 7), Vec::<i64>::new());
    assert_eq!(mis(json!({"5":[]}), 7), vec![5]);
}

#[test]
fn mis_zero_phases_greedy_and_errors() {
    let path = json!({"0":[1],"1":[0,2],"2":[1,3],"3":[2,4],"4":[3]});
    let v = handle_op("mis", &json!({"graph": path, "seed": 1, "phases": 0})).unwrap();
    assert_eq!(v["leaders"], json!([0, 2, 4]));
    assert!(handle_op("mis", &json!({"graph": {}})).is_err());
    assert!(handle_op("mis", &json!({"seed": 1})).is_err());
    assert!(handle_op("nope", &json!({})).is_err());
}

#[test]
fn mis_phases_out_of_range_rejected() {
    // Defect: negative phases silently fell through to greedy; huge phases
    // could loop effectively forever when undecided never empties.
    let g = json!({"0":[1],"1":[0]});
    assert!(handle_op("mis", &json!({"graph": g.clone(), "seed": 1, "phases": -1})).is_err());
    assert!(handle_op("mis", &json!({"graph": g, "seed": 1, "phases": 100000})).is_err());
}
