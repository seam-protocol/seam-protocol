// ─────────────────────────────────────────────────────────────────────────────
// SEAM Protocol — Expand Winner Queue Tests
// ─────────────────────────────────────────────────────────────────────────────

mod helpers;
use helpers::*;

use solana_sdk::{
    account::Account,
    instruction::{AccountMeta, Instruction},
    pubkey::Pubkey,
};

use seam::constants::*;
use seam::state::winner_queue as wq;

#[test]
fn test_expand_winner_queue_success() {
    let program_id = Pubkey::new_unique();
    let mollusk = setup_mollusk(&program_id);

    let (winner_queue_pda, wq_acc) = build_winner_queue(&program_id);
    let payer = Pubkey::new_unique();

    let ix = Instruction::new_with_bytes(
        program_id,
        &build_expand_winner_queue_data(),
        vec![
            AccountMeta::new(payer, true),
            AccountMeta::new(winner_queue_pda, false),
            AccountMeta::new_readonly(system_program_id(), false),
        ],
    );

    let r = mollusk.process_instruction(
        &ix,
        &[
            (payer, funded_account(100_000_000_000)),
            (winner_queue_pda, wq_acc),
            system_program_keyed(),
        ],
    );
    assert!(
        r.program_result.is_ok(),
        "expand_winner_queue failed: {:?}",
        r.program_result,
    );

    // Verify the capacity was increased
    let wq_account = get_account(&r.resulting_accounts, &winner_queue_pda);
    let new_capacity = wq::get_capacity(&wq_account.data);
    assert!(
        new_capacity > WINNER_QUEUE_SIZE,
        "capacity should have increased from {} but got {}",
        WINNER_QUEUE_SIZE,
        new_capacity,
    );

    // Verify the new data size: initial + MAX_PERMITTED_DATA_INCREASE
    let expected_size = WINNER_QUEUE_SIZE_BYTES + MAX_PERMITTED_DATA_INCREASE;
    assert_eq!(
        wq_account.data.len(),
        expected_size,
        "data length should be initial + expansion"
    );

    // Verify capacity reflects complete records that fit
    let expected_capacity = ((expected_size - WINNER_QUEUE_HEADER_SIZE) / WINNER_RECORD_SIZE) as u32;
    assert_eq!(
        new_capacity,
        expected_capacity,
        "capacity should reflect complete records"
    );
}

#[test]
fn test_expand_winner_queue_at_ceiling_rejected() {
    let program_id = Pubkey::new_unique();
    let mollusk = setup_mollusk(&program_id);

    // Build a WinnerQueuePDA already at max capacity
    let (winner_queue_pda, _) = find_pda(&[WINNER_QUEUE_SEED], &program_id);
    let max_size = WINNER_QUEUE_HEADER_SIZE + WINNER_QUEUE_MAX_CAPACITY as usize * WINNER_RECORD_SIZE;
    let mut wq_data = vec![0u8; max_size];
    wq_data[wq::DISCRIMINATOR_OFFSET] = WINNER_QUEUE_DISC;
    wq::set_capacity(&mut wq_data, WINNER_QUEUE_MAX_CAPACITY);
    let wq_acc = program_account_with_data(&program_id, wq_data);

    let payer = Pubkey::new_unique();
    let ix = Instruction::new_with_bytes(
        program_id,
        &build_expand_winner_queue_data(),
        vec![
            AccountMeta::new(payer, true),
            AccountMeta::new(winner_queue_pda, false),
            AccountMeta::new_readonly(system_program_id(), false),
        ],
    );

    let r = mollusk.process_instruction(
        &ix,
        &[
            (payer, funded_account(100_000_000_000)),
            (winner_queue_pda, wq_acc),
            system_program_keyed(),
        ],
    );
    assert!(
        r.program_result.is_err(),
        "expand_winner_queue at max capacity should fail (AtMaximumCapacity)"
    );
}

#[test]
fn test_expand_winner_queue_twice_cumulative() {
    let program_id = Pubkey::new_unique();
    let mollusk = setup_mollusk(&program_id);

    let (winner_queue_pda, wq_acc) = build_winner_queue(&program_id);
    let payer = Pubkey::new_unique();

    let ix = Instruction::new_with_bytes(
        program_id,
        &build_expand_winner_queue_data(),
        vec![
            AccountMeta::new(payer, true),
            AccountMeta::new(winner_queue_pda, false),
            AccountMeta::new_readonly(system_program_id(), false),
        ],
    );

    // First expansion
    let r1 = mollusk.process_instruction(
        &ix,
        &[
            (payer, funded_account(100_000_000_000)),
            (winner_queue_pda, wq_acc),
            system_program_keyed(),
        ],
    );
    assert!(r1.program_result.is_ok(), "first expand failed: {:?}", r1.program_result);
    let cap1 = wq::get_capacity(&get_account(&r1.resulting_accounts, &winner_queue_pda).data);

    // Second expansion
    let r2 = mollusk.process_instruction(
        &ix,
        &[
            (payer, funded_account(100_000_000_000)),
            (winner_queue_pda, get_account(&r1.resulting_accounts, &winner_queue_pda)),
            system_program_keyed(),
        ],
    );
    assert!(r2.program_result.is_ok(), "second expand failed: {:?}", r2.program_result);
    let cap2 = wq::get_capacity(&get_account(&r2.resulting_accounts, &winner_queue_pda).data);

    assert!(cap2 > cap1, "capacity should increase: {} -> {}", cap1, cap2);
    // Verify capacity matches actual data size (complete records only)
    let wq_data = &get_account(&r2.resulting_accounts, &winner_queue_pda).data;
    let expected_cap = ((wq_data.len() - WINNER_QUEUE_HEADER_SIZE) / WINNER_RECORD_SIZE) as u32;
    assert_eq!(cap2, expected_cap, "capacity must match data-derived value");
}

