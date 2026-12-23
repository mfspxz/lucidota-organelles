use std::time::Instant;
use workflow_organelle::*;

fn demo_spec() -> WorkflowSpec {
    let step = |id: &str, org: &str, caps: &[&str]| Step {
        id: id.into(),
        organelle: org.into(),
        role: StepRole::Worker,
        requires_caps: caps.iter().map(|c| c.to_string()).collect(),
        emits_receipts: vec!["step.done".into()],
        quarantine_on_err: true,
        zoom: Zoom::L1Organelle,
    };
    WorkflowSpec {
        id: "wf.hammer.ratchet".into(),
        zoom: Zoom::L1Organelle,
        dial: Dial::FORGE,
        requires_caps: vec!["cap.hammer.exec".into(), "cap.ledger.append".into()],
        quarantine_policy: QuarantinePolicy::FailClosed,
        ratchet_out: Some("corpus/receipt-keys".into()),
        steps: vec![
            step("attack", "nim-hammer", &["cap.hammer.exec"]),
            step(
                "gate",
                "receipt-keys",
                &["cap.crypto.verify", "cap.ledger.append"],
            ),
            step("freeze", "ratchet", &["cap.ratchet.corpus"]),
        ],
        edges: vec![
            ("attack".into(), "gate".into()),
            ("gate".into(), "freeze".into()),
        ],
    }
}

fn main() {
    let spec = demo_spec();
    let lowered = lower(&spec).expect("lower");
    println!(
        "manifests={} tools={} spec_receipt={}",
        lowered.manifests.len(),
        lowered.tools.len(),
        hex(&lowered.spec_receipt_id)
    );
    for t in &lowered.tools {
        println!("tool {}", t.to_json());
    }
    for p in &PRESETS_V1 {
        println!(
            "preset {:<10} dial={}/{}/{} zoom={} schema={}",
            p.id,
            p.dial.acq,
            p.dial.imp,
            p.dial.dist,
            p.zoom.dial_word(),
            &hex(&p.schema.identity())[..16]
        );
    }
    let forge = preset_by_id("forge").unwrap();
    let metrics = RunMetrics {
        depth_used: 3,
        calls_used: 50,
        wall_ms: 1000,
        tokens_used: 1000,
        test_receipts: 1,
        ratchet_cases: 1,
        debt: DebtLedger::default(),
        distilled: 50,
        total_items: 100,
    };
    println!(
        "forge evaluation: {:?}",
        evaluate_preset(forge, &metrics).verdict
    );

    // Bench: release, single thread, denominators printed.
    let n = 200_000usize;
    let t0 = Instant::now();
    let mut sink = 0u64;
    for _ in 0..n {
        let l = lower(&spec).unwrap();
        sink = sink.wrapping_add(l.spec_receipt_id[0] as u64);
    }
    let lower_ns = t0.elapsed().as_nanos();
    println!(
        "bench lower n={n} {:.0} ops/sec sink={sink}",
        n as f64 / (lower_ns as f64 / 1e9)
    );

    let observed: Vec<(String, String)> = vec![
        ("nim-hammer".into(), "receipt-keys".into()),
        ("receipt-keys".into(), "ratchet".into()),
    ];
    let t0 = Instant::now();
    for _ in 0..n {
        let lifted = lift("wf.lifted", &lowered.manifests, &observed, Dial::FORGE);
        sink = sink.wrapping_add(lifted.spec.steps.len() as u64);
    }
    let lift_ns = t0.elapsed().as_nanos();
    println!(
        "bench lift n={n} {:.0} ops/sec sink={sink}",
        n as f64 / (lift_ns as f64 / 1e9)
    );

    let n2 = 2_000_000usize;
    let t0 = Instant::now();
    for _ in 0..n2 {
        let ev = evaluate_preset(forge, &metrics);
        sink = sink.wrapping_add(ev.schema_identity[0] as u64);
    }
    let eval_ns = t0.elapsed().as_nanos();
    println!(
        "bench evaluate_preset n={n2} {:.0} ops/sec sink={sink}",
        n2 as f64 / (eval_ns as f64 / 1e9)
    );

    let claimed: Vec<(String, String)> = (0..100)
        .map(|i| (format!("a{i}"), format!("b{i}")))
        .collect();
    let t0 = Instant::now();
    for _ in 0..n {
        let rows = drift_reconcile(&claimed, &claimed);
        sink = sink.wrapping_add(rows.len() as u64);
    }
    let drift_ns = t0.elapsed().as_nanos();
    println!(
        "bench drift_reconcile(100 edges) n={n} {:.0} ops/sec sink={sink}",
        n as f64 / (drift_ns as f64 / 1e9)
    );
}
