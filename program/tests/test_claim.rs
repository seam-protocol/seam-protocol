// ─────────────────────────────────────────────────────────────────────────────
// SEAM Protocol — Claim Tests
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
    miner_account as ma,
    winner_queue as wq,
};

#[test]
fn test_claim_after_resolution() {
    let program_id = Pubkey::new_unique();
    let mut mollusk = setup_mollusk(&program_id);
    let slot_a = 1000u64;

    let vanity_seed = b"test";
    let (mint_pda, _) = find_pda(&[vanity_seed.as_ref()], &program_id);
    let (mint_auth_pda, _) = find_pda(&[MINT_AUTHORITY_SEED], &program_id);
    let (global_stats_pda, global_stats_acc) = build_global_stats(&program_id, slot_a);
    let (mining_slot_pda, mining_slot_acc) = build_mining_slot(&program_id, slot_a);
    let (winner_queue_pda, winner_queue_acc) = build_winner_queue(&program_id);
    let (burn_tracker_pda, burn_tracker_acc) = build_burn_tracker(&program_id);

    // Mine in slot A
    let winner = Pubkey::new_unique();
    let state = mine_one_entry(
        &program_id,
        &mollusk,
        &winner,
        &mining_slot_pda,
        mining_slot_acc,
        &winner_queue_pda,
        winner_queue_acc,
        &global_stats_pda,
        global_stats_acc,
        &burn_tracker_pda,
        burn_tracker_acc,
        &mint_pda,
        &mint_auth_pda,
    );

    // Advance slot + mine to trigger resolution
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

    // Now claim as winner for slot_a
    let (winner_pda, _) = find_pda(&[MINER_SEED, winner.as_ref()], &program_id);
    let winner_ata = Pubkey::new_unique();

    let claim_ix = Instruction::new_with_bytes(
        program_id,
        &build_claim_data(slot_a),
        vec![
            AccountMeta::new(winner, true),                  // [0] caller/winner
            AccountMeta::new(winner_pda, false),             // [1] miner_pda
            AccountMeta::new(winner_ata, false),             // [2] winner's ATA
            AccountMeta::new(winner_queue_pda, false),       // [3]
            AccountMeta::new(mint_pda, false),               // [4]
            AccountMeta::new_readonly(mint_auth_pda, false), // [5]
            AccountMeta::new_readonly(token_program_helper::ID, false), // [6]
            AccountMeta::new(global_stats_pda, false),       // [7]
        ],
    );

    let r = mollusk.process_instruction(
        &claim_ix,
        &[
            (winner, funded_account(1_000_000_000)),
            (winner_pda, build_miner_account(&program_id, &winner)),
            (winner_ata, create_token_account(&mint_pda, &winner)),
            (winner_queue_pda, get_account(&state, &winner_queue_pda)),
            (mint_pda, get_account(&state, &mint_pda)),
            (mint_auth_pda, uninit_pda_account()),
            token_program_helper::keyed_account(),
            (global_stats_pda, get_account(&state, &global_stats_pda)),
        ],
    );

    assert!(
        r.program_result.is_ok(),
        "claim() failed: {:?}",
        r.program_result
    );

    // Verify winner received 70% reward
    let winner_token = get_account(&r.resulting_accounts, &winner_ata);
    let winner_balance = u64::from_le_bytes(winner_token.data[64..72].try_into().unwrap());
    let expected = INITIAL_REWARD - (INITIAL_REWARD * RESOLVER_SHARE_NUM / RESOLVER_SHARE_DEN);
    assert_eq!(
        winner_balance, expected,
        "winner should receive 70% = {}",
        expected
    );

    // Verify record marked as claimed
    let wq_acc = get_account(&r.resulting_accounts, &winner_queue_pda);
    let ring_pos = wq::ring_index(slot_a, WINNER_QUEUE_SIZE);
    assert_eq!(wq::get_rec_claimed(&wq_acc.data, ring_pos), 1, "should be marked claimed");

    // Verify MinerAccountPDA stats updated
    let miner_acc = get_account(&r.resulting_accounts, &winner_pda);
    let total_earned = ma::get_total_earned(&miner_acc.data);
    let wins = ma::get_wins(&miner_acc.data);
    assert_eq!(total_earned, expected, "total_earned should match reward");
    assert_eq!(wins, 1, "wins should be 1");
}

