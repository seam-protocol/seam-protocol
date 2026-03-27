// ─────────────────────────────────────────────────────────────────────────────
// SEAM Protocol — Resolve Tests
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
    global_stats as gs,
    winner_queue as wq,
};

#[test]
fn test_standalone_resolve() {
    let program_id = Pubkey::new_unique();
    let mut mollusk = setup_mollusk(&program_id);
    let vanity_seed = b"test";
    let (mint_pda, _) = find_pda(&[vanity_seed.as_ref()], &program_id);
    let (mint_auth_pda, _) = find_pda(&[MINT_AUTHORITY_SEED], &program_id);
    let (global_stats_pda, gs) = build_global_stats(&program_id, 1000);
    let (mining_slot_pda, ms) = build_mining_slot(&program_id, 1000);
    let (winner_queue_pda, wq) = build_winner_queue(&program_id);
    let (burn_tracker_pda, bt) = build_burn_tracker(&program_id);

    // Mine one entry in slot 1000
    let miner = Pubkey::new_unique();
    let state = mine_one_entry(
        &program_id,
        &mollusk,
        &miner,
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

    // Advance to slot 1001 and call standalone resolve() (not mine)
    mollusk.warp_to_slot(1001);
    let resolver = Pubkey::new_unique();
    let resolver_ata = Pubkey::new_unique();

    let ix = Instruction::new_with_bytes(
        program_id,
        &build_resolve_data(),
        vec![
            AccountMeta::new(resolver, true),                             // [0]
            AccountMeta::new(resolver_ata, false),                        // [1]
            AccountMeta::new(mining_slot_pda, false),                     // [2]
            AccountMeta::new(winner_queue_pda, false),                    // [3]
            AccountMeta::new(global_stats_pda, false),                    // [4]
            AccountMeta::new(burn_tracker_pda, false),                    // [5]
            AccountMeta::new(mint_pda, false),                            // [6]
            AccountMeta::new_readonly(mint_auth_pda, false),              // [7]
            AccountMeta::new_readonly(token_program_helper::ID, false),   // [8]
            AccountMeta::new_readonly(sysvar::instructions::id(), false), // [9]
        ],
    );

    let r = mollusk.process_instruction(
        &ix,
        &[
            (resolver, funded_account(10_000_000_000)),
            (resolver_ata, create_token_account(&mint_pda, &resolver)),
            (mining_slot_pda, get_account(&state, &mining_slot_pda)),
            (winner_queue_pda, get_account(&state, &winner_queue_pda)),
            (global_stats_pda, get_account(&state, &global_stats_pda)),
            (burn_tracker_pda, get_account(&state, &burn_tracker_pda)),
            (mint_pda, get_account(&state, &mint_pda)),
            (mint_auth_pda, uninit_pda_account()),
            token_program_helper::keyed_account(),
            (
                sysvar::instructions::id(),
                instructions_sysvar_account(&program_id, &build_resolve_data(), 10),
            ),
        ],
    );

    assert!(
        r.program_result.is_ok(),
        "standalone resolve() failed: {:?}",
        r.program_result
    );

    // Verify resolution happened — resolver got 30% MintTo
    let resolver_token = get_account(&r.resulting_accounts, &resolver_ata);
    let balance = u64::from_le_bytes(resolver_token.data[64..72].try_into().unwrap());
    let expected = INITIAL_REWARD * RESOLVER_SHARE_NUM / RESOLVER_SHARE_DEN;
    assert_eq!(balance, expected, "resolver should get 30%");

    // Verify WinnerRecord written for miner
    let wq_acc = get_account(&r.resulting_accounts, &winner_queue_pda);
    let ring_pos = wq::ring_index(1000, WINNER_QUEUE_SIZE);
    let rec_pk = wq::get_rec_pubkey(&wq_acc.data, ring_pos);
    assert_eq!(rec_pk, miner.as_ref(), "winner should be the miner");
}

#[test]
fn test_resolve_noop_when_current_slot() {
    // resolve() when slot is already current should be a no-op (Ok)
    let program_id = Pubkey::new_unique();
    let mollusk = setup_mollusk(&program_id);
    let vanity_seed = b"test";
    let (mint_pda, _) = find_pda(&[vanity_seed.as_ref()], &program_id);
    let (mint_auth_pda, _) = find_pda(&[MINT_AUTHORITY_SEED], &program_id);
    let (global_stats_pda, gs) = build_global_stats(&program_id, 1000);
    let (mining_slot_pda, ms) = build_mining_slot(&program_id, 1000);
    let (winner_queue_pda, wq) = build_winner_queue(&program_id);
    let (burn_tracker_pda, bt) = build_burn_tracker(&program_id);

    let resolver = Pubkey::new_unique();
    let resolver_ata = Pubkey::new_unique();

    let ix = Instruction::new_with_bytes(
        program_id,
        &build_resolve_data(),
        vec![
            AccountMeta::new(resolver, true),
            AccountMeta::new(resolver_ata, false),
            AccountMeta::new(mining_slot_pda, false),
            AccountMeta::new(winner_queue_pda, false),
            AccountMeta::new(global_stats_pda, false),
            AccountMeta::new(burn_tracker_pda, false),
            AccountMeta::new(mint_pda, false),
            AccountMeta::new_readonly(mint_auth_pda, false),
            AccountMeta::new_readonly(token_program_helper::ID, false),
            AccountMeta::new_readonly(sysvar::instructions::id(), false),
        ],
    );

    // Slot 1000 = mining_slot's slot_number → nothing to resolve → Ok no-op
    let r = mollusk.process_instruction(
        &ix,
        &[
            (resolver, funded_account(1_000_000_000)),
            (resolver_ata, create_token_account(&mint_pda, &resolver)),
            (mining_slot_pda, ms),
            (winner_queue_pda, wq),
            (global_stats_pda, gs),
            (burn_tracker_pda, bt),
            (mint_pda, create_mint_account(&mint_auth_pda)),
            (mint_auth_pda, uninit_pda_account()),
            token_program_helper::keyed_account(),
            (
                sysvar::instructions::id(),
                instructions_sysvar_account(&program_id, &build_resolve_data(), 10),
            ),
        ],
    );

    assert!(
        r.program_result.is_ok(),
        "resolve() no-op should succeed: {:?}",
        r.program_result
    );

    // Verify nothing changed — resolver ATA balance still 0
    let resolver_token = get_account(&r.resulting_accounts, &resolver_ata);
    let balance = u64::from_le_bytes(resolver_token.data[64..72].try_into().unwrap());
    assert_eq!(balance, 0, "no resolution = no reward");
}

#[test]
fn test_empty_slot_burns_full_reward() {
    let program_id = Pubkey::new_unique();
    let mut mollusk = setup_mollusk(&program_id);

    let vanity_seed = b"test";
    let (mint_pda, _) = find_pda(&[vanity_seed.as_ref()], &program_id);
    let (mint_auth_pda, _) = find_pda(&[MINT_AUTHORITY_SEED], &program_id);
    let (global_stats_pda, gs_acc) = build_global_stats(&program_id, 1000);
    // MiningSlotPDA at slot 1000 with 0 entries (empty slot)
    let (mining_slot_pda, ms_acc) = build_mining_slot(&program_id, 1000);
    let (winner_queue_pda, wq_acc) = build_winner_queue(&program_id);
    let (burn_tracker_pda, bt_acc) = build_burn_tracker(&program_id);

    // Advance to slot 1001 — mine() triggers resolution of empty slot 1000
    mollusk.warp_to_slot(1001);
    let miner = Pubkey::new_unique();
    let state = mine_one_entry(
        &program_id,
        &mollusk,
        &miner,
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

    // Verify: full reward burned (not minted)
    let bt_acc = get_account(&state, &burn_tracker_pda);
    let total_burned = bt::get_total_burned(&bt_acc.data);
    assert_eq!(
        total_burned, INITIAL_REWARD,
        "empty slot should burn full reward"
    );

    // Verify: no WinnerRecord written (ring position should be empty)
    let wq_acc = get_account(&state, &winner_queue_pda);
    let ring_pos = wq::ring_index(1000, WINNER_QUEUE_SIZE);
    let rec_amount = wq::get_rec_amount(&wq_acc.data, ring_pos);
    assert_eq!(rec_amount, 0, "no WinnerRecord for empty slot");

    // Verify: total_minted should be 0 (nothing was minted)
    let gs_acc = get_account(&state, &global_stats_pda);
    let total_minted = gs::get_total_minted(&gs_acc.data);
    assert_eq!(total_minted, 0, "empty slot = 0 minted");
}

#[test]
fn test_empty_slot_burn_via_standalone_resolve() {
    // Same as test_empty_slot_burns_full_reward but using resolve() not mine()
    let program_id = Pubkey::new_unique();
    let mut mollusk = setup_mollusk(&program_id);
    let vanity_seed = b"test";
    let (mint_pda, _) = find_pda(&[vanity_seed.as_ref()], &program_id);
    let (mint_auth_pda, _) = find_pda(&[MINT_AUTHORITY_SEED], &program_id);
    let (global_stats_pda, gs) = build_global_stats(&program_id, 1000);
    let (mining_slot_pda, ms) = build_mining_slot(&program_id, 1000); // 0 entries
    let (winner_queue_pda, wq) = build_winner_queue(&program_id);
    let (burn_tracker_pda, bt) = build_burn_tracker(&program_id);

    // Advance to slot 1001 and call standalone resolve()
    mollusk.warp_to_slot(1001);
    let resolver = Pubkey::new_unique();
    let resolver_ata = Pubkey::new_unique();

    let ix = Instruction::new_with_bytes(
        program_id,
        &build_resolve_data(),
        vec![
            AccountMeta::new(resolver, true),
            AccountMeta::new(resolver_ata, false),
            AccountMeta::new(mining_slot_pda, false),
            AccountMeta::new(winner_queue_pda, false),
            AccountMeta::new(global_stats_pda, false),
            AccountMeta::new(burn_tracker_pda, false),
            AccountMeta::new(mint_pda, false),
            AccountMeta::new_readonly(mint_auth_pda, false),
            AccountMeta::new_readonly(token_program_helper::ID, false),
            AccountMeta::new_readonly(sysvar::instructions::id(), false),
        ],
    );

    let r = mollusk.process_instruction(
        &ix,
        &[
            (resolver, funded_account(1_000_000_000)),
            (resolver_ata, create_token_account(&mint_pda, &resolver)),
            (mining_slot_pda, ms),
            (winner_queue_pda, wq),
            (global_stats_pda, gs),
            (burn_tracker_pda, bt),
            (mint_pda, create_mint_account(&mint_auth_pda)),
            (mint_auth_pda, uninit_pda_account()),
            token_program_helper::keyed_account(),
            (
                sysvar::instructions::id(),
                instructions_sysvar_account(&program_id, &build_resolve_data(), 10),
            ),
        ],
    );

    assert!(
        r.program_result.is_ok(),
        "standalone resolve of empty slot failed: {:?}",
        r.program_result
    );

    // Full reward should be burned
    let bt_result = get_account(&r.resulting_accounts, &burn_tracker_pda);
    let total_burned = bt::get_total_burned(&bt_result.data);
    assert_eq!(
        total_burned, INITIAL_REWARD,
        "empty slot should burn full 50M reward"
    );

    // Resolver should get NO reward (nothing to resolve)
    let resolver_token = get_account(&r.resulting_accounts, &resolver_ata);
    let balance = u64::from_le_bytes(resolver_token.data[64..72].try_into().unwrap());
    assert_eq!(balance, 0, "empty slot = no resolver reward");
}

#[test]
fn test_skipped_slots_burn_correctly() {
    let program_id = Pubkey::new_unique();
    let mut mollusk = setup_mollusk(&program_id);
    let vanity_seed = b"test";
    let (mint_pda, _) = find_pda(&[vanity_seed.as_ref()], &program_id);
    let (mint_auth_pda, _) = find_pda(&[MINT_AUTHORITY_SEED], &program_id);
    let (global_stats_pda, gs) = build_global_stats(&program_id, 1000);
    let (mining_slot_pda, ms) = build_mining_slot(&program_id, 1000);
    let (winner_queue_pda, wq) = build_winner_queue(&program_id);
    let (burn_tracker_pda, bt) = build_burn_tracker(&program_id);

    // Mine in slot 1000
    let miner = Pubkey::new_unique();
    let state = mine_one_entry(
        &program_id,
        &mollusk,
        &miner,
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

    // Skip to slot 1005 (4 skipped slots: 1001, 1002, 1003, 1004)
    mollusk.warp_to_slot(1005);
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

    // Verify: 4 skipped slots burned at INITIAL_REWARD each
    let bt_acc = get_account(&state, &burn_tracker_pda);
    let total_burned = bt::get_total_burned(&bt_acc.data);
    assert_eq!(
        total_burned,
        4 * INITIAL_REWARD,
        "4 skipped slots × 50M = 200M burned"
    );
}

#[test]
fn test_era_boundary_halving() {
    let program_id = Pubkey::new_unique();
    let mut mollusk = setup_mollusk(&program_id);
    let vanity_seed = b"test";
    let (mint_pda, _) = find_pda(&[vanity_seed.as_ref()], &program_id);
    let (mint_auth_pda, _) = find_pda(&[MINT_AUTHORITY_SEED], &program_id);

    // Set genesis_slot so era boundary is at slot 1000 + SLOTS_PER_ERA
    // For testability, use a small genesis so the boundary is at a known slot.
    let genesis_slot = 100u64;
    let era_boundary = genesis_slot + SLOTS_PER_ERA; // era 1 starts here
    let slot_before_boundary = era_boundary - 1; // last slot of era 0

    // Initialize state at slot_before_boundary
    mollusk.warp_to_slot(slot_before_boundary);
    let (global_stats_pda, gs) =
        build_global_stats_near_era_end(&program_id, genesis_slot, slot_before_boundary);
    let (mining_slot_pda, ms) = build_mining_slot(&program_id, slot_before_boundary);
    let (winner_queue_pda, wq) = build_winner_queue(&program_id);
    let (burn_tracker_pda, bt) = build_burn_tracker(&program_id);

    // Mine in slot_before_boundary (era 0, reward = 50M)
    let miner = Pubkey::new_unique();
    let state = mine_one_entry(
        &program_id,
        &mollusk,
        &miner,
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

    // Advance past era boundary — resolve should trigger halving
    mollusk.warp_to_slot(era_boundary + 1);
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

    // Verify era advanced to 1 and reward halved to 25M
    let gs_acc = get_account(&state, &global_stats_pda);
    let new_era = gs::get_current_era(&gs_acc.data);
    let new_reward = gs::get_current_reward(&gs_acc.data);
    assert_eq!(new_era, 1, "era should advance to 1");
    assert_eq!(new_reward, INITIAL_REWARD / 2, "reward should halve to 25M");

    // The resolved slot (era 0) used the era 0 reward (50M)
    let wq_acc = get_account(&state, &winner_queue_pda);
    let ring_pos = wq::ring_index(slot_before_boundary, WINNER_QUEUE_SIZE);
    let winner_reward = wq::get_rec_amount(&wq_acc.data, ring_pos);
    let expected_winner =
        INITIAL_REWARD - (INITIAL_REWARD * RESOLVER_SHARE_NUM / RESOLVER_SHARE_DEN);
    assert_eq!(
        winner_reward, expected_winner,
        "winner should get 70% of era 0 reward"
    );

    // Skipped slot (era_boundary) should be burned at the halved rate
    let bt_acc = get_account(&state, &burn_tracker_pda);
    let total_burned = bt::get_total_burned(&bt_acc.data);
    // 1 skipped slot at era 1 rate (25M)
    assert_eq!(
        total_burned,
        INITIAL_REWARD / 2,
        "skipped slot burned at halved rate"
    );
}

#[test]
fn test_empty_slot_with_skipped_slots_burn() {
    // Setup: last_resolved_slot=997, MiningSlotPDA.slot_number=1000
    // with entry_count=0. Mine at slot 1001. This means:
    // - Slots 998, 999 were skipped (2 x current_reward burned)
    // - Slot 1000 was empty (1 x current_reward burned)
    // - Total burn should be 3 x current_reward
    let program_id = Pubkey::new_unique();
    let mut mollusk = setup_mollusk(&program_id);
    let vanity_seed = b"test";
    let (mint_pda, _) = find_pda(&[vanity_seed.as_ref()], &program_id);
    let (mint_auth_pda, _) = find_pda(&[MINT_AUTHORITY_SEED], &program_id);

    // Build custom GlobalStatsPDA where last_resolved_slot=997 but genesis_slot=997
    let genesis_slot = 997u64;
    let (global_stats_pda, _) = find_pda(&[GLOBAL_STATS_SEED], &program_id);
    let (_, mint_auth_bump) = find_pda(&[MINT_AUTHORITY_SEED], &program_id);
    let mut gs_data = vec![0u8; GLOBAL_STATS_SIZE];
    gs_data[gs::DISCRIMINATOR_OFFSET] = GLOBAL_STATS_DISC;
    gs_data[gs::CURRENT_ERA_OFFSET] = 0;
    gs_data[gs::MINT_AUTHORITY_BUMP_OFFSET] = mint_auth_bump;
    gs_data[gs::TOTAL_MINTED_OFFSET..gs::TOTAL_MINTED_OFFSET + 8]
        .copy_from_slice(&0u64.to_le_bytes());
    // last_resolved_slot = 997
    gs_data[gs::LAST_RESOLVED_SLOT_OFFSET..gs::LAST_RESOLVED_SLOT_OFFSET + 8]
        .copy_from_slice(&997u64.to_le_bytes());
    gs_data[gs::CURRENT_ERA_START_OFFSET..gs::CURRENT_ERA_START_OFFSET + 8]
        .copy_from_slice(&genesis_slot.to_le_bytes());
    gs_data[gs::CURRENT_REWARD_OFFSET..gs::CURRENT_REWARD_OFFSET + 8]
        .copy_from_slice(&INITIAL_REWARD.to_le_bytes());
    gs_data[gs::GENESIS_SLOT_OFFSET..gs::GENESIS_SLOT_OFFSET + 8]
        .copy_from_slice(&genesis_slot.to_le_bytes());
    let gs_acc = program_account_with_data(&program_id, gs_data);

    // Build MiningSlotPDA at slot 1000 with 0 entries (empty slot)
    let (mining_slot_pda, ms_acc) = build_mining_slot(&program_id, 1000);
    let (winner_queue_pda, wq_acc) = build_winner_queue(&program_id);
    let (burn_tracker_pda, bt_acc) = build_burn_tracker(&program_id);

    // Mine at slot 1001 — triggers resolution of empty slot 1000
    // and accounts for skipped slots 998, 999
    mollusk.warp_to_slot(1001);
    let miner = Pubkey::new_unique();
    let state = mine_one_entry(
        &program_id,
        &mollusk,
        &miner,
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

    // Verify total burn:
    // - Slot 998 skipped: 1 x INITIAL_REWARD
    // - Slot 999 skipped: 1 x INITIAL_REWARD
    // - Slot 1000 empty: 1 x INITIAL_REWARD
    // Total: 3 x INITIAL_REWARD
    let bt_result = get_account(&state, &burn_tracker_pda);
    let total_burned = bt::get_total_burned(&bt_result.data);
    assert_eq!(
        total_burned,
        3 * INITIAL_REWARD,
        "2 skipped slots + 1 empty slot = 3 x INITIAL_REWARD burned"
    );

    // Verify no WinnerRecord written (empty slot)
    let wq_result = get_account(&state, &winner_queue_pda);
    let ring_pos = wq::ring_index(1000, WINNER_QUEUE_SIZE);
    let rec_amount = wq::get_rec_amount(&wq_result.data, ring_pos);
    assert_eq!(rec_amount, 0, "no WinnerRecord for empty slot");

    // Verify nothing was minted
    let gs_result = get_account(&state, &global_stats_pda);
    let total_minted = gs::get_total_minted(&gs_result.data);
    assert_eq!(total_minted, 0, "no tokens minted for empty + skipped slots");
}
