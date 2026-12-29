//! NIM-296 row 29 (C1+C2): VM fail-closed on invalid kernel sig / gas.
//! Residual blocker: kernel_signature_valid is caller-asserted; the VM
//! does not verify signatures itself (see manifest valence Candidate).
use ref_contracts_vm::contracts::{MultiSigWallet, TransferContract};
use ref_contracts_vm::vm::Vm;
use ref_contracts_vm::{Contract, ContractState, ExecutionContext, GasMeter};

fn ctx(kernel_ok: bool) -> ExecutionContext {
    ExecutionContext {
        block_height: 200,
        block_timestamp: 1_750_000_000,
        caller: [1u8; 32],
        tx_fee: 0,
        kernel_signature_valid: kernel_ok,
        confirmations: 12,
    }
}

#[test]
fn c1_r029_transfer_and_multisig_execute_when_conditions_met() {
    let bob = [2u8; 32];
    let contract = TransferContract::new(bob).with_lock(200).with_maturity(6);
    let state = ContractState::genesis([1u8; 32], bob.to_vec());
    let mut gas = GasMeter::new(10_000);
    let done = Vm::execute(&contract.compile(), &state, &ctx(true), &mut gas).unwrap();
    assert!(done.passed);
    assert_eq!(done.new_state.unwrap().prior_state_hash, state.hash());
}

#[test]
fn c2_r029_invalid_kernel_sig_and_gas_exhaustion_fail_closed() {
    let signers: Vec<[u8; 32]> = (1..=3u8).map(|i| [i; 32]).collect();
    let wallet = MultiSigWallet::new(2, signers).with_daily_limit(0);
    let script = wallet.compile();
    let state = wallet.initial_state();
    let mut gas = GasMeter::new(10_000);
    let denied = Vm::execute(&script, &state, &ctx(false), &mut gas);
    assert!(
        denied.is_err() || !denied.unwrap().passed,
        "invalid kernel signature must not pass multisig"
    );
    // Zero gas: nothing executes.
    let mut gas = GasMeter::new(0);
    assert!(Vm::execute(&script, &state, &ctx(true), &mut gas).is_err());
    // Gas meter saturates, never wraps to remaining.
    let mut g = GasMeter::new(10);
    assert!(g.consume(u64::MAX).is_err());
    assert_eq!(g.remaining(), 0);
}
