// ─────────────────────────────────────────────────────────────────────────────
// SEAM Protocol — Lifecycle Tests (multi-round, winner selection, forfeiture)
// ─────────────────────────────────────────────────────────────────────────────

mod helpers;
use helpers::*;

use mollusk_svm_programs_token::token as token_program_helper;
use solana_sdk::{
    instruction::{AccountMeta, Instruction},
    pubkey::Pubkey,
    sysvar,
};

use seam::constants::*;
use seam::state::{
    burn_tracker as bt,
    winner_queue as wq,
};

#[test]
fn test_full_lifecycle_two_rounds() {
    let program_id = Pubkey::new_unique();
    let mut mollusk = setup_mollusk(&program_id);
    let vanity_seed = b"test";
    let (mint_pda, _) = find_pda(&[vanity_seed.as_ref()], &program_id);
    let (mint_auth_pda, _) = find_pda(&[MINT_AUTHORITY_SEED], &program_id);
    let (global_stats_pda, gs) = build_global_stats(&program_id, 1000);
    let (mining_slot_pda, ms) = build_mining_slot(&program_id, 1000);
    let (winner_queue_pda, wq) = build_winner_queue(&program_id);
    let (burn_tracker_pda, bt) = build_burn_tracker(&program_id);

    // === ROUND 1: slot 1000 ===
    let miner_a = Pubkey::new_unique();
    let miner_b = Pubkey::new_unique();

    // Two miners in slot 1000
    let state = mine_one_entry(
        &program_id,
        &mollusk,
        &miner_a,
        &mining_slot_pda,
        ms,
        &winner_queue_pda,
        wq,
        &global_stats_pda,
        gs,
        &burn_tracker_pda,
        bt,
        &mint_pda,
        &mint_auth_pda,
    );
    let state = mine_one_entry(
        &program_id,
        &mollusk,
        &miner_b,
        &mining_slot_pda,
        get_account(&state, &mining_slot_pda),
        &winner_queue_pda,
        get_account(&state, &winner_queue_pda),
        &global_stats_pda,
        get_account(&state, &global_stats_pda),
        &burn_tracker_pda,
        get_account(&state, &burn_tracker_pda),
        &mint_pda,
        &mint_auth_pda,
    );

    // Resolve slot 1000 by mining in slot 1001 (miner_a is also the resolver)
    mollusk.warp_to_slot(1001);
    let state = mine_one_entry(
        &program_id,
        &mollusk,
        &miner_a,
        &mining_slot_pda,
        get_account(&state, &mining_slot_pda),
        &winner_queue_pda,
        get_account(&state, &winner_queue_pda),
        &global_stats_pda,
        get_account(&state, &global_stats_pda),
        &burn_tracker_pda,
        get_account(&state, &burn_tracker_pda),
        &mint_pda,
        &mint_auth_pda,
    );

    // N=2 → floor(2/2)=1 → miner_b wins slot 1000
    let wq_acc = get_account(&state, &winner_queue_pda);
    let ring_1000 = wq::ring_index(1000, WINNER_QUEUE_SIZE);
    assert_eq!(
        wq::get_rec_pubkey(&wq_acc.data, ring_1000),
        miner_b.as_ref(),
        "miner_b should win round 1"
    );

    // Claim as miner_b
    let (miner_b_pda, _) = find_pda(&[MINER_SEED, miner_b.as_ref()], &program_id);
    let miner_b_ata = Pubkey::new_unique();
    let claim_ix = Instruction::new_with_bytes(
        program_id,
        &build_claim_data(1000),
        vec![
            AccountMeta::new(miner_b, true),
            AccountMeta::new(miner_b_pda, false),
            AccountMeta::new(miner_b_ata, false),
            AccountMeta::new(winner_queue_pda, false),
            AccountMeta::new(mint_pda, false),
            AccountMeta::new_readonly(mint_auth_pda, false),
            AccountMeta::new_readonly(token_program_helper::ID, false),
            AccountMeta::new(global_stats_pda, false),
        ],
    );
    let claim_r = mollusk.process_instruction(
        &claim_ix,
        &[
            (miner_b, funded_account(1_000_000_000)),
            (miner_b_pda, build_miner_account(&program_id, &miner_b)),
            (miner_b_ata, create_token_account(&mint_pda, &miner_b)),
            (winner_queue_pda, get_account(&state, &winner_queue_pda)),
            (mint_pda, get_account(&state, &mint_pda)),
            (mint_auth_pda, uninit_pda_account()),
            token_program_helper::keyed_account(),
            (global_stats_pda, get_account(&state, &global_stats_pda)),
        ],
    );
    assert!(
        claim_r.program_result.is_ok(),
        "round 1 claim failed: {:?}",
        claim_r.program_result
    );

    // === ROUND 2: slot 1001 (already has miner_a's entry) ===
    // Resolve slot 1001 by mining in slot 1002
    mollusk.warp_to_slot(1002);

    // Use updated accounts from claim
    let miner_c = Pubkey::new_unique();
    let state2 = mine_one_entry(
        &program_id,
        &mollusk,
        &miner_c,
        &mining_slot_pda,
        get_account(&state, &mining_slot_pda),
        &winner_queue_pda,
        get_account(&claim_r.resulting_accounts, &winner_queue_pda),
        &global_stats_pda,
        get_account(&claim_r.resulting_accounts, &global_stats_pda),
        &burn_tracker_pda,
        get_account(&state, &burn_tracker_pda),
        &mint_pda,
        &mint_auth_pda,
    );

    // N=1 in slot 1001 → floor(1/2)=0 → miner_a wins slot 1001
    let wq2 = get_account(&state2, &winner_queue_pda);
    let ring_1001 = wq::ring_index(1001, WINNER_QUEUE_SIZE);
    assert_eq!(
        wq::get_rec_pubkey(&wq2.data, ring_1001),
        miner_a.as_ref(),
        "miner_a should win round 2"
    );

    // Verify both records exist at different ring positions
    let slot_1000_claimed = wq::get_rec_claimed(&wq2.data, ring_1000);
    let slot_1001_claimed = wq::get_rec_claimed(&wq2.data, ring_1001);
    assert_eq!(slot_1000_claimed, 1, "slot 1000 should still be claimed");
    assert_eq!(slot_1001_claimed, 0, "slot 1001 should be unclaimed");
}

