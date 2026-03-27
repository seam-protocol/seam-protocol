// ─────────────────────────────────────────────────────────────────────────────
// SEAM Protocol — Expand Buffer Tests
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
use seam::state::mining_slot as ms;

#[test]
fn test_expand_buffer_success() {
    let program_id = Pubkey::new_unique();
    let mollusk = setup_mollusk(&program_id);

    let (mining_slot_pda, mining_slot_acc) = build_mining_slot(&program_id, 1000);
    let payer = Pubkey::new_unique();

    let instruction = Instruction::new_with_bytes(
        program_id,
        &build_expand_buffer_data(),
        vec![
            AccountMeta::new(payer, true),
            AccountMeta::new(mining_slot_pda, false),
            AccountMeta::new_readonly(system_program_id(), false),
        ],
    );

    let result = mollusk.process_instruction(
        &instruction,
        &[
            (payer, funded_account(10_000_000_000)),
            (mining_slot_pda, mining_slot_acc),
            system_program_keyed(),
        ],
    );

    assert!(
        result.program_result.is_ok(),
        "expand_buffer failed: {:?}",
        result.program_result
    );

    let ms = get_account(&result.resulting_accounts, &mining_slot_pda);
    let new_max = ms::get_max_entries(&ms.data);
    assert_eq!(new_max, INITIAL_MAX_ENTRIES + ENTRIES_PER_EXPANSION); // 2320
    assert_eq!(
        ms.data.len(),
        MINING_SLOT_INITIAL_SIZE + MAX_PERMITTED_DATA_INCREASE
    );
}

#[test]
fn test_expand_buffer_twice_cumulative() {
    let program_id = Pubkey::new_unique();
    let mollusk = setup_mollusk(&program_id);
    let (mining_slot_pda, ms) = build_mining_slot(&program_id, 1000);
    let payer = Pubkey::new_unique();

    let ix = Instruction::new_with_bytes(
        program_id,
        &build_expand_buffer_data(),
        vec![
            AccountMeta::new(payer, true),
            AccountMeta::new(mining_slot_pda, false),
            AccountMeta::new_readonly(system_program_id(), false),
        ],
    );

    // First expansion
    let r1 = mollusk.process_instruction(
        &ix,
        &[
            (payer, funded_account(10_000_000_000)),
            (mining_slot_pda, ms),
            system_program_keyed(),
        ],
    );
    assert!(
        r1.program_result.is_ok(),
        "first expand failed: {:?}",
        r1.program_result
    );

    // Second expansion
    let r2 = mollusk.process_instruction(
        &ix,
        &[
            (payer, funded_account(10_000_000_000)),
            (
                mining_slot_pda,
                get_account(&r1.resulting_accounts, &mining_slot_pda),
            ),
            system_program_keyed(),
        ],
    );
    assert!(
        r2.program_result.is_ok(),
        "second expand failed: {:?}",
        r2.program_result
    );

    let ms = get_account(&r2.resulting_accounts, &mining_slot_pda);
    let max_entries = ms::get_max_entries(&ms.data);
    assert_eq!(max_entries, INITIAL_MAX_ENTRIES + 2 * ENTRIES_PER_EXPANSION);
    assert_eq!(max_entries, INITIAL_MAX_ENTRIES + 2 * ENTRIES_PER_EXPANSION);
    assert_eq!(
        ms.data.len(),
        MINING_SLOT_INITIAL_SIZE + 2 * MAX_PERMITTED_DATA_INCREASE
    );
}

#[test]
fn test_expand_buffer_fails_with_entries() {
    let program_id = Pubkey::new_unique();
    let mollusk = setup_mollusk(&program_id);

    // Build mining slot with entry_count > 0
    let (mining_slot_pda, _) = find_pda(&[MINING_SLOT_SEED], &program_id);
    let mut data = vec![0u8; MINING_SLOT_INITIAL_SIZE];
    data[ms::DISCRIMINATOR_OFFSET] = MINING_SLOT_DISC;
    data[ms::SLOT_NUMBER_OFFSET..ms::SLOT_NUMBER_OFFSET + 8].copy_from_slice(&1000u64.to_le_bytes());
    data[ms::ENTRY_COUNT_OFFSET..ms::ENTRY_COUNT_OFFSET + 4].copy_from_slice(&5u32.to_le_bytes()); // entry_count = 5
    data[ms::MAX_ENTRIES_OFFSET..ms::MAX_ENTRIES_OFFSET + 4].copy_from_slice(&INITIAL_MAX_ENTRIES.to_le_bytes());
    let mining_slot_acc = program_account_with_data(&program_id, data);

    let payer = Pubkey::new_unique();

    let instruction = Instruction::new_with_bytes(
        program_id,
        &build_expand_buffer_data(),
        vec![
            AccountMeta::new(payer, true),
            AccountMeta::new(mining_slot_pda, false),
            AccountMeta::new_readonly(system_program_id(), false),
        ],
    );

    let result = mollusk.process_instruction(
        &instruction,
        &[
            (payer, funded_account(10_000_000_000)),
            (mining_slot_pda, mining_slot_acc),
            system_program_keyed(),
        ],
    );

    // Should fail with SlotHasEntries (error 17)
    assert!(
        result.program_result.is_err(),
        "should fail when entries > 0"
    );
}