#[test]
fn test_expand_winner_queue_wrong_discriminator_rejected() {
    let program_id = Pubkey::new_unique();
    let mollusk = setup_mollusk(&program_id);

    // Build account with wrong discriminator
    let (winner_queue_pda, _) = find_pda(&[WINNER_QUEUE_SEED], &program_id);
    let mut data = vec![0u8; WINNER_QUEUE_SIZE_BYTES];
    data[0] = MINING_SLOT_DISC; // wrong disc!
    let wq_acc = program_account_with_data(&program_id, data);

    let payer = Pubkey::new_unique();
    let ix = Instruction::new_with_bytes(
        program_id,
        &build_expand_winner_queue_data(),
        vec![
            AccountMeta::new(payer, true),
            AccountMeta::new(winner_queue_pda, false),
            AccountMeta::new_readonly(system_program_id(), false),
        ],
    );

    let r = mollusk.process_instruction(
        &ix,
        &[
            (payer, funded_account(100_000_000_000)),
            (winner_queue_pda, wq_acc),
            system_program_keyed(),
        ],
    );
    assert!(r.program_result.is_err(), "wrong discriminator should be rejected");
}

#[test]
fn test_expand_winner_queue_non_program_owned_rejected() {
    let program_id = Pubkey::new_unique();
    let mollusk = setup_mollusk(&program_id);

    // System-owned account (not program-owned)
    let winner_queue_pda = Pubkey::new_unique();
    let mut data = vec![0u8; WINNER_QUEUE_SIZE_BYTES];
    data[0] = WINNER_QUEUE_DISC;
    let wq_acc = Account {
        lamports: 10_000_000,
        data,
        owner: system_program_id(),
        executable: false,
        rent_epoch: 0,
    };

    let payer = Pubkey::new_unique();
    let ix = Instruction::new_with_bytes(
        program_id,
        &build_expand_winner_queue_data(),
        vec![
            AccountMeta::new(payer, true),
            AccountMeta::new(winner_queue_pda, false),
            AccountMeta::new_readonly(system_program_id(), false),
        ],
    );

    let r = mollusk.process_instruction(
        &ix,
        &[
            (payer, funded_account(100_000_000_000)),
            (winner_queue_pda, wq_acc),
            system_program_keyed(),
        ],
    );
    assert!(r.program_result.is_err(), "non-program-owned should be rejected");
}

#[test]
fn test_expand_winner_queue_insufficient_sol() {
    let program_id = Pubkey::new_unique();
    let mollusk = setup_mollusk(&program_id);

    let (winner_queue_pda, wq_acc) = build_winner_queue(&program_id);
    let payer = Pubkey::new_unique();

    let ix = Instruction::new_with_bytes(
        program_id,
        &build_expand_winner_queue_data(),
        vec![
            AccountMeta::new(payer, true),
            AccountMeta::new(winner_queue_pda, false),
            AccountMeta::new_readonly(system_program_id(), false),
        ],
    );

    // Payer has almost no SOL
    let r = mollusk.process_instruction(
        &ix,
        &[
            (payer, funded_account(100)), // not enough for rent delta
            (winner_queue_pda, wq_acc),
            system_program_keyed(),
        ],
    );
    assert!(r.program_result.is_err(), "insufficient SOL should fail");
}

#[test]
fn test_expand_winner_queue_capacity_in_header_matches_data_size() {
    let program_id = Pubkey::new_unique();
    let mollusk = setup_mollusk(&program_id);

    let (winner_queue_pda, wq_acc) = build_winner_queue(&program_id);
    let payer = Pubkey::new_unique();

    let ix = Instruction::new_with_bytes(
        program_id,
        &build_expand_winner_queue_data(),
        vec![
            AccountMeta::new(payer, true),
            AccountMeta::new(winner_queue_pda, false),
            AccountMeta::new_readonly(system_program_id(), false),
        ],
    );

    let r = mollusk.process_instruction(
        &ix,
        &[
            (payer, funded_account(100_000_000_000)),
            (winner_queue_pda, wq_acc),
            system_program_keyed(),
        ],
    );
    assert!(r.program_result.is_ok(), "expand failed: {:?}", r.program_result);

    let wq_data = &get_account(&r.resulting_accounts, &winner_queue_pda).data;
    let stored_capacity = wq::get_capacity(wq_data);
    let computed_capacity = ((wq_data.len() - WINNER_QUEUE_HEADER_SIZE) / WINNER_RECORD_SIZE) as u32;
    assert_eq!(
        stored_capacity, computed_capacity,
        "header capacity ({}) must match data-derived capacity ({})",
        stored_capacity, computed_capacity
    );
}