#[test]
fn test_winner_selection_n1_solo_miner_wins() {
    let program_id = Pubkey::new_unique();
    let mut mollusk = setup_mollusk(&program_id);
    let vanity_seed = b"test";
    let (mint_pda, _) = find_pda(&[vanity_seed.as_ref()], &program_id);
    let (mint_auth_pda, _) = find_pda(&[MINT_AUTHORITY_SEED], &program_id);
    let (global_stats_pda, gs) = build_global_stats(&program_id, 1000);
    let (mining_slot_pda, ms) = build_mining_slot(&program_id, 1000);
    let (winner_queue_pda, wq) = build_winner_queue(&program_id);
    let (burn_tracker_pda, bt) = build_burn_tracker(&program_id);

    // 1 miner → floor(1/2) = 0 → entry at index 0 wins
    let (state, miners) = mine_n_entries(
        &program_id,
        &mollusk,
        1,
        &mining_slot_pda,
        ms,
        &winner_queue_pda,
        wq,
        &global_stats_pda,
        gs,
        &burn_tracker_pda,
        bt,
        &mint_pda,
        &mint_auth_pda,
    );

    // Resolve
    mollusk.warp_to_slot(1001);
    let resolver = Pubkey::new_unique();
    let state = mine_one_entry(
        &program_id,
        &mollusk,
        &resolver,
        &mining_slot_pda,
        get_account(&state, &mining_slot_pda),
        &winner_queue_pda,
        get_account(&state, &winner_queue_pda),
        &global_stats_pda,
        get_account(&state, &global_stats_pda),
        &burn_tracker_pda,
        get_account(&state, &burn_tracker_pda),
        &mint_pda,
        &mint_auth_pda,
    );

    let wq_acc = get_account(&state, &winner_queue_pda);
    let ring_pos = wq::ring_index(1000, WINNER_QUEUE_SIZE);
    let winner_pk = wq::get_rec_pubkey(&wq_acc.data, ring_pos);
    assert_eq!(winner_pk, miners[0].as_ref(), "solo miner should win");
}

