// ─────────────────────────────────────────────────────────────────────────────
// SEAM Protocol — Security Tests (wrong accounts, multi-mine detection, etc.)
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
fn test_multi_mine_in_sysvar_detected() {
    // Craft an Instructions sysvar with TWO mine() instructions.
    // The program should reject with MultipleSeamInstructions.
    let program_id = Pubkey::new_unique();
    let mollusk = setup_mollusk(&program_id);
    let vanity_seed = b"test";
    let (mint_pda, _) = find_pda(&[vanity_seed.as_ref()], &program_id);
    let (mint_auth_pda, _) = find_pda(&[MINT_AUTHORITY_SEED], &program_id);
    let (global_stats_pda, gs) = build_global_stats(&program_id, 1000);
    let (mining_slot_pda, ms) = build_mining_slot(&program_id, 1000);
    let (winner_queue_pda, wq) = build_winner_queue(&program_id);
    let (burn_tracker_pda, bt) = build_burn_tracker(&program_id);

    let miner = Pubkey::new_unique();
    let (miner_pda, _) = find_pda(&[MINER_SEED, miner.as_ref()], &program_id);
    let miner_ata = Pubkey::new_unique();

    // Build sysvar with 2 mine() instructions
    let mine_data = build_mine_data();
    let num_accounts: u16 = 12;
    let mut sysvar_data = Vec::new();

    // 2 instructions
    sysvar_data.extend_from_slice(&2u16.to_le_bytes());

    // We need to compute offsets. Header = 2 (num_ix) + 2*2 (offsets) = 6 bytes
    // Each instruction: 2 (num_acc) + num_acc*1 (flags) + num_acc*32 (pubkeys) + 32 (program_id) + 2 (data_len) + data_len
    let ix_size =
        2 + (num_accounts as usize) + (num_accounts as usize * 32) + 32 + 2 + mine_data.len();
    let offset_0: u16 = 6; // right after header
    let offset_1: u16 = offset_0 + ix_size as u16;
    sysvar_data.extend_from_slice(&offset_0.to_le_bytes());
    sysvar_data.extend_from_slice(&offset_1.to_le_bytes());

    // Serialize both instructions identically
    for _ in 0..2 {
        sysvar_data.extend_from_slice(&num_accounts.to_le_bytes());
        for i in 0..num_accounts {
            sysvar_data.push(if i == 0 { 0b11 } else { 0b10 });
        }
        for _ in 0..num_accounts {
            sysvar_data.extend_from_slice(&[0u8; 32]);
        }
        sysvar_data.extend_from_slice(program_id.as_ref()); // same program
        sysvar_data.extend_from_slice(&(mine_data.len() as u16).to_le_bytes());
        sysvar_data.extend_from_slice(&mine_data);
    }
    // Current instruction index = 0
    sysvar_data.extend_from_slice(&0u16.to_le_bytes());

    let sysvar_account = Account {
        lamports: 1,
        data: sysvar_data,
        owner: sysvar_owner(),
        executable: false,
        rent_epoch: 0,
    };

    let ix = Instruction::new_with_bytes(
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

    let r = mollusk.process_instruction(
        &ix,
        &[
            (miner, funded_account(10_000_000_000)),
            (miner_pda, build_miner_account(&program_id, &miner)),
            (miner_ata, create_token_account(&mint_pda, &miner)),
            (mining_slot_pda, ms),
            (winner_queue_pda, wq),
            (global_stats_pda, gs),
            (burn_tracker_pda, bt),
            (mint_pda, create_mint_account(&mint_auth_pda)),
            (mint_auth_pda, uninit_pda_account()),
            token_program_helper::keyed_account(),
            system_program_keyed(),
            (sysvar::instructions::id(), sysvar_account),
        ],
    );
    assert!(
        r.program_result.is_err(),
        "two mine() in sysvar should fail (MultipleSeamInstructions)"
    );
}

#[test]
fn test_mine_fast_and_mine_in_same_tx_detected() {
    let program_id = Pubkey::new_unique();
    let mollusk = setup_mollusk(&program_id);
    let slot = 1000u64;

    let (mining_slot_pda, mining_slot_acc) = build_mining_slot(&program_id, slot);
    let miner = Pubkey::new_unique();

    // Build sysvar with 2 instructions: mine_fast (current=0) + mine (ix 1)
    let mut sysvar_data = Vec::new();
    sysvar_data.extend_from_slice(&2u16.to_le_bytes()); // num_instructions = 2

    // Offsets for 2 instructions
    let ix0_offset: u16 = 2 + 4; // num_ix(2) + 2 offsets(4)
    sysvar_data.extend_from_slice(&ix0_offset.to_le_bytes());

    // Instruction 0 (mine_fast): 3 accounts, data = [0x05]
    let ix0_size = 2 + 3 + 3 * 32 + 32 + 2 + 1; // num_acc + flags + pubkeys + pid + data_len + data
    let ix1_offset = ix0_offset + ix0_size as u16;
    sysvar_data.extend_from_slice(&ix1_offset.to_le_bytes());

    // Instruction 0 body
    sysvar_data.extend_from_slice(&3u16.to_le_bytes()); // num_accounts
    sysvar_data.extend_from_slice(&[0b11, 0b10, 0b00]); // flags
    for _ in 0..3 { sysvar_data.extend_from_slice(&[0u8; 32]); } // pubkeys
    sysvar_data.extend_from_slice(program_id.as_ref()); // program_id
    sysvar_data.extend_from_slice(&1u16.to_le_bytes()); // data_len
    sysvar_data.push(MINE_FAST_TAG); // data

    // Instruction 1 body (mine = 0x00, 12 accounts)
    sysvar_data.extend_from_slice(&12u16.to_le_bytes()); // num_accounts
    for _ in 0..12 { sysvar_data.push(0b10); } // flags
    for _ in 0..12 { sysvar_data.extend_from_slice(&[0u8; 32]); } // pubkeys
    sysvar_data.extend_from_slice(program_id.as_ref()); // program_id
    sysvar_data.extend_from_slice(&1u16.to_le_bytes()); // data_len
    sysvar_data.push(MINE_TAG); // data = mine tag

    // Current instruction index = 0 (mine_fast is current)
    sysvar_data.extend_from_slice(&0u16.to_le_bytes());

    let sysvar_acc = Account {
        lamports: 1,
        data: sysvar_data,
        owner: sysvar_owner(),
        executable: false,
        rent_epoch: 0,
    };

    let ix = mine_fast_instruction(&program_id, &miner, &mining_slot_pda);

    let r = mollusk.process_instruction(
        &ix,
        &[
            (miner, funded_account(1_000_000_000)),
            (mining_slot_pda, mining_slot_acc),
            (sysvar::instructions::id(), sysvar_acc),
        ],
    );

    assert!(
        r.program_result.is_err(),
        "mine_fast should detect mine() in same tx and reject"
    );
}

#[test]
fn test_two_mine_fast_in_same_tx_detected() {
    let program_id = Pubkey::new_unique();
    let mollusk = setup_mollusk(&program_id);
    let slot = 1000u64;

    let (mining_slot_pda, mining_slot_acc) = build_mining_slot(&program_id, slot);
    let miner = Pubkey::new_unique();

    // Build sysvar with 2 mine_fast instructions
    let mut sysvar_data = Vec::new();
    sysvar_data.extend_from_slice(&2u16.to_le_bytes());

    let ix0_offset: u16 = 2 + 4;
    sysvar_data.extend_from_slice(&ix0_offset.to_le_bytes());

    let ix0_size = 2 + 3 + 3 * 32 + 32 + 2 + 1;
    let ix1_offset = ix0_offset + ix0_size as u16;
    sysvar_data.extend_from_slice(&ix1_offset.to_le_bytes());

    // Instruction 0 body (mine_fast)
    sysvar_data.extend_from_slice(&3u16.to_le_bytes());
    sysvar_data.extend_from_slice(&[0b11, 0b10, 0b00]);
    for _ in 0..3 { sysvar_data.extend_from_slice(&[0u8; 32]); }
    sysvar_data.extend_from_slice(program_id.as_ref());
    sysvar_data.extend_from_slice(&1u16.to_le_bytes());
    sysvar_data.push(MINE_FAST_TAG);

    // Instruction 1 body (another mine_fast)
    sysvar_data.extend_from_slice(&3u16.to_le_bytes());
    sysvar_data.extend_from_slice(&[0b11, 0b10, 0b00]);
    for _ in 0..3 { sysvar_data.extend_from_slice(&[0u8; 32]); }
    sysvar_data.extend_from_slice(program_id.as_ref());
    sysvar_data.extend_from_slice(&1u16.to_le_bytes());
    sysvar_data.push(MINE_FAST_TAG);

    sysvar_data.extend_from_slice(&0u16.to_le_bytes()); // current = 0

    let sysvar_acc = Account {
        lamports: 1,
        data: sysvar_data,
        owner: sysvar_owner(),
        executable: false,
        rent_epoch: 0,
    };

    let ix = mine_fast_instruction(&program_id, &miner, &mining_slot_pda);

    let r = mollusk.process_instruction(
        &ix,
        &[
            (miner, funded_account(1_000_000_000)),
            (mining_slot_pda, mining_slot_acc),
            (sysvar::instructions::id(), sysvar_acc),
        ],
    );

    assert!(
        r.program_result.is_err(),
        "two mine_fast in same tx should be rejected"
    );
}

#[test]
fn test_mine_wrong_mint_authority_rejected() {
    // Passing a fake mint_authority_pda should fail during MintTo CPI
    // (invoke_signed can't derive a valid signer from wrong account).
    let program_id = Pubkey::new_unique();
    let mollusk = setup_mollusk(&program_id);
    let slot_a = 1000u64;
    let slot_b = 1001u64;

    let (mint_auth_pda, _) = find_pda(&[MINT_AUTHORITY_SEED], &program_id);
    let mint_pda = Pubkey::new_unique();
    let (global_stats_pda, global_stats_acc) = build_global_stats(&program_id, slot_a);
    let (mining_slot_pda, mining_slot_acc) = build_mining_slot(&program_id, slot_a);
    let (winner_queue_pda, winner_queue_acc) = build_winner_queue(&program_id);
    let (burn_tracker_pda, burn_tracker_acc) = build_burn_tracker(&program_id);

    let miner = Pubkey::new_unique();
    let (miner_pda, _) = find_pda(&[MINER_SEED, miner.as_ref()], &program_id);
    let miner_ata = Pubkey::new_unique();

    // First mine at slot_a (creates miner account, records entry)
    let ix1 = Instruction::new_with_bytes(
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
        &ix1,
        &[
            (miner, funded_account(10_000_000_000)),
            (miner_pda, uninit_pda_account()),
            (miner_ata, create_token_account(&mint_pda, &miner)),
            (mining_slot_pda, mining_slot_acc),
            (winner_queue_pda, winner_queue_acc),
            (global_stats_pda, global_stats_acc),
            (burn_tracker_pda, burn_tracker_acc),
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
    assert!(r1.program_result.is_ok(), "first mine failed: {:?}", r1.program_result);

    // Second mine at slot_b with WRONG mint_authority (random pubkey)
    let fake_mint_auth = Pubkey::new_unique();

    // Warp to slot_b to trigger resolution
    let mut mollusk_b = setup_mollusk(&program_id);
    mollusk_b.warp_to_slot(slot_b);

    let ix2 = Instruction::new_with_bytes(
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
            AccountMeta::new_readonly(fake_mint_auth, false), // WRONG
            AccountMeta::new_readonly(token_program_helper::ID, false),
            AccountMeta::new_readonly(system_program_id(), false),
            AccountMeta::new_readonly(sysvar::instructions::id(), false),
        ],
    );

    let r2 = mollusk_b.process_instruction(
        &ix2,
        &[
            (miner, funded_account(10_000_000_000)),
            (miner_pda, get_account(&r1.resulting_accounts, &miner_pda)),
            (miner_ata, get_account(&r1.resulting_accounts, &miner_ata)),
            (mining_slot_pda, get_account(&r1.resulting_accounts, &mining_slot_pda)),
            (winner_queue_pda, get_account(&r1.resulting_accounts, &winner_queue_pda)),
            (global_stats_pda, get_account(&r1.resulting_accounts, &global_stats_pda)),
            (burn_tracker_pda, get_account(&r1.resulting_accounts, &burn_tracker_pda)),
            (mint_pda, get_account(&r1.resulting_accounts, &mint_pda)),
            (fake_mint_auth, uninit_pda_account()), // WRONG authority
            token_program_helper::keyed_account(),
            system_program_keyed(),
            (
                sysvar::instructions::id(),
                instructions_sysvar_account(&program_id, &build_mine_data(), 12),
            ),
        ],
    );
    assert!(
        r2.program_result.is_err(),
        "mine with wrong mint_authority should fail (CPI signer mismatch)"
    );
}

#[test]
fn test_mine_global_stats_where_winner_queue_expected() {
    // Pass GlobalStatsPDA in place of WinnerQueuePDA — disc check should reject
    let program_id = Pubkey::new_unique();
    let mollusk = setup_mollusk(&program_id);
    let slot_a = 1000u64;
    let slot_b = 1001u64;

    let (mint_auth_pda, _) = find_pda(&[MINT_AUTHORITY_SEED], &program_id);
    let mint_pda = Pubkey::new_unique();
    let (global_stats_pda, global_stats_acc) = build_global_stats(&program_id, slot_a);
    let (mining_slot_pda, mining_slot_acc) = build_mining_slot(&program_id, slot_a);
    let (burn_tracker_pda, burn_tracker_acc) = build_burn_tracker(&program_id);

    let miner = Pubkey::new_unique();
    let (miner_pda, _) = find_pda(&[MINER_SEED, miner.as_ref()], &program_id);
    let miner_ata = Pubkey::new_unique();

    // First mine at slot_a
    let (winner_queue_pda, winner_queue_acc) = build_winner_queue(&program_id);
    let ix1 = Instruction::new_with_bytes(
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
        &ix1,
        &[
            (miner, funded_account(10_000_000_000)),
            (miner_pda, uninit_pda_account()),
            (miner_ata, create_token_account(&mint_pda, &miner)),
            (mining_slot_pda, mining_slot_acc),
            (winner_queue_pda, winner_queue_acc),
            (global_stats_pda, global_stats_acc.clone()),
            (burn_tracker_pda, burn_tracker_acc),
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
    assert!(r1.program_result.is_ok(), "first mine failed: {:?}", r1.program_result);

    // Second mine with GlobalStatsPDA passed as WinnerQueuePDA (cross-type confusion)
    let mut mollusk_b = setup_mollusk(&program_id);
    mollusk_b.warp_to_slot(slot_b);

    // Create a second global_stats account with a different address to pass in WQ slot
    let fake_wq = Pubkey::new_unique();

    let ix2 = Instruction::new_with_bytes(
        program_id,
        &build_mine_data(),
        vec![
            AccountMeta::new(miner, true),
            AccountMeta::new(miner_pda, false),
            AccountMeta::new(miner_ata, false),
            AccountMeta::new(mining_slot_pda, false),
            AccountMeta::new(fake_wq, false), // GlobalStats data in WQ position
            AccountMeta::new(global_stats_pda, false),
            AccountMeta::new(burn_tracker_pda, false),
            AccountMeta::new(mint_pda, false),
            AccountMeta::new_readonly(mint_auth_pda, false),
            AccountMeta::new_readonly(token_program_helper::ID, false),
            AccountMeta::new_readonly(system_program_id(), false),
            AccountMeta::new_readonly(sysvar::instructions::id(), false),
        ],
    );

    // Use global_stats data (disc=0x03) where WQ (disc=0x04) is expected
    let r2 = mollusk_b.process_instruction(
        &ix2,
        &[
            (miner, funded_account(10_000_000_000)),
            (miner_pda, get_account(&r1.resulting_accounts, &miner_pda)),
            (miner_ata, get_account(&r1.resulting_accounts, &miner_ata)),
            (mining_slot_pda, get_account(&r1.resulting_accounts, &mining_slot_pda)),
            (fake_wq, program_account_with_data(&program_id, global_stats_acc.data.clone())),
            (global_stats_pda, get_account(&r1.resulting_accounts, &global_stats_pda)),
            (burn_tracker_pda, get_account(&r1.resulting_accounts, &burn_tracker_pda)),
            (mint_pda, get_account(&r1.resulting_accounts, &mint_pda)),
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
        r2.program_result.is_err(),
        "GlobalStats in WinnerQueue position should fail (discriminator mismatch)"
    );
}

#[test]
fn test_claim_wrong_mint_authority_rejected() {
    // After removing create_program_address check, verify invoke_signed catches wrong authority
    let program_id = Pubkey::new_unique();
    let mollusk = setup_mollusk(&program_id);
    let slot = 1000u64;

    let (mint_auth_pda, _) = find_pda(&[MINT_AUTHORITY_SEED], &program_id);
    let mint_pda = Pubkey::new_unique();
    let (global_stats_pda, global_stats_acc) = build_global_stats(&program_id, slot);
    let (winner_queue_pda, _) = find_pda(&[WINNER_QUEUE_SEED], &program_id);

    // Build WQ with a claimable record
    let winner = Pubkey::new_unique();
    let (winner_pda, _) = find_pda(&[MINER_SEED, winner.as_ref()], &program_id);
    let winner_ata = Pubkey::new_unique();

    use seam::state::winner_queue as wq;
    let wq_capacity = WINNER_QUEUE_SIZE;
    let ring_pos = (slot % wq_capacity as u64) as u32;
    let mut wq_data = vec![0u8; WINNER_QUEUE_SIZE_BYTES];
    wq_data[0] = WINNER_QUEUE_DISC;
    wq_data[12..16].copy_from_slice(&wq_capacity.to_le_bytes());
    wq_data[16..24].copy_from_slice(&1u64.to_le_bytes()); // total_wins = 1
    let rec_off = WINNER_QUEUE_HEADER_SIZE + (ring_pos as usize * WINNER_RECORD_SIZE);
    wq_data[rec_off..rec_off + 8].copy_from_slice(&slot.to_le_bytes());
    wq_data[rec_off + 8..rec_off + 40].copy_from_slice(winner.as_ref());
    wq_data[rec_off + 40..rec_off + 48].copy_from_slice(&35_000_000u64.to_le_bytes());
    // claimed = 0 (unclaimed)
    let wq_acc = program_account_with_data(&program_id, wq_data);

    // Build miner account for winner
    use seam::state::miner_account as ma;
    let mut miner_data = vec![0u8; MINER_ACCOUNT_SIZE];
    miner_data[0] = MINER_ACCOUNT_DISC;
    miner_data[1] = 255; // bump
    miner_data[8..40].copy_from_slice(winner.as_ref());
    let miner_acc = program_account_with_data(&program_id, miner_data);

    let fake_mint_auth = Pubkey::new_unique(); // WRONG authority

    let ix = Instruction::new_with_bytes(
        program_id,
        &build_claim_data(slot),
        vec![
            AccountMeta::new(winner, true),
            AccountMeta::new(winner_pda, false),
            AccountMeta::new(winner_ata, false),
            AccountMeta::new(winner_queue_pda, false),
            AccountMeta::new(mint_pda, false),
            AccountMeta::new_readonly(fake_mint_auth, false), // WRONG
            AccountMeta::new_readonly(token_program_helper::ID, false),
            AccountMeta::new(global_stats_pda, false),
        ],
    );

    let r = mollusk.process_instruction(
        &ix,
        &[
            (winner, funded_account(1_000_000_000)),
            (winner_pda, miner_acc),
            (winner_ata, create_token_account(&mint_pda, &winner)),
            (winner_queue_pda, wq_acc),
            (mint_pda, create_mint_account(&mint_auth_pda)),
            (fake_mint_auth, uninit_pda_account()),
            token_program_helper::keyed_account(),
            (global_stats_pda, global_stats_acc),
        ],
    );
    assert!(
        r.program_result.is_err(),
        "claim with wrong mint_authority should fail (invoke_signed signer mismatch)"
    );
}

#[test]
fn test_claim_on_behalf_wrong_mint_authority() {
    // Build a WinnerQueuePDA with an unclaimed record. Call claim_on_behalf
    // with a fake mint_authority. Should fail (invoke_signed can't derive
    // valid signer from wrong account).
    let program_id = Pubkey::new_unique();
    let mollusk = setup_mollusk(&program_id);
    let slot = 1000u64;

    let (mint_auth_pda, _) = find_pda(&[MINT_AUTHORITY_SEED], &program_id);
    let mint_pda = Pubkey::new_unique();
    let (global_stats_pda, global_stats_acc) = build_global_stats(&program_id, slot);
    let (winner_queue_pda, _) = find_pda(&[WINNER_QUEUE_SEED], &program_id);

    // Build WQ with a claimable record
    let winner = Pubkey::new_unique();
    let winner_reward = INITIAL_REWARD - (INITIAL_REWARD * RESOLVER_SHARE_NUM / RESOLVER_SHARE_DEN);

    use seam::state::winner_queue as wq;
    let ring_pos = wq::ring_index(slot, WINNER_QUEUE_SIZE);
    let mut wq_data = vec![0u8; WINNER_QUEUE_SIZE_BYTES];
    wq_data[0] = WINNER_QUEUE_DISC;
    wq::set_capacity(&mut wq_data, WINNER_QUEUE_SIZE);
    wq_data[wq::TOTAL_WINS_OFFSET..wq::TOTAL_WINS_OFFSET + 8]
        .copy_from_slice(&1u64.to_le_bytes());
    wq::set_rec_slot(&mut wq_data, ring_pos, slot);
    wq::set_rec_pubkey(&mut wq_data, ring_pos, winner.as_ref());
    wq::set_rec_amount(&mut wq_data, ring_pos, winner_reward);
    // claimed = 0 (unclaimed)
    let wq_acc = program_account_with_data(&program_id, wq_data);

    let (winner_pda, _) = find_pda(&[MINER_SEED, winner.as_ref()], &program_id);
    let winner_ata = Pubkey::new_unique();
    let bot = Pubkey::new_unique();
    let bot_ata = Pubkey::new_unique();

    let fake_mint_auth = Pubkey::new_unique(); // WRONG authority

    let ix = Instruction::new_with_bytes(
        program_id,
        &build_claim_on_behalf_data(slot),
        vec![
            AccountMeta::new(bot, true),                       // [0] caller (bot)
            AccountMeta::new(winner_pda, false),               // [1] winner_miner_pda
            AccountMeta::new(winner_ata, false),               // [2] winner_ata
            AccountMeta::new(bot_ata, false),                  // [3] caller_ata (bounty)
            AccountMeta::new(winner_queue_pda, false),         // [4]
            AccountMeta::new(mint_pda, false),                 // [5]
            AccountMeta::new_readonly(fake_mint_auth, false),  // [6] WRONG
            AccountMeta::new_readonly(token_program_helper::ID, false), // [7]
            AccountMeta::new(global_stats_pda, false),         // [8]
        ],
    );

    let r = mollusk.process_instruction(
        &ix,
        &[
            (bot, funded_account(1_000_000_000)),
            (winner_pda, build_miner_account(&program_id, &winner)),
            (winner_ata, create_token_account(&mint_pda, &winner)),
            (bot_ata, create_token_account(&mint_pda, &bot)),
            (winner_queue_pda, wq_acc),
            (mint_pda, create_mint_account(&mint_auth_pda)),
            (fake_mint_auth, uninit_pda_account()), // WRONG authority
            token_program_helper::keyed_account(),
            (global_stats_pda, global_stats_acc),
        ],
    );
    assert!(
        r.program_result.is_err(),
        "claim_on_behalf with wrong mint_authority should fail (invoke_signed signer mismatch)"
    );
}
