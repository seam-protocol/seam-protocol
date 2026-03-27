// ─────────────────────────────────────────────────────────────────────────────
// SEAM Protocol — Mine Fast Tests
// ─────────────────────────────────────────────────────────────────────────────

mod helpers;
use helpers::*;

use mollusk_svm_programs_token::token as token_program_helper;
use solana_sdk::{
    account::Account,
    instruction::{AccountMeta, Instruction},
    pubkey::Pubkey,
    sysvar,
};

use seam::constants::*;
use seam::state::mining_slot as ms;

#[test]
fn test_mine_fast_same_slot_writes_entry() {
    let program_id = Pubkey::new_unique();
    let mollusk = setup_mollusk(&program_id);
    let slot = 1000u64;

    let (mining_slot_pda, mining_slot_acc) = build_mining_slot(&program_id, slot);
    let miner = Pubkey::new_unique();

    let ix = mine_fast_instruction(&program_id, &miner, &mining_slot_pda);

    let r = mollusk.process_instruction(
        &ix,
        &[
            (miner, funded_account(1_000_000_000)),
            (mining_slot_pda, mining_slot_acc),
            (
                sysvar::instructions::id(),
                instructions_sysvar_account(&program_id, &build_mine_fast_data(), 3),
            ),
        ],
    );

    assert!(
        r.program_result.is_ok(),
        "mine_fast same slot failed: {:?}",
        r.program_result
    );

    // Verify entry was written
    let ms_data = &get_account(&r.resulting_accounts, &mining_slot_pda).data;
    let entry_count = ms::get_entry_count(ms_data);
    assert_eq!(entry_count, 1, "entry_count should be 1");

    // Verify the pubkey was written at first entry
    assert_eq!(ms::get_entry_pubkey(ms_data, 0), miner.as_ref(), "entry pubkey mismatch");
}

#[test]
fn test_mine_fast_fails_on_slot_change() {
    let program_id = Pubkey::new_unique();
    let mollusk = setup_mollusk(&program_id);

    // MiningSlotPDA has slot 999, but Mollusk is at slot 1000
    let (mining_slot_pda, mining_slot_acc) = build_mining_slot(&program_id, 999);
    let miner = Pubkey::new_unique();

    let ix = mine_fast_instruction(&program_id, &miner, &mining_slot_pda);

    let r = mollusk.process_instruction(
        &ix,
        &[
            (miner, funded_account(1_000_000_000)),
            (mining_slot_pda, mining_slot_acc),
            (
                sysvar::instructions::id(),
                instructions_sysvar_account(&program_id, &build_mine_fast_data(), 3),
            ),
        ],
    );

    assert!(
        r.program_result.is_err(),
        "mine_fast should fail when slot changed"
    );
}

#[test]
fn test_mine_fast_slot_full_rejected() {
    let program_id = Pubkey::new_unique();
    let mollusk = setup_mollusk(&program_id);
    let slot = 1000u64;

    // Build mining slot with entry_count == max_entries (full)
    let (mining_slot_pda, _) = find_pda(&[MINING_SLOT_SEED], &program_id);
    let mut data = vec![0u8; MINING_SLOT_INITIAL_SIZE];
    data[ms::DISCRIMINATOR_OFFSET] = MINING_SLOT_DISC;
    data[ms::SLOT_NUMBER_OFFSET..ms::SLOT_NUMBER_OFFSET + 8].copy_from_slice(&slot.to_le_bytes());
    data[ms::ENTRY_COUNT_OFFSET..ms::ENTRY_COUNT_OFFSET + 4].copy_from_slice(&INITIAL_MAX_ENTRIES.to_le_bytes()); // entry_count = max
    data[ms::MAX_ENTRIES_OFFSET..ms::MAX_ENTRIES_OFFSET + 4].copy_from_slice(&INITIAL_MAX_ENTRIES.to_le_bytes()); // max_entries = same
    let mining_slot_acc = program_account_with_data(&program_id, data);

    let miner = Pubkey::new_unique();
    let ix = mine_fast_instruction(&program_id, &miner, &mining_slot_pda);

    let r = mollusk.process_instruction(
        &ix,
        &[
            (miner, funded_account(1_000_000_000)),
            (mining_slot_pda, mining_slot_acc),
            (
                sysvar::instructions::id(),
                instructions_sysvar_account(&program_id, &build_mine_fast_data(), 3),
            ),
        ],
    );

    assert!(
        r.program_result.is_err(),
        "mine_fast should fail when slot is full"
    );
}