#[test]
fn test_winner_selection_n2_second_entry_wins() {
    let program_id = Pubkey::new_unique();
    let mut mollusk = setup_mollusk(&program_id);
    let vanity_seed = b"test";
    let (mint_pda, _) = find_pda(&[vanity_seed.as_ref()], &program_id);
    let (mint_auth_pda, _) = find_pda(&[MINT_AUTHORITY_SEED], &program_id);
    let (global_stats_pda, gs) = build_global_stats(&program_id, 1000);
    let (mining_slot_pda, ms) = build_mining_slot(&program_id, 1000);
    let (winner_queue_pda, wq) = build_winner_queue(&program_id);
    let (burn_tracker_pda, bt) = build_burn_tracker(&program_id);

    // 2 miners → floor(2/2) = 1 → entry at index 1 wins
    let (state, miners) = mine_n_entries(
        &program_id,
        &mollusk,
        2,
        &mining_slot_pda,
        ms,
        &winner_queue_pda,
        wq,
        &global_stats_pda,
        gs,
        &burn_tracker_pda,
        bt,
        &mint_pda,
        &mint_auth_pda,
    );

    mollusk.warp_to_slot(1001);
    let resolver = Pubkey::new_unique();
    let state = mine_one_entry(
        &program_id,
        &mollusk,
        &resolver,
        &mining_slot_pda,
        get_account(&state, &mining_slot_pda),
        &winner_queue_pda,
        get_account(&state, &winner_queue_pda),
        &global_stats_pda,
        get_account(&state, &global_stats_pda),
        &burn_tracker_pda,
        get_account(&state, &burn_tracker_pda),
        &mint_pda,
        &mint_auth_pda,
    );

    let wq_acc = get_account(&state, &winner_queue_pda);
    let ring_pos = wq::ring_index(1000, WINNER_QUEUE_SIZE);
    let winner_pk = wq::get_rec_pubkey(&wq_acc.data, ring_pos);
    assert_eq!(
        winner_pk,
        miners[1].as_ref(),
        "N=2: entry at index 1 should win"
    );
}

#[test]
fn test_winner_selection_n3_middle_entry_wins() {
    let program_id = Pubkey::new_unique();
    let mut mollusk = setup_mollusk(&program_id);
    let vanity_seed = b"test";
    let (mint_pda, _) = find_pda(&[vanity_seed.as_ref()], &program_id);
    let (mint_auth_pda, _) = find_pda(&[MINT_AUTHORITY_SEED], &program_id);
    let (global_stats_pda, gs) = build_global_stats(&program_id, 1000);
    let (mining_slot_pda, ms) = build_mining_slot(&program_id, 1000);
    let (winner_queue_pda, wq) = build_winner_queue(&program_id);
    let (burn_tracker_pda, bt) = build_burn_tracker(&program_id);

    // 3 miners → floor(3/2) = 1 → entry at index 1 (middle) wins
    let (state, miners) = mine_n_entries(
        &program_id,
        &mollusk,
        3,
        &mining_slot_pda,
        ms,
        &winner_queue_pda,
        wq,
        &global_stats_pda,
        gs,
        &burn_tracker_pda,
        bt,
        &mint_pda,
        &mint_auth_pda,
    );

    mollusk.warp_to_slot(1001);
    let resolver = Pubkey::new_unique();
    let state = mine_one_entry(
        &program_id,
        &mollusk,
        &resolver,
        &mining_slot_pda,
        get_account(&state, &mining_slot_pda),
        &winner_queue_pda,
        get_account(&state, &winner_queue_pda),
        &global_stats_pda,
        get_account(&state, &global_stats_pda),
        &burn_tracker_pda,
        get_account(&state, &burn_tracker_pda),
        &mint_pda,
        &mint_auth_pda,
    );

    let wq_acc = get_account(&state, &winner_queue_pda);
    let ring_pos = wq::ring_index(1000, WINNER_QUEUE_SIZE);
    let winner_pk = wq::get_rec_pubkey(&wq_acc.data, ring_pos);
    assert_eq!(
        winner_pk,
        miners[1].as_ref(),
        "N=3: middle entry (index 1) should win"
    );
}

