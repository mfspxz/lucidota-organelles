use organelle_host::{CallContext, Host, Organelle};
use ref_contracts_vm::contracts::{MultiSigWallet, TransferContract};
use ref_contracts_vm::vm::{OpCode, Script, ScriptBuilder, Vm};
use ref_contracts_vm::{gas_costs, Contract, ContractState, ExecutionContext, GasMeter};
use serde_json::json;
use std::sync::Arc;

fn ctx() -> ExecutionContext {
    ExecutionContext {
        block_height: 100,
        block_timestamp: 1_750_000_000,
        caller: [1u8; 32],
        tx_fee: 0,
        kernel_signature_valid: true,
        confirmations: 20,
    }
}
fn state() -> ContractState {
    ContractState::genesis([1u8; 32], vec![2u8; 32])
}
fn run(script: &Script) -> Result<bool, String> {
    let mut gas = GasMeter::new(gas_costs::DEFAULT_LIMIT);
    Vm::execute(script, &state(), &ctx(), &mut gas)
        .map(|r| r.passed)
        .map_err(|e| e.to_string())
}
fn keys(n: usize) -> Vec<[u8; 32]> {
    (0..n)
        .map(|i| {
            let mut pk = [0u8; 32];
            pk[0] = i as u8 + 1;
            pk
        })
        .collect()
}

#[test]
fn valid_transfer_multisig_gas_preserved_wave163() {
    let bob = [2u8; 32];
    assert_eq!(run(&TransferContract::new(bob).compile()), Ok(true));
    let wallet = MultiSigWallet::new(2, keys(3));
    assert_eq!(run(&wallet.compile()), Ok(true));
    let h = Host::new();
    let o: Arc<dyn Organelle> = ref_contracts_vm::organelle();
    let out = o
        .handle(&CallContext::new("t", vec![]), &*h, "gas_costs", json!({}))
        .unwrap();
    assert_eq!(out["default_limit"], json!(gas_costs::DEFAULT_LIMIT));
}

#[test]
fn arithmetic_overflow_is_error_not_panic() {
    for op in [OpCode::Div, OpCode::Mod] {
        let mut sb = ScriptBuilder::new();
        sb.push_int(i64::MIN).push_int(-1).push_op(op);
        assert!(
            run(&sb.build()).is_err(),
            "{op:?} MIN/-1 must error, not panic"
        );
    }
}

#[test]
fn multisig_shape_validated() {
    // 0-of-3: threshold zero must not pass on kernel flag alone.
    let mut sb = ScriptBuilder::new();
    sb.push_int(0);
    for pk in keys(3) {
        sb.push_data(&pk);
    }
    sb.push_int(3).push_op(OpCode::CheckMultiSig);
    assert!(run(&sb.build()).is_err(), "0-of-3 multisig passed");
    // Negative N / M cast to huge usize.
    for (m, n) in [(-1i64, 3i64), (1, -1)] {
        let mut sb = ScriptBuilder::new();
        sb.push_data(&[7u8; 64]).push_int(m);
        for pk in keys(3) {
            sb.push_data(&pk);
        }
        sb.push_int(n).push_op(OpCode::CheckMultiSig);
        assert!(run(&sb.build()).is_err(), "m={m} n={n} passed");
    }
    // Duplicate / zero / short pubkeys and short sigs.
    let dup = keys(2);
    let mut sb = ScriptBuilder::new();
    sb.push_data(&[7u8; 64]).push_data(&[8u8; 64]).push_int(2);
    sb.push_data(&dup[0]).push_data(&dup[0]).push_int(2);
    sb.push_op(OpCode::CheckMultiSig);
    assert!(run(&sb.build()).is_err(), "duplicate pubkeys passed");
    let mut sb = ScriptBuilder::new();
    sb.push_data(&[7u8; 8])
        .push_int(1)
        .push_data(&[1u8; 32])
        .push_int(1);
    sb.push_op(OpCode::CheckMultiSig);
    assert!(run(&sb.build()).is_err(), "short signature passed");
    let mut sb = ScriptBuilder::new();
    sb.push_data(&[7u8; 64])
        .push_int(1)
        .push_data(&[0u8; 32])
        .push_int(1);
    sb.push_op(OpCode::CheckMultiSig);
    assert!(run(&sb.build()).is_err(), "zero pubkey passed");
}