#[test]
fn test_mine_fast_wrong_discriminator_rejected() {
    let program_id = Pubkey::new_unique();
    let mollusk = setup_mollusk(&program_id);
    let slot = 1000u64;

    // Build account with wrong discriminator (GlobalStats disc instead of MiningSlot)
    let (mining_slot_pda, _) = find_pda(&[MINING_SLOT_SEED], &program_id);
    let mut data = vec![0u8; MINING_SLOT_INITIAL_SIZE];
    data[ms::DISCRIMINATOR_OFFSET] = GLOBAL_STATS_DISC; // wrong!
    data[ms::SLOT_NUMBER_OFFSET..ms::SLOT_NUMBER_OFFSET + 8].copy_from_slice(&slot.to_le_bytes());
    data[ms::MAX_ENTRIES_OFFSET..ms::MAX_ENTRIES_OFFSET + 4].copy_from_slice(&INITIAL_MAX_ENTRIES.to_le_bytes());
    let mining_slot_acc = program_account_with_data(&program_id, data);

    let miner = Pubkey::new_unique();
    let ix = mine_fast_instruction(&program_id, &miner, &mining_slot_pda);

    let r = mollusk.process_instruction(
        &ix,
        &[
            (miner, funded_account(1_000_000_000)),
            (mining_slot_pda, mining_slot_acc),
            (
                sysvar::instructions::id(),
                instructions_sysvar_account(&program_id, &build_mine_fast_data(), 3),
            ),
        ],
    );

    assert!(
        r.program_result.is_err(),
        "mine_fast should fail with wrong discriminator"
    );
}

#[test]
fn test_mine_fast_non_program_owned_rejected() {
    let program_id = Pubkey::new_unique();
    let mollusk = setup_mollusk(&program_id);
    let slot = 1000u64;

    // System-owned account (not program-owned)
    let mining_slot_pda = Pubkey::new_unique();
    let mut data = vec![0u8; MINING_SLOT_INITIAL_SIZE];
    data[ms::DISCRIMINATOR_OFFSET] = MINING_SLOT_DISC;
    data[ms::SLOT_NUMBER_OFFSET..ms::SLOT_NUMBER_OFFSET + 8].copy_from_slice(&slot.to_le_bytes());
    data[ms::MAX_ENTRIES_OFFSET..ms::MAX_ENTRIES_OFFSET + 4].copy_from_slice(&INITIAL_MAX_ENTRIES.to_le_bytes());
    let mining_slot_acc = Account {
        lamports: 1_000_000,
        data,
        owner: system_program_id(), // system-owned, NOT program-owned
        executable: false,
        rent_epoch: 0,
    };

    let miner = Pubkey::new_unique();
    let ix = mine_fast_instruction(&program_id, &miner, &mining_slot_pda);

    let r = mollusk.process_instruction(
        &ix,
        &[
            (miner, funded_account(1_000_000_000)),
            (mining_slot_pda, mining_slot_acc),
            (
                sysvar::instructions::id(),
                instructions_sysvar_account(&program_id, &build_mine_fast_data(), 3),
            ),
        ],
    );

    assert!(
        r.program_result.is_err(),
        "mine_fast should fail with non-program-owned account"
    );
}