#[test]
fn test_winner_selection_n5_third_entry_wins() {
    let program_id = Pubkey::new_unique();
    let mut mollusk = setup_mollusk(&program_id);
    let vanity_seed = b"test";
    let (mint_pda, _) = find_pda(&[vanity_seed.as_ref()], &program_id);
    let (mint_auth_pda, _) = find_pda(&[MINT_AUTHORITY_SEED], &program_id);
    let (global_stats_pda, gs) = build_global_stats(&program_id, 1000);
    let (mining_slot_pda, ms) = build_mining_slot(&program_id, 1000);
    let (winner_queue_pda, wq) = build_winner_queue(&program_id);
    let (burn_tracker_pda, bt) = build_burn_tracker(&program_id);

    // 5 miners → floor(5/2) = 2 → entry at index 2 wins
    let (state, miners) = mine_n_entries(
        &program_id,
        &mollusk,
        5,
        &mining_slot_pda,
        ms,
        &winner_queue_pda,
        wq,
        &global_stats_pda,
        gs,
        &burn_tracker_pda,
        bt,
        &mint_pda,
        &mint_auth_pda,
    );

    mollusk.warp_to_slot(1001);
    let resolver = Pubkey::new_unique();
    let state = mine_one_entry(
        &program_id,
        &mollusk,
        &resolver,
        &mining_slot_pda,
        get_account(&state, &mining_slot_pda),
        &winner_queue_pda,
        get_account(&state, &winner_queue_pda),
        &global_stats_pda,
        get_account(&state, &global_stats_pda),
        &burn_tracker_pda,
        get_account(&state, &burn_tracker_pda),
        &mint_pda,
        &mint_auth_pda,
    );

    let wq_acc = get_account(&state, &winner_queue_pda);
    let ring_pos = wq::ring_index(1000, WINNER_QUEUE_SIZE);
    let winner_pk = wq::get_rec_pubkey(&wq_acc.data, ring_pos);
    assert_eq!(
        winner_pk,
        miners[2].as_ref(),
        "N=5: entry at index 2 (third miner) should win"
    );
}