#[test]
fn test_double_claim_is_idempotent_noop() {
    let program_id = Pubkey::new_unique();
    let mut mollusk = setup_mollusk(&program_id);
    let slot_a = 1000u64;

    let vanity_seed = b"test";
    let (mint_pda, _) = find_pda(&[vanity_seed.as_ref()], &program_id);
    let (mint_auth_pda, _) = find_pda(&[MINT_AUTHORITY_SEED], &program_id);
    let (global_stats_pda, gs_acc) = build_global_stats(&program_id, slot_a);
    let (mining_slot_pda, ms_acc) = build_mining_slot(&program_id, slot_a);
    let (winner_queue_pda, wq_acc) = build_winner_queue(&program_id);
    let (burn_tracker_pda, bt_acc) = build_burn_tracker(&program_id);

    // Mine + resolve
    let winner = Pubkey::new_unique();
    let state = mine_one_entry(
        &program_id,
        &mollusk,
        &winner,
        &mining_slot_pda,
        ms_acc,
        &winner_queue_pda,
        wq_acc,
        &global_stats_pda,
        gs_acc,
        &burn_tracker_pda,
        bt_acc,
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

    // First claim succeeds
    let (winner_pda, _) = find_pda(&[MINER_SEED, winner.as_ref()], &program_id);
    let winner_ata = Pubkey::new_unique();
    let claim_ix = Instruction::new_with_bytes(
        program_id,
        &build_claim_data(slot_a),
        vec![
            AccountMeta::new(winner, true),
            AccountMeta::new(winner_pda, false),
            AccountMeta::new(winner_ata, false),
            AccountMeta::new(winner_queue_pda, false),
            AccountMeta::new(mint_pda, false),
            AccountMeta::new_readonly(mint_auth_pda, false),
            AccountMeta::new_readonly(token_program_helper::ID, false),
            AccountMeta::new(global_stats_pda, false),
        ],
    );

    let r1 = mollusk.process_instruction(
        &claim_ix,
        &[
            (winner, funded_account(1_000_000_000)),
            (winner_pda, build_miner_account(&program_id, &winner)),
            (winner_ata, create_token_account(&mint_pda, &winner)),
            (winner_queue_pda, get_account(&state, &winner_queue_pda)),
            (mint_pda, get_account(&state, &mint_pda)),
            (mint_auth_pda, uninit_pda_account()),
            token_program_helper::keyed_account(),
            (global_stats_pda, get_account(&state, &global_stats_pda)),
        ],
    );
    assert!(
        r1.program_result.is_ok(),
        "first claim should succeed: {:?}",
        r1.program_result
    );

    // Second claim should fail with AlreadyClaimed
    let r2 = mollusk.process_instruction(
        &claim_ix,
        &[
            (winner, funded_account(1_000_000_000)),
            (winner_pda, get_account(&r1.resulting_accounts, &winner_pda)),
            (winner_ata, get_account(&r1.resulting_accounts, &winner_ata)),
            (
                winner_queue_pda,
                get_account(&r1.resulting_accounts, &winner_queue_pda),
            ),
            (mint_pda, get_account(&r1.resulting_accounts, &mint_pda)),
            (mint_auth_pda, uninit_pda_account()),
            token_program_helper::keyed_account(),
            (
                global_stats_pda,
                get_account(&r1.resulting_accounts, &global_stats_pda),
            ),
        ],
    );
    assert!(
        r2.program_result.is_ok(),
        "double claim should succeed as idempotent no-op: {:?}",
        r2.program_result
    );

    // Verify no extra tokens were minted (idempotent — balance unchanged)
    let ata_after_first = get_account(&r1.resulting_accounts, &winner_ata);
    let ata_after_second = get_account(&r2.resulting_accounts, &winner_ata);
    assert_eq!(
        ata_after_first.data[64..72],
        ata_after_second.data[64..72],
        "idempotent claim should not mint additional tokens"
    );
}

#[test]
fn test_claim_wrong_pubkey_rejected() {
    let program_id = Pubkey::new_unique();
    let mut mollusk = setup_mollusk(&program_id);
    let vanity_seed = b"test";
    let (mint_pda, _) = find_pda(&[vanity_seed.as_ref()], &program_id);
    let (mint_auth_pda, _) = find_pda(&[MINT_AUTHORITY_SEED], &program_id);
    let (global_stats_pda, gs) = build_global_stats(&program_id, 1000);
    let (mining_slot_pda, ms) = build_mining_slot(&program_id, 1000);
    let (winner_queue_pda, wq) = build_winner_queue(&program_id);
    let (burn_tracker_pda, bt) = build_burn_tracker(&program_id);

    let real_winner = Pubkey::new_unique();
    let state = mine_one_entry(
        &program_id,
        &mollusk,
        &real_winner,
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

    // Attacker tries to claim real_winner's slot
    let attacker = Pubkey::new_unique();
    let (attacker_pda, _) = find_pda(&[MINER_SEED, attacker.as_ref()], &program_id);
    let attacker_ata = Pubkey::new_unique();

    let ix = Instruction::new_with_bytes(
        program_id,
        &build_claim_data(1000),
        vec![
            AccountMeta::new(attacker, true),
            AccountMeta::new(attacker_pda, false),
            AccountMeta::new(attacker_ata, false),
            AccountMeta::new(winner_queue_pda, false),
            AccountMeta::new(mint_pda, false),
            AccountMeta::new_readonly(mint_auth_pda, false),
            AccountMeta::new_readonly(token_program_helper::ID, false),
            AccountMeta::new(global_stats_pda, false),
        ],
    );

    let r = mollusk.process_instruction(
        &ix,
        &[
            (attacker, funded_account(1_000_000_000)),
            (attacker_pda, build_miner_account(&program_id, &attacker)),
            (attacker_ata, create_token_account(&mint_pda, &attacker)),
            (winner_queue_pda, get_account(&state, &winner_queue_pda)),
            (mint_pda, get_account(&state, &mint_pda)),
            (mint_auth_pda, uninit_pda_account()),
            token_program_helper::keyed_account(),
            (global_stats_pda, get_account(&state, &global_stats_pda)),
        ],
    );

    assert!(
        r.program_result.is_err(),
        "claim with wrong pubkey should fail (NotWinner)"
    );
}

#[test]
fn test_claim_slot_mismatch_rejected() {
    // Winner wins slot 1000. Claim with slot 6000 (same ring_index but wrong slot).
    let program_id = Pubkey::new_unique();
    let mut mollusk = setup_mollusk(&program_id);
    let vanity_seed = b"test";
    let (mint_pda, _) = find_pda(&[vanity_seed.as_ref()], &program_id);
    let (mint_auth_pda, _) = find_pda(&[MINT_AUTHORITY_SEED], &program_id);
    let (global_stats_pda, gs) = build_global_stats(&program_id, 1000);
    let (mining_slot_pda, ms) = build_mining_slot(&program_id, 1000);
    let (winner_queue_pda, wq) = build_winner_queue(&program_id);
    let (burn_tracker_pda, bt) = build_burn_tracker(&program_id);

    let winner = Pubkey::new_unique();
    let state = mine_one_entry(
        &program_id,
        &mollusk,
        &winner,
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

    // Try to claim with slot 6000 (same ring_index as 1000, but record is for 1000)
    let wrong_slot = 1000 + WINNER_QUEUE_SIZE as u64; // 6000
    let (winner_pda, _) = find_pda(&[MINER_SEED, winner.as_ref()], &program_id);
    let winner_ata = Pubkey::new_unique();

    let ix = Instruction::new_with_bytes(
        program_id,
        &build_claim_data(wrong_slot),
        vec![
            AccountMeta::new(winner, true),
            AccountMeta::new(winner_pda, false),
            AccountMeta::new(winner_ata, false),
            AccountMeta::new(winner_queue_pda, false),
            AccountMeta::new(mint_pda, false),
            AccountMeta::new_readonly(mint_auth_pda, false),
            AccountMeta::new_readonly(token_program_helper::ID, false),
            AccountMeta::new(global_stats_pda, false),
        ],
    );

    let r = mollusk.process_instruction(
        &ix,
        &[
            (winner, funded_account(1_000_000_000)),
            (winner_pda, build_miner_account(&program_id, &winner)),
            (winner_ata, create_token_account(&mint_pda, &winner)),
            (winner_queue_pda, get_account(&state, &winner_queue_pda)),
            (mint_pda, get_account(&state, &mint_pda)),
            (mint_auth_pda, uninit_pda_account()),
            token_program_helper::keyed_account(),
            (global_stats_pda, get_account(&state, &global_stats_pda)),
        ],
    );

    assert!(
        r.program_result.is_err(),
        "claim with wrong slot should fail (SlotMismatch)"
    );
}

#[test]
fn test_claim_zero_amount_succeeds_as_noop() {
    // A WinnerRecord with amount=0 (reward exhausted) should still be
    // claimable — MintTo is skipped, record marked claimed, stats += 0.
    let program_id = Pubkey::new_unique();
    let mollusk = setup_mollusk(&program_id);
    let vanity_seed = b"test";
    let (mint_pda, _) = find_pda(&[vanity_seed.as_ref()], &program_id);
    let (mint_auth_pda, _) = find_pda(&[MINT_AUTHORITY_SEED], &program_id);
    let (global_stats_pda, gs) = build_global_stats(&program_id, 1000);
    let (winner_queue_pda, _) = find_pda(&[WINNER_QUEUE_SEED], &program_id);

    // Manually construct a WinnerRecord with amount=0
    let winner = Pubkey::new_unique();
    let slot = 1000u64;
    let mut wq_data = vec![0u8; WINNER_QUEUE_SIZE_BYTES];
    wq_data[wq::DISCRIMINATOR_OFFSET] = WINNER_QUEUE_DISC;
    wq::set_capacity(&mut wq_data, WINNER_QUEUE_SIZE);
    let ring_pos = wq::ring_index(slot, WINNER_QUEUE_SIZE);
    wq::set_rec_slot(&mut wq_data, ring_pos, slot);
    wq::set_rec_pubkey(&mut wq_data, ring_pos, winner.as_ref());
    // amount = 0 (already zeroed)
    // claimed = 0 (already zeroed)
    let wq = program_account_with_data(&program_id, wq_data);

    let (winner_pda, _) = find_pda(&[MINER_SEED, winner.as_ref()], &program_id);
    let winner_ata = Pubkey::new_unique();

    let ix = Instruction::new_with_bytes(
        program_id,
        &build_claim_data(slot),
        vec![
            AccountMeta::new(winner, true),
            AccountMeta::new(winner_pda, false),
            AccountMeta::new(winner_ata, false),
            AccountMeta::new(winner_queue_pda, false),
            AccountMeta::new(mint_pda, false),
            AccountMeta::new_readonly(mint_auth_pda, false),
            AccountMeta::new_readonly(token_program_helper::ID, false),
            AccountMeta::new(global_stats_pda, false),
        ],
    );

    let r = mollusk.process_instruction(
        &ix,
        &[
            (winner, funded_account(1_000_000_000)),
            (winner_pda, build_miner_account(&program_id, &winner)),
            (winner_ata, create_token_account(&mint_pda, &winner)),
            (winner_queue_pda, wq),
            (mint_pda, create_mint_account(&mint_auth_pda)),
            (mint_auth_pda, uninit_pda_account()),
            token_program_helper::keyed_account(),
            (global_stats_pda, gs),
        ],
    );

    assert!(
        r.program_result.is_ok(),
        "claim with amount=0 should succeed: {:?}",
        r.program_result
    );

    // Record should be marked claimed
    let wq_result = get_account(&r.resulting_accounts, &winner_queue_pda);
    let claimed = wq::get_rec_claimed(&wq_result.data, ring_pos);
    assert_eq!(
        claimed, 1,
        "zero-amount record should still be marked claimed"
    );

    // ATA balance should remain 0
    let ata_result = get_account(&r.resulting_accounts, &winner_ata);
    let balance = u64::from_le_bytes(ata_result.data[64..72].try_into().unwrap());
    assert_eq!(balance, 0, "no tokens minted for zero reward");
}

#[test]
fn test_claim_slot_zero_on_fresh_queue() {
    // slot=0 on a fresh WinnerQueue: rec_slot=0 matches passed slot=0.
    // The SLOT CHECK PASSES. Defense relies entirely on the pubkey check.
    let program_id = Pubkey::new_unique();
    let mollusk = setup_mollusk(&program_id);
    let vanity_seed = b"test";
    let (mint_pda, _) = find_pda(&[vanity_seed.as_ref()], &program_id);
    let (mint_auth_pda, _) = find_pda(&[MINT_AUTHORITY_SEED], &program_id);
    let (global_stats_pda, gs) = build_global_stats(&program_id, 1000);
    let (winner_queue_pda, wq) = build_winner_queue(&program_id); // fresh, all zeros

    let attacker = Pubkey::new_unique();
    let (attacker_pda, _) = find_pda(&[MINER_SEED, attacker.as_ref()], &program_id);
    let attacker_ata = Pubkey::new_unique();

    let ix = Instruction::new_with_bytes(
        program_id,
        &build_claim_data(0), // slot = 0
        vec![
            AccountMeta::new(attacker, true),
            AccountMeta::new(attacker_pda, false),
            AccountMeta::new(attacker_ata, false),
            AccountMeta::new(winner_queue_pda, false),
            AccountMeta::new(mint_pda, false),
            AccountMeta::new_readonly(mint_auth_pda, false),
            AccountMeta::new_readonly(token_program_helper::ID, false),
            AccountMeta::new(global_stats_pda, false),
        ],
    );

    let r = mollusk.process_instruction(
        &ix,
        &[
            (attacker, funded_account(1_000_000_000)),
            (attacker_pda, build_miner_account(&program_id, &attacker)),
            (attacker_ata, create_token_account(&mint_pda, &attacker)),
            (winner_queue_pda, wq),
            (mint_pda, create_mint_account(&mint_auth_pda)),
            (mint_auth_pda, uninit_pda_account()),
            token_program_helper::keyed_account(),
            (global_stats_pda, gs),
        ],
    );

    // Must fail — attacker's pubkey doesn't match [0; 32] in the zeroed record
    assert!(
        r.program_result.is_err(),
        "claim(slot=0) on fresh queue should fail (NotWinner)"
    );
}

#[test]
fn test_claim_slot_u64_max() {
    // slot=u64::MAX maps to ring_index 3615. The record there (if any)
    // will have a different slot → SlotMismatch.
    let program_id = Pubkey::new_unique();
    let mollusk = setup_mollusk(&program_id);
    let vanity_seed = b"test";
    let (mint_pda, _) = find_pda(&[vanity_seed.as_ref()], &program_id);
    let (mint_auth_pda, _) = find_pda(&[MINT_AUTHORITY_SEED], &program_id);
    let (global_stats_pda, gs) = build_global_stats(&program_id, 1000);
    let (winner_queue_pda, wq) = build_winner_queue(&program_id);

    let attacker = Pubkey::new_unique();
    let (attacker_pda, _) = find_pda(&[MINER_SEED, attacker.as_ref()], &program_id);
    let attacker_ata = Pubkey::new_unique();

    let ix = Instruction::new_with_bytes(
        program_id,
        &build_claim_data(u64::MAX), // slot = u64::MAX
        vec![
            AccountMeta::new(attacker, true),
            AccountMeta::new(attacker_pda, false),
            AccountMeta::new(attacker_ata, false),
            AccountMeta::new(winner_queue_pda, false),
            AccountMeta::new(mint_pda, false),
            AccountMeta::new_readonly(mint_auth_pda, false),
            AccountMeta::new_readonly(token_program_helper::ID, false),
            AccountMeta::new(global_stats_pda, false),
        ],
    );

    let r = mollusk.process_instruction(
        &ix,
        &[
            (attacker, funded_account(1_000_000_000)),
            (attacker_pda, build_miner_account(&program_id, &attacker)),
            (attacker_ata, create_token_account(&mint_pda, &attacker)),
            (winner_queue_pda, wq),
            (mint_pda, create_mint_account(&mint_auth_pda)),
            (mint_auth_pda, uninit_pda_account()),
            token_program_helper::keyed_account(),
            (global_stats_pda, gs),
        ],
    );

    // Must fail — no WinnerRecord exists for slot u64::MAX
    assert!(
        r.program_result.is_err(),
        "claim(slot=u64::MAX) should fail"
    );
}

#[test]
fn test_claim_on_auto_claimed_record_is_idempotent() {
    // Solo miner mines in slot 1000, then mines again in slot 1001
    // (triggers resolution + auto-claim because resolver == winner).
    // Then calls claim() for slot 1000. Should return Ok (idempotent)
    // without minting additional tokens.
    let program_id = Pubkey::new_unique();
    let mut mollusk = setup_mollusk(&program_id);
    let vanity_seed = b"test";
    let (mint_pda, _) = find_pda(&[vanity_seed.as_ref()], &program_id);
    let (mint_auth_pda, _) = find_pda(&[MINT_AUTHORITY_SEED], &program_id);
    let (global_stats_pda, gs) = build_global_stats(&program_id, 1000);
    let (mining_slot_pda, ms) = build_mining_slot(&program_id, 1000);
    let (winner_queue_pda, wq_acc) = build_winner_queue(&program_id);
    let (burn_tracker_pda, bt) = build_burn_tracker(&program_id);

    // Solo miner mines in slot 1000
    let miner = Pubkey::new_unique();
    let (miner_pda, _) = find_pda(&[MINER_SEED, miner.as_ref()], &program_id);
    let miner_ata = Pubkey::new_unique();

    let state = mine_one_entry(
        &program_id,
        &mollusk,
        &miner,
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

    // Same miner mines in slot 1001 — triggers resolution + auto-claim
    // (resolver == winner because N=1, floor(1/2)=0, solo miner is winner)
    mollusk.warp_to_slot(1001);

    let mine_ix = Instruction::new_with_bytes(
        program_id,
        &build_mine_data(),
        vec![
            AccountMeta::new(miner, true),
            AccountMeta::new(miner_pda, false),
            AccountMeta::new(miner_ata, false),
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

    let r1 = mollusk.process_instruction(
        &mine_ix,
        &[
            (miner, funded_account(10_000_000_000)),
            (miner_pda, build_miner_account(&program_id, &miner)),
            (miner_ata, create_token_account(&mint_pda, &miner)),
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
        r1.program_result.is_ok(),
        "auto-claim mine failed: {:?}",
        r1.program_result
    );

    // Verify auto-claim happened: record should be claimed=1
    let wq_data = get_account(&r1.resulting_accounts, &winner_queue_pda);
    let ring_pos = wq::ring_index(1000, WINNER_QUEUE_SIZE);
    assert_eq!(
        wq::get_rec_claimed(&wq_data.data, ring_pos),
        1,
        "auto-claim should have set claimed=1"
    );

    // Record the ATA balance after auto-claim (should be 100% of current_reward)
    let ata_after_auto = get_account(&r1.resulting_accounts, &miner_ata);
    let balance_after_auto = u64::from_le_bytes(ata_after_auto.data[64..72].try_into().unwrap());
    assert!(balance_after_auto > 0, "auto-claim should have minted tokens");

    // Now call explicit claim() for slot 1000 — should be idempotent no-op
    let claim_ix = Instruction::new_with_bytes(
        program_id,
        &build_claim_data(1000),
        vec![
            AccountMeta::new(miner, true),
            AccountMeta::new(miner_pda, false),
            AccountMeta::new(miner_ata, false),
            AccountMeta::new(winner_queue_pda, false),
            AccountMeta::new(mint_pda, false),
            AccountMeta::new_readonly(mint_auth_pda, false),
            AccountMeta::new_readonly(token_program_helper::ID, false),
            AccountMeta::new(global_stats_pda, false),
        ],
    );

    let r2 = mollusk.process_instruction(
        &claim_ix,
        &[
            (miner, funded_account(1_000_000_000)),
            (miner_pda, get_account(&r1.resulting_accounts, &miner_pda)),
            (miner_ata, get_account(&r1.resulting_accounts, &miner_ata)),
            (
                winner_queue_pda,
                get_account(&r1.resulting_accounts, &winner_queue_pda),
            ),
            (mint_pda, get_account(&r1.resulting_accounts, &mint_pda)),
            (mint_auth_pda, uninit_pda_account()),
            token_program_helper::keyed_account(),
            (
                global_stats_pda,
                get_account(&r1.resulting_accounts, &global_stats_pda),
            ),
        ],
    );
    assert!(
        r2.program_result.is_ok(),
        "claim on auto-claimed record should succeed as idempotent no-op: {:?}",
        r2.program_result
    );

    // Verify no additional tokens minted
    let ata_after_claim = get_account(&r2.resulting_accounts, &miner_ata);
    let balance_after_claim = u64::from_le_bytes(ata_after_claim.data[64..72].try_into().unwrap());
    assert_eq!(
        balance_after_auto, balance_after_claim,
        "idempotent claim on auto-claimed record should not mint additional tokens"
    );
}

#[test]
fn test_batch_claim_different_slots() {
    // Create WinnerQueuePDA with two unclaimed records at different slots.
    // Call claim() for both in the same transaction (two claim instructions).
    // Both should succeed.
    let program_id = Pubkey::new_unique();
    let mut mollusk = setup_mollusk(&program_id);
    let vanity_seed = b"test";
    let (mint_pda, _) = find_pda(&[vanity_seed.as_ref()], &program_id);
    let (mint_auth_pda, _) = find_pda(&[MINT_AUTHORITY_SEED], &program_id);
    let (global_stats_pda, gs) = build_global_stats(&program_id, 1000);
    let (winner_queue_pda, _) = find_pda(&[WINNER_QUEUE_SEED], &program_id);

    // Manually construct a WQ with two unclaimed records at different ring positions
    let winner = Pubkey::new_unique();
    let slot_a = 1000u64;
    let slot_b = 1001u64;
    let winner_reward = INITIAL_REWARD - (INITIAL_REWARD * RESOLVER_SHARE_NUM / RESOLVER_SHARE_DEN);

    let mut wq_data = vec![0u8; WINNER_QUEUE_SIZE_BYTES];
    wq_data[wq::DISCRIMINATOR_OFFSET] = WINNER_QUEUE_DISC;
    wq::set_capacity(&mut wq_data, WINNER_QUEUE_SIZE);
    wq_data[wq::TOTAL_WINS_OFFSET..wq::TOTAL_WINS_OFFSET + 8]
        .copy_from_slice(&2u64.to_le_bytes());

    // Record at slot_a
    let ring_a = wq::ring_index(slot_a, WINNER_QUEUE_SIZE);
    wq::set_rec_slot(&mut wq_data, ring_a, slot_a);
    wq::set_rec_pubkey(&mut wq_data, ring_a, winner.as_ref());
    wq::set_rec_amount(&mut wq_data, ring_a, winner_reward);
    // claimed = 0 (already zeroed)

    // Record at slot_b
    let ring_b = wq::ring_index(slot_b, WINNER_QUEUE_SIZE);
    wq::set_rec_slot(&mut wq_data, ring_b, slot_b);
    wq::set_rec_pubkey(&mut wq_data, ring_b, winner.as_ref());
    wq::set_rec_amount(&mut wq_data, ring_b, winner_reward);
    // claimed = 0 (already zeroed)

    let wq_account = program_account_with_data(&program_id, wq_data);

    let (winner_pda, _) = find_pda(&[MINER_SEED, winner.as_ref()], &program_id);
    let winner_ata = Pubkey::new_unique();

    // First claim: slot_a
    let claim_ix_a = Instruction::new_with_bytes(
        program_id,
        &build_claim_data(slot_a),
        vec![
            AccountMeta::new(winner, true),
            AccountMeta::new(winner_pda, false),
            AccountMeta::new(winner_ata, false),
            AccountMeta::new(winner_queue_pda, false),
            AccountMeta::new(mint_pda, false),
            AccountMeta::new_readonly(mint_auth_pda, false),
            AccountMeta::new_readonly(token_program_helper::ID, false),
            AccountMeta::new(global_stats_pda, false),
        ],
    );

    let r1 = mollusk.process_instruction(
        &claim_ix_a,
        &[
            (winner, funded_account(1_000_000_000)),
            (winner_pda, build_miner_account(&program_id, &winner)),
            (winner_ata, create_token_account(&mint_pda, &winner)),
            (winner_queue_pda, wq_account),
            (mint_pda, create_mint_account(&mint_auth_pda)),
            (mint_auth_pda, uninit_pda_account()),
            token_program_helper::keyed_account(),
            (global_stats_pda, gs),
        ],
    );
    assert!(
        r1.program_result.is_ok(),
        "first claim (slot_a) failed: {:?}",
        r1.program_result
    );

    // Second claim: slot_b (using updated accounts from first claim)
    let claim_ix_b = Instruction::new_with_bytes(
        program_id,
        &build_claim_data(slot_b),
        vec![
            AccountMeta::new(winner, true),
            AccountMeta::new(winner_pda, false),
            AccountMeta::new(winner_ata, false),
            AccountMeta::new(winner_queue_pda, false),
            AccountMeta::new(mint_pda, false),
            AccountMeta::new_readonly(mint_auth_pda, false),
            AccountMeta::new_readonly(token_program_helper::ID, false),
            AccountMeta::new(global_stats_pda, false),
        ],
    );

    let r2 = mollusk.process_instruction(
        &claim_ix_b,
        &[
            (winner, funded_account(1_000_000_000)),
            (winner_pda, get_account(&r1.resulting_accounts, &winner_pda)),
            (winner_ata, get_account(&r1.resulting_accounts, &winner_ata)),
            (
                winner_queue_pda,
                get_account(&r1.resulting_accounts, &winner_queue_pda),
            ),
            (mint_pda, get_account(&r1.resulting_accounts, &mint_pda)),
            (mint_auth_pda, uninit_pda_account()),
            token_program_helper::keyed_account(),
            (
                global_stats_pda,
                get_account(&r1.resulting_accounts, &global_stats_pda),
            ),
        ],
    );
    assert!(
        r2.program_result.is_ok(),
        "second claim (slot_b) failed: {:?}",
        r2.program_result
    );

    // Both records should be claimed
    let wq_final = get_account(&r2.resulting_accounts, &winner_queue_pda);
    assert_eq!(
        wq::get_rec_claimed(&wq_final.data, ring_a),
        1,
        "slot_a record should be claimed"
    );
    assert_eq!(
        wq::get_rec_claimed(&wq_final.data, ring_b),
        1,
        "slot_b record should be claimed"
    );

    // Winner ATA should have 2 x winner_reward
    let ata_final = get_account(&r2.resulting_accounts, &winner_ata);
    let final_balance = u64::from_le_bytes(ata_final.data[64..72].try_into().unwrap());
    assert_eq!(
        final_balance,
        winner_reward * 2,
        "winner should receive rewards for both slots"
    );

    // MinerAccountPDA should show 2 wins
    let miner_final = get_account(&r2.resulting_accounts, &winner_pda);
    let wins = ma::get_wins(&miner_final.data);
    assert_eq!(wins, 2, "winner should have 2 wins recorded");
}