#[test]
fn test_mine_fast_multiple_entries_increment_counter() {
    let program_id = Pubkey::new_unique();
    let mollusk = setup_mollusk(&program_id);
    let slot = 1000u64;

    let (mining_slot_pda, mining_slot_acc) = build_mining_slot(&program_id, slot);
    let miner1 = Pubkey::new_unique();
    let miner2 = Pubkey::new_unique();

    // First mine_fast
    let ix1 = mine_fast_instruction(&program_id, &miner1, &mining_slot_pda);
    let r1 = mollusk.process_instruction(
        &ix1,
        &[
            (miner1, funded_account(1_000_000_000)),
            (mining_slot_pda, mining_slot_acc),
            (
                sysvar::instructions::id(),
                instructions_sysvar_account(&program_id, &build_mine_fast_data(), 3),
            ),
        ],
    );
    assert!(r1.program_result.is_ok(), "first mine_fast failed: {:?}", r1.program_result);

    // Second mine_fast (different miner, same slot)
    let ix2 = mine_fast_instruction(&program_id, &miner2, &mining_slot_pda);
    let r2 = mollusk.process_instruction(
        &ix2,
        &[
            (miner2, funded_account(1_000_000_000)),
            (mining_slot_pda, get_account(&r1.resulting_accounts, &mining_slot_pda)),
            (
                sysvar::instructions::id(),
                instructions_sysvar_account(&program_id, &build_mine_fast_data(), 3),
            ),
        ],
    );
    assert!(r2.program_result.is_ok(), "second mine_fast failed: {:?}", r2.program_result);

    // Verify 2 entries
    let ms_data = &get_account(&r2.resulting_accounts, &mining_slot_pda).data;
    let entry_count = ms::get_entry_count(ms_data);
    assert_eq!(entry_count, 2, "should have 2 entries");
    assert_eq!(ms::get_entry_pubkey(ms_data, 0), miner1.as_ref(), "first entry pubkey");
    assert_eq!(ms::get_entry_pubkey(ms_data, 1), miner2.as_ref(), "second entry pubkey");
}

#[test]
fn test_mine_fast_not_enough_accounts() {
    let program_id = Pubkey::new_unique();
    let mollusk = setup_mollusk(&program_id);

    let miner = Pubkey::new_unique();
    let dummy = Pubkey::new_unique();

    // Only 2 accounts instead of 3 — Mollusk intercepts before our code runs
    let ix = Instruction::new_with_bytes(
        program_id,
        &build_mine_fast_data(),
        vec![
            AccountMeta::new(miner, true),
            AccountMeta::new(dummy, false),
        ],
    );

    let r = mollusk.process_instruction(
        &ix,
        &[
            (miner, funded_account(1_000_000_000)),
            (dummy, funded_account(1_000_000)),
        ],
    );

    assert!(
        r.program_result.is_err(),
        "mine_fast should fail with < 3 accounts"
    );
}

#[test]
fn test_mine_fast_empty_instruction_data() {
    let program_id = Pubkey::new_unique();
    let mollusk = setup_mollusk(&program_id);
    let slot = 1000u64;

    let (mining_slot_pda, mining_slot_acc) = build_mining_slot(&program_id, slot);
    let miner = Pubkey::new_unique();

    let ix = Instruction::new_with_bytes(
        program_id,
        &[], // empty!
        vec![
            AccountMeta::new(miner, true),
            AccountMeta::new(mining_slot_pda, false),
            AccountMeta::new_readonly(sysvar::instructions::id(), false),
        ],
    );

    let r = mollusk.process_instruction(
        &ix,
        &[
            (miner, funded_account(1_000_000_000)),
            (mining_slot_pda, mining_slot_acc),
            (
                sysvar::instructions::id(),
                instructions_sysvar_account(&program_id, &[], 3),
            ),
        ],
    );

    assert!(
        r.program_result.is_err(),
        "mine_fast should fail with empty instruction data"
    );
}