#[test]
fn control_structure_validated_and_dead_return_inert() {
    // OP_RETURN in a skipped branch must not terminate execution.
    let mut sb = ScriptBuilder::new();
    sb.push_int(0)
        .push_op(OpCode::If)
        .push_op(OpCode::Return)
        .push_op(OpCode::EndIf)
        .push_int(1);
    assert_eq!(run(&sb.build()), Ok(true), "dead-branch RETURN executed");
    // Else/EndIf without If, and unclosed If, are malformed scripts.
    for ops in [
        vec![OpCode::Else, OpCode::Op1],
        vec![OpCode::EndIf, OpCode::Op1],
        vec![OpCode::Op1, OpCode::If, OpCode::Op1],
    ] {
        let mut sb = ScriptBuilder::new();
        for op in ops {
            sb.push_op(op);
        }
        assert!(run(&sb.build()).is_err(), "malformed control script passed");
    }
}

#[test]
fn unenforceable_contract_config_fails_closed() {
    // Recovery path was silently ignored (like the daily limit was).
    let wallet = MultiSigWallet::new(2, keys(3)).with_recovery(1, 86_400);
    assert!(
        run(&wallet.compile()).is_err(),
        "recovery wallet executed unenforced"
    );
    // Lock/maturity beyond i64 cast negative and passed instantly.
    let bob = [2u8; 32];
    assert!(
        run(&TransferContract::new(bob).with_lock(u64::MAX).compile()).is_err(),
        "u64::MAX lock passed"
    );
    assert!(
        run(&TransferContract::new(bob).with_maturity(u64::MAX).compile()).is_err(),
        "u64::MAX maturity passed"
    );
    // Zero recipient is the absent identity.
    let zero_state = ContractState::genesis([1u8; 32], vec![0u8; 32]);
    let mut gas = GasMeter::new(gas_costs::DEFAULT_LIMIT);
    assert!(
        Vm::execute(
            &TransferContract::new([0u8; 32]).compile(),
            &zero_state,
            &ctx(),
            &mut gas
        )
        .is_err(),
        "zero recipient transfer passed"
    );
}

#[test]
fn organelle_input_strict_and_echo_bounded() {
    let o: Arc<dyn Organelle> = ref_contracts_vm::organelle();
    let m = o.manifest();
    assert!(
        m.description.contains("strict"),
        "manifest: {}",
        m.description
    );
    assert_eq!(
        m.contracts[0].mutation_class,
        Some(organelle_manifest::MutationClass::ReadOnly)
    );
    let h = Host::new();
    let o: Arc<dyn Organelle> = ref_contracts_vm::organelle();
    for (input, want) in [
        (json!({"bogus": [1]}), "unknown field \"bogus\" (array)"),
        (json!(null), "input must be object, got null"),
        (json!([1]), "input must be object, got array"),
    ] {
        let e = o
            .handle(&CallContext::new("t", vec![]), &*h, "gas_costs", input)
            .unwrap_err();
        assert!(e.to_string().contains(want), "want {want:?} in {e}");
    }
    let long = format!("op\u{e0100}{}", "x".repeat(500));
    let e = o
        .handle(&CallContext::new("t", vec![]), &*h, &long, json!({}))
        .unwrap_err();
    assert!(!e.to_string().contains('\u{e0100}'), "echo leaked: {e}");
    assert!(e.to_string().chars().count() < 120, "echo unbounded: {e}");
}