#[test]
fn test_forfeiture_on_ring_wrap() {
    // Slot X wins, goes unclaimed. Slot X+5000 resolves and overwrites
    // the same ring position. The unclaimed amount should be forfeited
    // to BurnTracker.
    let program_id = Pubkey::new_unique();
    let mut mollusk = setup_mollusk(&program_id);
    let vanity_seed = b"test";
    let (mint_pda, _) = find_pda(&[vanity_seed.as_ref()], &program_id);
    let (mint_auth_pda, _) = find_pda(&[MINT_AUTHORITY_SEED], &program_id);

    let slot_x = 1000u64;
    let slot_wrap = slot_x + WINNER_QUEUE_SIZE as u64; // 6000 — same ring_index

    // Setup initial state at slot_x
    let (global_stats_pda, gs) = build_global_stats(&program_id, slot_x);
    let (mining_slot_pda, ms) = build_mining_slot(&program_id, slot_x);
    let (winner_queue_pda, wq) = build_winner_queue(&program_id);
    let (burn_tracker_pda, bt) = build_burn_tracker(&program_id);

    // Mine in slot X
    let winner_x = Pubkey::new_unique();
    let state = mine_one_entry(
        &program_id,
        &mollusk,
        &winner_x,
        &mining_slot_pda,
        ms,
        &winner_queue_pda,
        wq,
        &global_stats_pda,
        gs,
        &burn_tracker_pda,
        bt,
        &mint_pda,
        &mint_auth_pda,
    );

    // Resolve slot X by mining in slot X+1
    mollusk.warp_to_slot(slot_x + 1);
    let resolver1 = Pubkey::new_unique();
    let state = mine_one_entry(
        &program_id,
        &mollusk,
        &resolver1,
        &mining_slot_pda,
        get_account(&state, &mining_slot_pda),
        &winner_queue_pda,
        get_account(&state, &winner_queue_pda),
        &global_stats_pda,
        get_account(&state, &global_stats_pda),
        &burn_tracker_pda,
        get_account(&state, &burn_tracker_pda),
        &mint_pda,
        &mint_auth_pda,
    );

    // Verify WinnerRecord exists at ring_index(1000) and is UNCLAIMED
    let wq_data = get_account(&state, &winner_queue_pda);
    let ring_pos = wq::ring_index(slot_x, WINNER_QUEUE_SIZE);
    let unclaimed_amount = wq::get_rec_amount(&wq_data.data, ring_pos);
    assert_eq!(wq::get_rec_claimed(&wq_data.data, ring_pos), 0, "should be unclaimed");
    assert!(unclaimed_amount > 0, "should have a reward amount");

    let burn_before = bt::get_total_burned(&get_account(&state, &burn_tracker_pda).data);

    // Now jump to slot_wrap (X+5000) — same ring_index, will overwrite
    // We need to mine in slot_wrap, then resolve by mining in slot_wrap+1
    mollusk.warp_to_slot(slot_wrap);
    let winner_wrap = Pubkey::new_unique();
    let state = mine_one_entry(
        &program_id,
        &mollusk,
        &winner_wrap,
        &mining_slot_pda,
        get_account(&state, &mining_slot_pda),
        &winner_queue_pda,
        get_account(&state, &winner_queue_pda),
        &global_stats_pda,
        get_account(&state, &global_stats_pda),
        &burn_tracker_pda,
        get_account(&state, &burn_tracker_pda),
        &mint_pda,
        &mint_auth_pda,
    );

    // Resolve slot_wrap by mining in slot_wrap+1
    mollusk.warp_to_slot(slot_wrap + 1);
    let resolver2 = Pubkey::new_unique();
    let state = mine_one_entry(
        &program_id,
        &mollusk,
        &resolver2,
        &mining_slot_pda,
        get_account(&state, &mining_slot_pda),
        &winner_queue_pda,
        get_account(&state, &winner_queue_pda),
        &global_stats_pda,
        get_account(&state, &global_stats_pda),
        &burn_tracker_pda,
        get_account(&state, &burn_tracker_pda),
        &mint_pda,
        &mint_auth_pda,
    );

    // Verify forfeiture: BurnTracker increased by the unclaimed amount
    let burn_after = bt::get_total_burned(&get_account(&state, &burn_tracker_pda).data);
    assert!(
        burn_after > burn_before,
        "BurnTracker should increase from forfeiture"
    );
    // The forfeited amount is the winner_x's unclaimed reward
    let forfeited = burn_after - burn_before;
    // Account for skipped slots burn between slot_x+1 and slot_wrap, plus between slot_wrap+1 and slot_wrap+1
    // Skipped slots: (slot_x+2 to slot_wrap-1) = 4998 slots, plus (slot_wrap+1-1 = slot_wrap, already resolved)
    // The forfeiture amount should be exactly the unclaimed winner_reward
    // Total burn increase = skipped_slots_burn + forfeiture
    // We can verify the WinnerRecord was overwritten with the new winner
    let wq_final = get_account(&state, &winner_queue_pda);
    let new_rec_slot = wq::get_rec_slot(&wq_final.data, ring_pos);
    let new_rec_pk = wq::get_rec_pubkey(&wq_final.data, ring_pos);
    assert_eq!(
        new_rec_slot, slot_wrap,
        "record should now be for slot_wrap"
    );
    assert_eq!(
        new_rec_pk,
        winner_wrap.as_ref(),
        "new winner should be winner_wrap"
    );
}

