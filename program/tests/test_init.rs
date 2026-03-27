// ─────────────────────────────────────────────────────────────────────────────
// SEAM Protocol — Init Tests
// ─────────────────────────────────────────────────────────────────────────────

mod helpers;
use helpers::*;

use solana_sdk::pubkey::Pubkey;

#[test]
fn test_init_winner_queue_double_call_rejected() {
    // init_winner_queue() called twice should fail on the second call.
    let program_id = Pubkey::new_unique();
    let mollusk = setup_mollusk(&program_id);

    let payer = Pubkey::new_unique();
    let (ix, winner_queue_pda, global_stats_pda) = build_init_winner_queue_ix(&program_id, &payer);
    let (_, global_stats_acc) = build_global_stats(&program_id, 100);

    // First call succeeds
    let r1 = mollusk.process_instruction(&ix, &[
        (payer, funded_account(10_000_000_000)),
        (winner_queue_pda, uninit_pda_account()),
        system_program_keyed(),
        (global_stats_pda, global_stats_acc.clone()),
    ]);
    assert!(r1.program_result.is_ok(), "first init_winner_queue should succeed: {:?}", r1.program_result);

    // Second call fails (already initialized)
    let r2 = mollusk.process_instruction(&ix, &[
        (payer, funded_account(10_000_000_000)),
        (winner_queue_pda, get_account(&r1.resulting_accounts, &winner_queue_pda)),
        system_program_keyed(),
        (global_stats_pda, global_stats_acc),
    ]);
    assert!(r2.program_result.is_err(), "double init_winner_queue should fail (AlreadyInitialized)");
}