#[test]
fn test_expand_buffer_rejects_during_resolution() {
    let program_id = Pubkey::new_unique();
    let mollusk = setup_mollusk(&program_id);

    // Build MiningSlotPDA with is_resolving = 1
    let (mining_slot_pda, _) = find_pda(&[MINING_SLOT_SEED], &program_id);
    let mut ms_data = vec![0u8; MINING_SLOT_INITIAL_SIZE];
    ms_data[ms::DISCRIMINATOR_OFFSET] = MINING_SLOT_DISC;
    ms_data[ms::IS_RESOLVING_OFFSET] = 1; // is_resolving = 1
    ms_data[ms::MAX_ENTRIES_OFFSET..ms::MAX_ENTRIES_OFFSET + 4].copy_from_slice(&INITIAL_MAX_ENTRIES.to_le_bytes());
    let ms = program_account_with_data(&program_id, ms_data);

    let payer = Pubkey::new_unique();
    let ix = Instruction::new_with_bytes(
        program_id,
        &build_expand_buffer_data(),
        vec![
            AccountMeta::new(payer, true),
            AccountMeta::new(mining_slot_pda, false),
            AccountMeta::new_readonly(system_program_id(), false),
        ],
    );

    let r = mollusk.process_instruction(
        &ix,
        &[
            (payer, funded_account(10_000_000_000)),
            (mining_slot_pda, ms),
            system_program_keyed(),
        ],
    );
    assert!(
        r.program_result.is_err(),
        "expand_buffer should reject when is_resolving=1"
    );
}

#[test]
fn test_expand_buffer_at_maximum_capacity_rejected() {
    let program_id = Pubkey::new_unique();
    let mollusk = setup_mollusk(&program_id);

    // Build MiningSlotPDA already at max size (10 MiB - just under the limit
    // where one more expansion would exceed it)
    let (mining_slot_pda, _) = find_pda(&[MINING_SLOT_SEED], &program_id);
    let near_max_size = MAX_PERMITTED_DATA_LENGTH - MAX_PERMITTED_DATA_INCREASE + 1;
    // This size + 10240 > MAX_PERMITTED_DATA_LENGTH
    let mut ms_data = vec![0u8; near_max_size];
    ms_data[ms::DISCRIMINATOR_OFFSET] = MINING_SLOT_DISC;
    ms_data[ms::SLOT_NUMBER_OFFSET..ms::SLOT_NUMBER_OFFSET + 8].copy_from_slice(&1000u64.to_le_bytes());
    ms_data[ms::ENTRY_COUNT_OFFSET..ms::ENTRY_COUNT_OFFSET + 4].copy_from_slice(&0u32.to_le_bytes()); // idle
    let max_entries = ((near_max_size - MINING_SLOT_HEADER_SIZE) / ENTRY_SIZE) as u32;
    ms_data[ms::MAX_ENTRIES_OFFSET..ms::MAX_ENTRIES_OFFSET + 4].copy_from_slice(&max_entries.to_le_bytes());
    let ms = program_account_with_data(&program_id, ms_data);

    let payer = Pubkey::new_unique();
    let ix = Instruction::new_with_bytes(
        program_id,
        &build_expand_buffer_data(),
        vec![
            AccountMeta::new(payer, true),
            AccountMeta::new(mining_slot_pda, false),
            AccountMeta::new_readonly(system_program_id(), false),
        ],
    );

    let r = mollusk.process_instruction(
        &ix,
        &[
            (payer, funded_account(100_000_000_000)),
            (mining_slot_pda, ms),
            system_program_keyed(),
        ],
    );
    assert!(
        r.program_result.is_err(),
        "expand at max capacity should fail (AtMaximumCapacity)"
    );
}

#[test]
fn test_expand_buffer_insufficient_sol() {
    let program_id = Pubkey::new_unique();
    let mollusk = setup_mollusk(&program_id);
    let (mining_slot_pda, ms) = build_mining_slot(&program_id, 1000);

    let poor_payer = Pubkey::new_unique();

    let ix = Instruction::new_with_bytes(
        program_id,
        &build_expand_buffer_data(),
        vec![
            AccountMeta::new(poor_payer, true),
            AccountMeta::new(mining_slot_pda, false),
            AccountMeta::new_readonly(system_program_id(), false),
        ],
    );

    // Give the payer only 1 lamport — not enough for rent delta
    let r = mollusk.process_instruction(
        &ix,
        &[
            (poor_payer, funded_account(1)),
            (mining_slot_pda, ms),
            system_program_keyed(),
        ],
    );

    assert!(
        r.program_result.is_err(),
        "expand_buffer with insufficient SOL should fail"
    );
}