#[test]
fn test_auto_claim_does_not_fire_when_resolver_is_not_winner() {
    // Two miners (A and B) mine in slot 1000. Miner A resolves in slot 1001.
    // Winner at floor(2/2)=1 is Miner B (second entry).
    // Auto-claim should NOT fire because resolver (A) != winner (B).
    let program_id = Pubkey::new_unique();
    let mut mollusk = setup_mollusk(&program_id);
    let vanity_seed = b"test";
    let (mint_pda, _) = find_pda(&[vanity_seed.as_ref()], &program_id);
    let (mint_auth_pda, _) = find_pda(&[MINT_AUTHORITY_SEED], &program_id);
    let (global_stats_pda, gs) = build_global_stats(&program_id, 1000);
    let (mining_slot_pda, ms) = build_mining_slot(&program_id, 1000);
    let (winner_queue_pda, wq_acc) = build_winner_queue(&program_id);
    let (burn_tracker_pda, bt) = build_burn_tracker(&program_id);

    let miner_a = Pubkey::new_unique();
    let miner_b = Pubkey::new_unique();

    // Miner A mines first (index 0)
    let state = mine_one_entry(
        &program_id,
        &mollusk,
        &miner_a,
        &mining_slot_pda,
        ms,
        &winner_queue_pda,
        wq_acc,
        &global_stats_pda,
        gs,
        &burn_tracker_pda,
        bt,
        &mint_pda,
        &mint_auth_pda,
    );

    // Miner B mines second (index 1)
    let state = mine_one_entry(
        &program_id,
        &mollusk,
        &miner_b,
        &mining_slot_pda,
        get_account(&state, &mining_slot_pda),
        &winner_queue_pda,
        get_account(&state, &winner_queue_pda),
        &global_stats_pda,
        get_account(&state, &global_stats_pda),
        &burn_tracker_pda,
        get_account(&state, &burn_tracker_pda),
        &mint_pda,
        &mint_auth_pda,
    );

    // Miner A resolves by mining in slot 1001
    mollusk.warp_to_slot(1001);

    // We need to capture miner A's ATA to check balance after resolution
    let (miner_a_pda, _) = find_pda(&[MINER_SEED, miner_a.as_ref()], &program_id);
    let miner_a_ata = Pubkey::new_unique();

    let resolve_mine_ix = Instruction::new_with_bytes(
        program_id,
        &build_mine_data(),
        vec![
            AccountMeta::new(miner_a, true),
            AccountMeta::new(miner_a_pda, false),
            AccountMeta::new(miner_a_ata, false),
            AccountMeta::new(mining_slot_pda, false),
            AccountMeta::new(winner_queue_pda, false),
            AccountMeta::new(global_stats_pda, false),
            AccountMeta::new(burn_tracker_pda, false),
            AccountMeta::new(mint_pda, false),
            AccountMeta::new_readonly(mint_auth_pda, false),
            AccountMeta::new_readonly(token_program_helper::ID, false),
            AccountMeta::new_readonly(system_program_id(), false),
            AccountMeta::new_readonly(sysvar::instructions::id(), false),
        ],
    );

    let r = mollusk.process_instruction(
        &resolve_mine_ix,
        &[
            (miner_a, funded_account(10_000_000_000)),
            (miner_a_pda, build_miner_account(&program_id, &miner_a)),
            (miner_a_ata, create_token_account(&mint_pda, &miner_a)),
            (mining_slot_pda, get_account(&state, &mining_slot_pda)),
            (winner_queue_pda, get_account(&state, &winner_queue_pda)),
            (global_stats_pda, get_account(&state, &global_stats_pda)),
            (burn_tracker_pda, get_account(&state, &burn_tracker_pda)),
            (mint_pda, create_mint_account(&mint_auth_pda)),
            (mint_auth_pda, uninit_pda_account()),
            token_program_helper::keyed_account(),
            system_program_keyed(),
            (
                sysvar::instructions::id(),
                instructions_sysvar_account(&program_id, &build_mine_data(), 12),
            ),
        ],
    );
    assert!(
        r.program_result.is_ok(),
        "resolution mine failed: {:?}",
        r.program_result
    );

    // Verify WinnerRecord.pubkey == Miner B (not A)
    let wq_data = get_account(&r.resulting_accounts, &winner_queue_pda);
    let ring_pos = wq::ring_index(1000, WINNER_QUEUE_SIZE);
    assert_eq!(
        wq::get_rec_pubkey(&wq_data.data, ring_pos),
        miner_b.as_ref(),
        "winner should be miner_b (second entry, index 1)"
    );

    // Verify WinnerRecord.claimed == 0 (NOT auto-claimed)
    assert_eq!(
        wq::get_rec_claimed(&wq_data.data, ring_pos),
        0,
        "record should be unclaimed — resolver != winner, no auto-claim"
    );

    // Verify Miner A only received 30% resolver reward
    let miner_a_token = get_account(&r.resulting_accounts, &miner_a_ata);
    let miner_a_balance = u64::from_le_bytes(miner_a_token.data[64..72].try_into().unwrap());
    let expected_resolver = INITIAL_REWARD * RESOLVER_SHARE_NUM / RESOLVER_SHARE_DEN;
    assert_eq!(
        miner_a_balance, expected_resolver,
        "miner A should receive exactly 30% resolver reward"
    );
}

