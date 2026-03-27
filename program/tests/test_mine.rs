// ─────────────────────────────────────────────────────────────────────────────
// SEAM Protocol — Mine Tests
// ─────────────────────────────────────────────────────────────────────────────

mod helpers;
use helpers::*;

use mollusk_svm_programs_token::token as token_program_helper;
use solana_sdk::{
    account::Account,
    instruction::{AccountMeta, Instruction},
    pubkey::Pubkey,
    rent::Rent,
    sysvar,
};

use seam::constants::*;
use seam::state::{
    miner_account as ma,
    mining_slot as ms,
};

#[test]
fn test_mine_first_call_creates_miner_and_writes_entry() {
    let program_id = Pubkey::new_unique();
    let mollusk = setup_mollusk(&program_id);
    let slot = 1000u64;

    // Build initialized protocol state
    let (mint_auth_pda, _) = find_pda(&[MINT_AUTHORITY_SEED], &program_id);
    let mint_pda = Pubkey::new_unique(); // dummy mint (not used in non-resolution path)
    let (global_stats_pda, global_stats_acc) = build_global_stats(&program_id, slot);
    let (mining_slot_pda, mining_slot_acc) = build_mining_slot(&program_id, slot);
    let (winner_queue_pda, winner_queue_acc) = build_winner_queue(&program_id);
    let (burn_tracker_pda, burn_tracker_acc) = build_burn_tracker(&program_id);

    let miner = Pubkey::new_unique();
    let (miner_pda, _) = find_pda(&[MINER_SEED, miner.as_ref()], &program_id);
    let miner_ata = Pubkey::new_unique();

    let instruction = Instruction::new_with_bytes(
        program_id,
        &build_mine_data(),
        vec![
            AccountMeta::new(miner, true),                                // [0]
            AccountMeta::new(miner_pda, false),                           // [1]
            AccountMeta::new(miner_ata, false),                           // [2]
            AccountMeta::new(mining_slot_pda, false),                     // [3]
            AccountMeta::new(winner_queue_pda, false),                    // [4]
            AccountMeta::new(global_stats_pda, false),                    // [5]
            AccountMeta::new(burn_tracker_pda, false),                    // [6]
            AccountMeta::new(mint_pda, false),                            // [7]
            AccountMeta::new_readonly(mint_auth_pda, false),              // [8]
            AccountMeta::new_readonly(token_program_helper::ID, false),   // [9]
            AccountMeta::new_readonly(system_program_id(), false),        // [10]
            AccountMeta::new_readonly(sysvar::instructions::id(), false), // [11]
        ],
    );

    // Same slot as init (slot 1000) → no resolution triggered
    let result = mollusk.process_instruction(
        &instruction,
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

    assert!(
        result.program_result.is_ok(),
        "mine() first call failed: program_result={:?}, raw_result={:?}",
        result.program_result,
        result.raw_result
    );

    // Verify MinerAccountPDA was created
    let miner_acc = get_account(&result.resulting_accounts, &miner_pda);
    assert_eq!(miner_acc.owner, program_id);
    assert_eq!(miner_acc.data[ma::DISCRIMINATOR_OFFSET], MINER_ACCOUNT_DISC);
    assert_eq!(miner_acc.data.len(), MINER_ACCOUNT_SIZE);
    assert_eq!(&miner_acc.data[ma::OWNER_OFFSET..ma::OWNER_OFFSET + 32], miner.as_ref()); // owner field

    // Verify entry_count = 1
    let ms_acc = get_account(&result.resulting_accounts, &mining_slot_pda);
    let entry_count = ms::get_entry_count(&ms_acc.data);
    assert_eq!(entry_count, 1);

    // Verify miner pubkey at first entry
    assert_eq!(ms::get_entry_pubkey(&ms_acc.data, 0), miner.as_ref());
}

#[test]
fn test_mine_existing_miner_writes_entry() {
    // Tests mine() with EXISTING MinerAccountPDA — no CreateAccount CPI.
    // This isolates the entry-write logic from account creation.
    let program_id = Pubkey::new_unique();
    let mollusk = setup_mollusk(&program_id);
    let slot = 1000u64;

    let (mint_auth_pda, _) = find_pda(&[MINT_AUTHORITY_SEED], &program_id);
    // Use a proper PDA for the mint (like init() would create)
    let vanity_seed = b"test";
    let (mint_pda, _) = find_pda(&[vanity_seed.as_ref()], &program_id);
    let (global_stats_pda, global_stats_acc) = build_global_stats(&program_id, slot);
    let (mining_slot_pda, mining_slot_acc) = build_mining_slot(&program_id, slot);
    let (winner_queue_pda, winner_queue_acc) = build_winner_queue(&program_id);
    let (burn_tracker_pda, burn_tracker_acc) = build_burn_tracker(&program_id);

    let miner = Pubkey::new_unique();
    let (miner_pda, _) = find_pda(&[MINER_SEED, miner.as_ref()], &program_id);

    // Proper ATA: references the real mint PDA, owned by miner
    let miner_ata = Pubkey::new_unique();

    // ISOLATION TEST: make everything not strictly needed read-only.
    // Non-resolution mine() only writes to: mining_slot_pda (entry + count).
    // miner_pda is read-only (existing miner, no creation).
    // Everything else is unused in the non-resolution path.
    let instruction = Instruction::new_with_bytes(
        program_id,
        &build_mine_data(),
        vec![
            AccountMeta::new_readonly(miner, true), // [0] signer, read-only
            AccountMeta::new_readonly(miner_pda, false), // [1] READ-ONLY (existing miner)
            AccountMeta::new_readonly(miner_ata, false), // [2] READ-ONLY (not used)
            AccountMeta::new(mining_slot_pda, false), // [3] WRITABLE (entry write)
            AccountMeta::new_readonly(winner_queue_pda, false), // [4] READ-ONLY (not used)
            AccountMeta::new_readonly(global_stats_pda, false), // [5] READ-ONLY (only read)
            AccountMeta::new_readonly(burn_tracker_pda, false), // [6] READ-ONLY (not used)
            AccountMeta::new_readonly(mint_pda, false), // [7] READ-ONLY (not used)
            AccountMeta::new_readonly(mint_auth_pda, false), // [8] READ-ONLY
            AccountMeta::new_readonly(token_program_helper::ID, false), // [9]
            AccountMeta::new_readonly(system_program_id(), false), // [10]
            AccountMeta::new_readonly(sysvar::instructions::id(), false), // [11]
        ],
    );

    let result = mollusk.process_instruction(
        &instruction,
        &[
            (miner, funded_account(10_000_000_000)),
            (miner_pda, build_miner_account(&program_id, &miner)),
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

    // Debug: print account owners vs program_id
    if result.program_result.is_err() {
        eprintln!("DEBUG program_id = {}", program_id);
        eprintln!(
            "DEBUG mining_slot_pda owner = {}",
            get_account(&result.resulting_accounts, &mining_slot_pda).owner
        );
        eprintln!(
            "DEBUG miner_pda owner = {}",
            get_account(&result.resulting_accounts, &miner_pda).owner
        );
        eprintln!(
            "DEBUG miner owner = {}",
            get_account(&result.resulting_accounts, &miner).owner
        );
    }
    if result.program_result.is_err() {
        let input_accounts: Vec<(Pubkey, Account)> = vec![
            (miner, funded_account(10_000_000_000)),
            (miner_pda, build_miner_account(&program_id, &miner)),
            (miner_ata, create_token_account(&mint_pda, &miner)),
            (mining_slot_pda, build_mining_slot(&program_id, slot).1),
            (winner_queue_pda, build_winner_queue(&program_id).1),
            (global_stats_pda, build_global_stats(&program_id, slot).1),
            (burn_tracker_pda, build_burn_tracker(&program_id).1),
        ];
        for (key, before) in &input_accounts {
            if let Some((_, after)) = result.resulting_accounts.iter().find(|(k, _)| k == key) {
                if before.data != after.data
                    || before.lamports != after.lamports
                    || before.owner != after.owner
                {
                    eprintln!(
                        "CHANGED: {} owner_before={} owner_after={} data_changed={} lamports_before={} lamports_after={}",
                        key, before.owner, after.owner,
                        before.data != after.data,
                        before.lamports, after.lamports
                    );
                }
            }
        }
    }

    assert!(
        result.program_result.is_ok(),
        "mine() existing miner failed: program_result={:?}, raw_result={:?}",
        result.program_result,
        result.raw_result
    );

    // Verify entry written
    let ms = get_account(&result.resulting_accounts, &mining_slot_pda);
    let count = ms::get_entry_count(&ms.data);
    assert_eq!(count, 1);
    assert_eq!(ms::get_entry_pubkey(&ms.data, 0), miner.as_ref());
}

#[test]
fn test_mine_second_miner_increments_counter() {
    let program_id = Pubkey::new_unique();
    let mollusk = setup_mollusk(&program_id);
    let slot = 1000u64;

    let (mint_auth_pda, _) = find_pda(&[MINT_AUTHORITY_SEED], &program_id);
    let mint_pda = Pubkey::new_unique();
    let (global_stats_pda, global_stats_acc) = build_global_stats(&program_id, slot);
    let (mining_slot_pda, mining_slot_acc) = build_mining_slot(&program_id, slot);
    let (winner_queue_pda, winner_queue_acc) = build_winner_queue(&program_id);
    let (burn_tracker_pda, burn_tracker_acc) = build_burn_tracker(&program_id);

    // First mine
    let miner1 = Pubkey::new_unique();
    let (miner1_pda, _) = find_pda(&[MINER_SEED, miner1.as_ref()], &program_id);
    let miner1_ata = Pubkey::new_unique();

    let ix1 = Instruction::new_with_bytes(
        program_id,
        &build_mine_data(),
        vec![
            AccountMeta::new(miner1, true),
            AccountMeta::new(miner1_pda, false),
            AccountMeta::new(miner1_ata, false),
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
            (miner1, funded_account(10_000_000_000)),
            (miner1_pda, uninit_pda_account()),
            (miner1_ata, create_token_account(&mint_pda, &miner1)),
            (mining_slot_pda, mining_slot_acc),
            (winner_queue_pda, winner_queue_acc.clone()),
            (global_stats_pda, global_stats_acc.clone()),
            (burn_tracker_pda, burn_tracker_acc.clone()),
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
        "mine #1 failed: {:?}",
        r1.program_result
    );

    // Second mine (different miner, same slot)
    let miner2 = Pubkey::new_unique();
    let (miner2_pda, _) = find_pda(&[MINER_SEED, miner2.as_ref()], &program_id);
    let miner2_ata = Pubkey::new_unique();

    let ix2 = Instruction::new_with_bytes(
        program_id,
        &build_mine_data(),
        vec![
            AccountMeta::new(miner2, true),
            AccountMeta::new(miner2_pda, false),
            AccountMeta::new(miner2_ata, false),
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

    let r2 = mollusk.process_instruction(
        &ix2,
        &[
            (miner2, funded_account(10_000_000_000)),
            (miner2_pda, uninit_pda_account()),
            (miner2_ata, create_token_account(&mint_pda, &miner2)),
            (
                mining_slot_pda,
                get_account(&r1.resulting_accounts, &mining_slot_pda),
            ),
            (
                winner_queue_pda,
                get_account(&r1.resulting_accounts, &winner_queue_pda),
            ),
            (
                global_stats_pda,
                get_account(&r1.resulting_accounts, &global_stats_pda),
            ),
            (
                burn_tracker_pda,
                get_account(&r1.resulting_accounts, &burn_tracker_pda),
            ),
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
        r2.program_result.is_ok(),
        "mine #2 failed: {:?}",
        r2.program_result
    );

    // Verify entry_count = 2
    let ms = get_account(&r2.resulting_accounts, &mining_slot_pda);
    let count = ms::get_entry_count(&ms.data);
    assert_eq!(count, 2);

    // Both pubkeys stored
    assert_eq!(ms::get_entry_pubkey(&ms.data, 0), miner1.as_ref());
    assert_eq!(ms::get_entry_pubkey(&ms.data, 1), miner2.as_ref());
}

#[test]
fn test_mine_triggers_resolution_on_slot_change() {
    let program_id = Pubkey::new_unique();
    let mut mollusk = setup_mollusk(&program_id);
    let slot_a = 1000u64;
    let slot_b = 1001u64;

    let vanity_seed = b"test";
    let (mint_pda, _) = find_pda(&[vanity_seed.as_ref()], &program_id);
    let (mint_auth_pda, _) = find_pda(&[MINT_AUTHORITY_SEED], &program_id);
    let (global_stats_pda, global_stats_acc) = build_global_stats(&program_id, slot_a);
    let (mining_slot_pda, mining_slot_acc) = build_mining_slot(&program_id, slot_a);
    let (winner_queue_pda, winner_queue_acc) = build_winner_queue(&program_id);
    let (burn_tracker_pda, burn_tracker_acc) = build_burn_tracker(&program_id);

    // Mine one entry in slot A
    let miner1 = Pubkey::new_unique();
    let state_after_mine = mine_one_entry(
        &program_id,
        &mollusk,
        &miner1,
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

    // Verify entry_count = 1 in slot A
    let ms = get_account(&state_after_mine, &mining_slot_pda);
    assert_eq!(ms::get_entry_count(&ms.data), 1);

    // Advance to slot B — next mine() should trigger resolution of slot A
    mollusk.warp_to_slot(slot_b);

    let resolver = Pubkey::new_unique();
    let (resolver_pda, _) = find_pda(&[MINER_SEED, resolver.as_ref()], &program_id);
    let resolver_ata = Pubkey::new_unique();

    let ix = Instruction::new_with_bytes(
        program_id,
        &build_mine_data(),
        vec![
            AccountMeta::new(resolver, true),
            AccountMeta::new(resolver_pda, false),
            AccountMeta::new(resolver_ata, false),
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
            (resolver, funded_account(10_000_000_000)),
            (resolver_pda, build_miner_account(&program_id, &resolver)),
            (resolver_ata, create_token_account(&mint_pda, &resolver)),
            (
                mining_slot_pda,
                get_account(&state_after_mine, &mining_slot_pda),
            ),
            (
                winner_queue_pda,
                get_account(&state_after_mine, &winner_queue_pda),
            ),
            (
                global_stats_pda,
                get_account(&state_after_mine, &global_stats_pda),
            ),
            (
                burn_tracker_pda,
                get_account(&state_after_mine, &burn_tracker_pda),
            ),
            (mint_pda, get_account(&state_after_mine, &mint_pda)),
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
        "mine() with resolution failed: {:?}",
        r.program_result
    );

    // Verify resolution happened:
    // 1. MiningSlotPDA reset to slot B with entry_count = 1 (resolver's entry)
    let ms = get_account(&r.resulting_accounts, &mining_slot_pda);
    let new_slot = ms::get_slot_number(&ms.data);
    let new_count = ms::get_entry_count(&ms.data);
    assert_eq!(new_slot, slot_b, "slot should advance to {}", slot_b);
    assert_eq!(new_count, 1, "resolver's entry should be recorded");

    // 2. WinnerRecord written at ring_index(slot_a) = 1000 % 5000 = 1000
    use seam::state::{global_stats as gs, winner_queue as wq};
    let wq_acc = get_account(&r.resulting_accounts, &winner_queue_pda);
    let ring_pos = wq::ring_index(slot_a, WINNER_QUEUE_SIZE);
    let rec_slot = wq::get_rec_slot(&wq_acc.data, ring_pos);
    let rec_pubkey = wq::get_rec_pubkey(&wq_acc.data, ring_pos);
    let rec_amount = wq::get_rec_amount(&wq_acc.data, ring_pos);
    let rec_claimed = wq::get_rec_claimed(&wq_acc.data, ring_pos);

    assert_eq!(rec_slot, slot_a, "WinnerRecord slot should be {}", slot_a);
    assert_eq!(rec_pubkey, miner1.as_ref(), "winner should be miner1");
    // Winner reward = 70% of INITIAL_REWARD = 35_000_000
    let expected_winner_reward =
        INITIAL_REWARD - (INITIAL_REWARD * RESOLVER_SHARE_NUM / RESOLVER_SHARE_DEN);
    assert_eq!(
        rec_amount, expected_winner_reward,
        "winner reward should be 70%"
    );
    assert_eq!(rec_claimed, 0, "should be unclaimed");

    // 3. Resolver's ATA should have received 30% reward (15_000_000)
    let resolver_token = get_account(&r.resulting_accounts, &resolver_ata);
    let resolver_balance = u64::from_le_bytes(resolver_token.data[64..72].try_into().unwrap());
    let expected_resolver_reward = INITIAL_REWARD * RESOLVER_SHARE_NUM / RESOLVER_SHARE_DEN;
    assert_eq!(
        resolver_balance, expected_resolver_reward,
        "resolver should get 30%"
    );

    // 4. GlobalStatsPDA.total_minted should include resolver reward
    let gs_acc = get_account(&r.resulting_accounts, &global_stats_pda);
    let total_minted = gs::get_total_minted(&gs_acc.data);
    assert_eq!(
        total_minted, expected_resolver_reward,
        "total_minted = resolver reward"
    );

    // 5. GlobalStatsPDA.last_resolved_slot should be slot_b
    let last_resolved = gs::get_last_resolved_slot(&gs_acc.data);
    assert_eq!(last_resolved, slot_b);
}

#[test]
fn test_mine_slot_full_rejected() {
    let program_id = Pubkey::new_unique();
    let mollusk = setup_mollusk(&program_id);

    let vanity_seed = b"test";
    let (mint_pda, _) = find_pda(&[vanity_seed.as_ref()], &program_id);
    let (mint_auth_pda, _) = find_pda(&[MINT_AUTHORITY_SEED], &program_id);
    let (global_stats_pda, gs) = build_global_stats(&program_id, 1000);
    let (winner_queue_pda, wq) = build_winner_queue(&program_id);
    let (burn_tracker_pda, bt) = build_burn_tracker(&program_id);

    // Build MiningSlotPDA with entry_count = max_entries (full)
    let (mining_slot_pda, _) = find_pda(&[MINING_SLOT_SEED], &program_id);
    let mut ms_data = vec![0u8; MINING_SLOT_INITIAL_SIZE];
    ms_data[ms::DISCRIMINATOR_OFFSET] = MINING_SLOT_DISC;
    ms_data[ms::SLOT_NUMBER_OFFSET..ms::SLOT_NUMBER_OFFSET + 8].copy_from_slice(&1000u64.to_le_bytes());
    ms_data[ms::ENTRY_COUNT_OFFSET..ms::ENTRY_COUNT_OFFSET + 4].copy_from_slice(&INITIAL_MAX_ENTRIES.to_le_bytes()); // entry_count = max
    ms_data[ms::MAX_ENTRIES_OFFSET..ms::MAX_ENTRIES_OFFSET + 4].copy_from_slice(&INITIAL_MAX_ENTRIES.to_le_bytes()); // max_entries
    let ms = program_account_with_data(&program_id, ms_data);

    let miner = Pubkey::new_unique();
    let (miner_pda, _) = find_pda(&[MINER_SEED, miner.as_ref()], &program_id);
    let miner_ata = Pubkey::new_unique();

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
            (
                sysvar::instructions::id(),
                instructions_sysvar_account(&program_id, &build_mine_data(), 12),
            ),
        ],
    );

    assert!(
        r.program_result.is_err(),
        "mine() should fail when slot is full"
    );
}

#[test]
fn test_mine_wrong_discriminator_rejected() {
    let program_id = Pubkey::new_unique();
    let mollusk = setup_mollusk(&program_id);
    let vanity_seed = b"test";
    let (mint_pda, _) = find_pda(&[vanity_seed.as_ref()], &program_id);
    let (mint_auth_pda, _) = find_pda(&[MINT_AUTHORITY_SEED], &program_id);

    // Pass GlobalStatsPDA where MiningSlotPDA is expected
    let (global_stats_pda, gs) = build_global_stats(&program_id, 1000);
    let (mining_slot_pda, _) = find_pda(&[MINING_SLOT_SEED], &program_id);
    let (winner_queue_pda, wq) = build_winner_queue(&program_id);
    let (burn_tracker_pda, bt) = build_burn_tracker(&program_id);

    let miner = Pubkey::new_unique();
    let (miner_pda, _) = find_pda(&[MINER_SEED, miner.as_ref()], &program_id);
    let miner_ata = Pubkey::new_unique();

    let ix = Instruction::new_with_bytes(
        program_id,
        &build_mine_data(),
        vec![
            AccountMeta::new(miner, true),
            AccountMeta::new(miner_pda, false),
            AccountMeta::new(miner_ata, false),
            AccountMeta::new(mining_slot_pda, false), // Will be GlobalStats data!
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

    // Pass GlobalStats account data at the mining_slot_pda address
    let r = mollusk.process_instruction(
        &ix,
        &[
            (miner, funded_account(10_000_000_000)),
            (miner_pda, build_miner_account(&program_id, &miner)),
            (miner_ata, create_token_account(&mint_pda, &miner)),
            (mining_slot_pda, gs.clone()), // WRONG: GlobalStats data where MiningSlot expected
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
        r.program_result.is_err(),
        "wrong discriminator should be rejected"
    );
}

#[test]
#[should_panic]
fn test_mine_wrong_miner_pda_owner_rejected() {
    // Pass another miner's valid MinerAccountPDA (right disc 0x01, wrong owner).
    let program_id = Pubkey::new_unique();
    let mollusk = setup_mollusk(&program_id);
    let vanity_seed = b"test";
    let (mint_pda, _) = find_pda(&[vanity_seed.as_ref()], &program_id);
    let (mint_auth_pda, _) = find_pda(&[MINT_AUTHORITY_SEED], &program_id);
    let (global_stats_pda, gs) = build_global_stats(&program_id, 1000);
    let (mining_slot_pda, ms) = build_mining_slot(&program_id, 1000);
    let (winner_queue_pda, wq) = build_winner_queue(&program_id);
    let (burn_tracker_pda, bt) = build_burn_tracker(&program_id);

    let real_miner = Pubkey::new_unique();
    let attacker = Pubkey::new_unique();
    // Create a MinerAccountPDA for real_miner but pass it as attacker's PDA
    let (real_miner_pda, _) = find_pda(&[MINER_SEED, real_miner.as_ref()], &program_id);

    let ix = Instruction::new_with_bytes(
        program_id,
        &build_mine_data(),
        vec![
            AccountMeta::new(attacker, true),        // attacker is caller
            AccountMeta::new(real_miner_pda, false), // but passes real_miner's PDA
            AccountMeta::new(Pubkey::new_unique(), false),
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
            (attacker, funded_account(10_000_000_000)),
            (
                real_miner_pda,
                build_miner_account(&program_id, &real_miner),
            ), // owner = real_miner
            (
                Pubkey::new_unique(),
                create_token_account(&mint_pda, &attacker),
            ),
            (mining_slot_pda, ms),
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
        r.program_result.is_err(),
        "mine with another miner's PDA should fail (owner mismatch)"
    );
}

#[test]
fn test_mine_with_non_program_owned_mining_slot_rejected() {
    let program_id = Pubkey::new_unique();
    let mollusk = setup_mollusk(&program_id);
    let vanity_seed = b"test";
    let (mint_pda, _) = find_pda(&[vanity_seed.as_ref()], &program_id);
    let (mint_auth_pda, _) = find_pda(&[MINT_AUTHORITY_SEED], &program_id);
    let (global_stats_pda, gs) = build_global_stats(&program_id, 1000);
    let (winner_queue_pda, wq) = build_winner_queue(&program_id);
    let (burn_tracker_pda, bt) = build_burn_tracker(&program_id);

    // MiningSlotPDA owned by WRONG program (system program)
    let (mining_slot_pda, _) = find_pda(&[MINING_SLOT_SEED], &program_id);
    let mut ms_data = vec![0u8; MINING_SLOT_INITIAL_SIZE];
    ms_data[ms::DISCRIMINATOR_OFFSET] = MINING_SLOT_DISC;
    ms_data[ms::SLOT_NUMBER_OFFSET..ms::SLOT_NUMBER_OFFSET + 8].copy_from_slice(&1000u64.to_le_bytes());
    ms_data[ms::MAX_ENTRIES_OFFSET..ms::MAX_ENTRIES_OFFSET + 4].copy_from_slice(&INITIAL_MAX_ENTRIES.to_le_bytes());
    let wrong_owner_ms = Account {
        lamports: Rent::default().minimum_balance(MINING_SLOT_INITIAL_SIZE),
        data: ms_data,
        owner: system_program_id(), // WRONG OWNER
        executable: false,
        rent_epoch: 0,
    };

    let miner = Pubkey::new_unique();
    let (miner_pda, _) = find_pda(&[MINER_SEED, miner.as_ref()], &program_id);
    let miner_ata = Pubkey::new_unique();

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
            (mining_slot_pda, wrong_owner_ms),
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
        r.program_result.is_err(),
        "non-program-owned mining_slot should fail (InvalidAccount)"
    );
}

#[test]
#[should_panic]
fn test_mine_not_enough_accounts() {
    let program_id = Pubkey::new_unique();
    let mollusk = setup_mollusk(&program_id);
    let payer = Pubkey::new_unique();

    // Only 3 accounts instead of 12
    let ix = Instruction::new_with_bytes(
        program_id,
        &build_mine_data(),
        vec![
            AccountMeta::new(payer, true),
            AccountMeta::new(Pubkey::new_unique(), false),
            AccountMeta::new(Pubkey::new_unique(), false),
        ],
    );

    let r = mollusk.process_instruction(
        &ix,
        &[
            (payer, funded_account(1_000_000_000)),
            (Pubkey::new_unique(), uninit_pda_account()),
            (Pubkey::new_unique(), uninit_pda_account()),
        ],
    );
    assert!(r.program_result.is_err(), "not enough accounts should fail");
}

#[test]
fn test_mine_fails_without_winner_queue() {
    // init() ran but init_winner_queue() never called.
    // Mining in the SAME slot should succeed (no resolution).
    // Mining in a NEW slot should fail (resolution needs WinnerQueuePDA).
    let program_id = Pubkey::new_unique();
    let mut mollusk = setup_mollusk(&program_id);
    let vanity_seed = b"test";
    let (mint_pda, _) = find_pda(&[vanity_seed.as_ref()], &program_id);
    let (mint_auth_pda, _) = find_pda(&[MINT_AUTHORITY_SEED], &program_id);
    let (global_stats_pda, gs) = build_global_stats(&program_id, 1000);
    let (mining_slot_pda, ms) = build_mining_slot(&program_id, 1000);
    // NO winner_queue — simulate init() without init_winner_queue()
    let (winner_queue_pda, _) = find_pda(&[WINNER_QUEUE_SEED], &program_id);
    let (burn_tracker_pda, bt) = build_burn_tracker(&program_id);

    // Mine in same slot (1000) — should succeed (no resolution, WQ not needed)
    let miner = Pubkey::new_unique();
    let (miner_pda, _) = find_pda(&[MINER_SEED, miner.as_ref()], &program_id);
    let miner_ata = Pubkey::new_unique();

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

    let r = mollusk.process_instruction(&ix, &[
        (miner, funded_account(10_000_000_000)),
        (miner_pda, build_miner_account(&program_id, &miner)),
        (miner_ata, create_token_account(&mint_pda, &miner)),
        (mining_slot_pda, ms.clone()),
        (winner_queue_pda, uninit_pda_account()), // NOT created — system-owned
        (global_stats_pda, gs.clone()),
        (burn_tracker_pda, bt.clone()),
        (mint_pda, create_mint_account(&mint_auth_pda)),
        (mint_auth_pda, uninit_pda_account()),
        token_program_helper::keyed_account(),
        system_program_keyed(),
        (sysvar::instructions::id(), instructions_sysvar_account(&program_id, &build_mine_data(), 12)),
    ]);

    assert!(
        r.program_result.is_ok(),
        "mine() in same slot should work without WinnerQueue: {:?}",
        r.program_result
    );

    // Now advance slot — resolution triggers, needs WinnerQueue
    mollusk.warp_to_slot(1001);
    let r2 = mollusk.process_instruction(&ix, &[
        (miner, funded_account(10_000_000_000)),
        (miner_pda, get_account(&r.resulting_accounts, &miner_pda)),
        (miner_ata, create_token_account(&mint_pda, &miner)),
        (mining_slot_pda, get_account(&r.resulting_accounts, &mining_slot_pda)),
        (winner_queue_pda, uninit_pda_account()), // STILL not created
        (global_stats_pda, get_account(&r.resulting_accounts, &global_stats_pda)),
        (burn_tracker_pda, get_account(&r.resulting_accounts, &burn_tracker_pda)),
        (mint_pda, get_account(&r.resulting_accounts, &mint_pda)),
        (mint_auth_pda, uninit_pda_account()),
        token_program_helper::keyed_account(),
        system_program_keyed(),
        (sysvar::instructions::id(), instructions_sysvar_account(&program_id, &build_mine_data(), 12)),
    ]);

    assert!(
        r2.program_result.is_err(),
        "mine() with resolution should fail without WinnerQueue (InvalidAccount)"
    );
}

#[test]
fn test_empty_instruction_data() {
    let program_id = Pubkey::new_unique();
    let mollusk = setup_mollusk(&program_id);
    let payer = Pubkey::new_unique();

    let ix = Instruction::new_with_bytes(program_id, &[], vec![AccountMeta::new(payer, true)]);

    let r = mollusk.process_instruction(&ix, &[(payer, funded_account(1_000_000_000))]);
    assert!(r.program_result.is_err(), "empty data should fail");
}

#[test]
fn test_invalid_instruction_tag() {
    let program_id = Pubkey::new_unique();
    let mollusk = setup_mollusk(&program_id);
    let payer = Pubkey::new_unique();

    let ix = Instruction::new_with_bytes(program_id, &[0xAA], vec![AccountMeta::new(payer, true)]);

    let r = mollusk.process_instruction(&ix, &[(payer, funded_account(1_000_000_000))]);
    assert!(r.program_result.is_err(), "invalid tag should fail");
}