#[test]
fn test_expand_then_mine_uses_new_capacity() {
    let program_id = Pubkey::new_unique();
    let mollusk = setup_mollusk(&program_id);
    let vanity_seed = b"test";
    let (mint_pda, _) = find_pda(&[vanity_seed.as_ref()], &program_id);
    let (mint_auth_pda, _) = find_pda(&[MINT_AUTHORITY_SEED], &program_id);
    let (global_stats_pda, gs) = build_global_stats(&program_id, 1000);
    let (winner_queue_pda, wq) = build_winner_queue(&program_id);
    let (burn_tracker_pda, bt) = build_burn_tracker(&program_id);

    // Build MiningSlotPDA at capacity (entry_count = max_entries = 2000)
    let (mining_slot_pda, _) = find_pda(&[MINING_SLOT_SEED], &program_id);
    let mut ms_data = vec![0u8; MINING_SLOT_INITIAL_SIZE];
    ms_data[ms::DISCRIMINATOR_OFFSET] = MINING_SLOT_DISC;
    ms_data[ms::SLOT_NUMBER_OFFSET..ms::SLOT_NUMBER_OFFSET + 8].copy_from_slice(&1000u64.to_le_bytes());
    ms_data[ms::ENTRY_COUNT_OFFSET..ms::ENTRY_COUNT_OFFSET + 4].copy_from_slice(&INITIAL_MAX_ENTRIES.to_le_bytes()); // full
    ms_data[ms::MAX_ENTRIES_OFFSET..ms::MAX_ENTRIES_OFFSET + 4].copy_from_slice(&INITIAL_MAX_ENTRIES.to_le_bytes());
    let ms_full = program_account_with_data(&program_id, ms_data);

    // Mine should fail (SlotFull)
    let miner = Pubkey::new_unique();
    let (miner_pda, _) = find_pda(&[MINER_SEED, miner.as_ref()], &program_id);
    let miner_ata = Pubkey::new_unique();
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

    let r_full = mollusk.process_instruction(
        &mine_ix,
        &[
            (miner, funded_account(10_000_000_000)),
            (miner_pda, build_miner_account(&program_id, &miner)),
            (miner_ata, create_token_account(&mint_pda, &miner)),
            (mining_slot_pda, ms_full.clone()),
            (winner_queue_pda, wq.clone()),
            (global_stats_pda, gs.clone()),
            (burn_tracker_pda, bt.clone()),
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
    assert!(r_full.program_result.is_err(), "mine should fail when full");

    // Now reset entry_count to 0 (simulate resolution cleared it) and expand
    let mut ms_idle = ms_full.clone();
    ms_idle.data[ms::ENTRY_COUNT_OFFSET..ms::ENTRY_COUNT_OFFSET + 4].copy_from_slice(&0u32.to_le_bytes()); // entry_count = 0

    let payer = Pubkey::new_unique();
    let expand_ix = Instruction::new_with_bytes(
        program_id,
        &build_expand_buffer_data(),
        vec![
            AccountMeta::new(payer, true),
            AccountMeta::new(mining_slot_pda, false),
            AccountMeta::new_readonly(system_program_id(), false),
        ],
    );
    let r_expand = mollusk.process_instruction(
        &expand_ix,
        &[
            (payer, funded_account(10_000_000_000)),
            (mining_slot_pda, ms_idle),
            system_program_keyed(),
        ],
    );
    assert!(
        r_expand.program_result.is_ok(),
        "expand should succeed: {:?}",
        r_expand.program_result
    );

    // Now set entry_count back to INITIAL_MAX_ENTRIES (2000) — was full before, but
    // max_entries grew past INITIAL_MAX_ENTRIES. Mine should succeed at index 2000.
    let mut ms_expanded = get_account(&r_expand.resulting_accounts, &mining_slot_pda);
    ms_expanded.data[ms::ENTRY_COUNT_OFFSET..ms::ENTRY_COUNT_OFFSET + 4].copy_from_slice(&INITIAL_MAX_ENTRIES.to_le_bytes()); // 2000 entries

    let r_mine = mollusk.process_instruction(
        &mine_ix,
        &[
            (miner, funded_account(10_000_000_000)),
            (miner_pda, build_miner_account(&program_id, &miner)),
            (miner_ata, create_token_account(&mint_pda, &miner)),
            (mining_slot_pda, ms_expanded),
            (winner_queue_pda, wq),
            (global_stats_pda, gs),
            (burn_tracker_pda, bt),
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
        r_mine.program_result.is_ok(),
        "mine should succeed after expand: {:?}",
        r_mine.program_result
    );

    // entry_count should be 2001 (one more than was previously the max)
    let ms = get_account(&r_mine.resulting_accounts, &mining_slot_pda);
    let count = ms::get_entry_count(&ms.data);
    assert_eq!(
        count,
        INITIAL_MAX_ENTRIES + 1,
        "entry at index 2000 should succeed"
    );
}