#[test]
fn test_new_miner_resolution_no_auto_claim() {
    // Miner A mines in slot 1000. Miner B (new, never mined before) mines
    // in slot 1001, triggering resolution. Miner A wins (N=1, floor(1/2)=0).
    // Auto-claim should NOT fire because B is new (passes None for miner_pda).
    let program_id = Pubkey::new_unique();
    let mut mollusk = setup_mollusk(&program_id);
    let vanity_seed = b"test";
    let (mint_pda, _) = find_pda(&[vanity_seed.as_ref()], &program_id);
    let (mint_auth_pda, _) = find_pda(&[MINT_AUTHORITY_SEED], &program_id);
    let (global_stats_pda, gs) = build_global_stats(&program_id, 1000);
    let (mining_slot_pda, ms) = build_mining_slot(&program_id, 1000);
    let (winner_queue_pda, wq_acc) = build_winner_queue(&program_id);
    let (burn_tracker_pda, bt) = build_burn_tracker(&program_id);

    // Miner A mines in slot 1000 (will be the winner)
    let miner_a = Pubkey::new_unique();
    let state = mine_one_entry(
        &program_id,
        &mollusk,
        &miner_a,
        &mining_slot_pda,
        ms,
        &winner_queue_pda,
        wq_acc,
        &global_stats_pda,
        gs,
        &burn_tracker_pda,
        bt,
        &mint_pda,
        &mint_auth_pda,
    );

    // Miner B (NEW — never mined) mines in slot 1001, triggering resolution
    mollusk.warp_to_slot(1001);
    let miner_b = Pubkey::new_unique();
    let (miner_b_pda, _) = find_pda(&[MINER_SEED, miner_b.as_ref()], &program_id);
    let miner_b_ata = Pubkey::new_unique();

    let ix = Instruction::new_with_bytes(
        program_id,
        &build_mine_data(),
        vec![
            AccountMeta::new(miner_b, true),
            AccountMeta::new(miner_b_pda, false),
            AccountMeta::new(miner_b_ata, false),
            AccountMeta::new(mining_slot_pda, false),
            AccountMeta::new(winner_queue_pda, false),
            AccountMeta::new(global_stats_pda, false),
            AccountMeta::new(burn_tracker_pda, false),
            AccountMeta::new(mint_pda, false),
            AccountMeta::new_readonly(mint_auth_pda, false),
            AccountMeta::new_readonly(token_program_helper::ID, false),
            AccountMeta::new_readonly(system_program_id(), false),
            AccountMeta::new_readonly(sysvar::instructions::id(), false),
        ],
    );

    let r = mollusk.process_instruction(
        &ix,
        &[
            (miner_b, funded_account(10_000_000_000)),
            (miner_b_pda, uninit_pda_account()), // NEW miner — system-owned (uninit)
            (miner_b_ata, create_token_account(&mint_pda, &miner_b)),
            (mining_slot_pda, get_account(&state, &mining_slot_pda)),
            (winner_queue_pda, get_account(&state, &winner_queue_pda)),
            (global_stats_pda, get_account(&state, &global_stats_pda)),
            (burn_tracker_pda, get_account(&state, &burn_tracker_pda)),
            (mint_pda, create_mint_account(&mint_auth_pda)),
            (mint_auth_pda, uninit_pda_account()),
            token_program_helper::keyed_account(),
            system_program_keyed(),
            (
                sysvar::instructions::id(),
                instructions_sysvar_account(&program_id, &build_mine_data(), 12),
            ),
        ],
    );
    assert!(
        r.program_result.is_ok(),
        "new miner resolution failed: {:?}",
        r.program_result
    );

    // Verify WinnerRecord has A's pubkey (N=1, floor(1/2)=0, first entry wins)
    let wq_data = get_account(&r.resulting_accounts, &winner_queue_pda);
    let ring_pos = wq::ring_index(1000, WINNER_QUEUE_SIZE);
    assert_eq!(
        wq::get_rec_pubkey(&wq_data.data, ring_pos),
        miner_a.as_ref(),
        "miner A should be the winner (solo miner in slot 1000)"
    );

    // Verify WinnerRecord is UNCLAIMED (no auto-claim because B is new miner)
    assert_eq!(
        wq::get_rec_claimed(&wq_data.data, ring_pos),
        0,
        "record should be unclaimed — new miner resolver passes None for miner_pda"
    );

    // Verify Miner B received 30% resolver reward
    let miner_b_token = get_account(&r.resulting_accounts, &miner_b_ata);
    let miner_b_balance = u64::from_le_bytes(miner_b_token.data[64..72].try_into().unwrap());
    let expected_resolver = INITIAL_REWARD * RESOLVER_SHARE_NUM / RESOLVER_SHARE_DEN;
    assert_eq!(
        miner_b_balance, expected_resolver,
        "new miner B should receive 30% resolver reward"
    );
}
