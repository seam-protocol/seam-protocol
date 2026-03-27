// ─────────────────────────────────────────────────────────────────────────────
// SEAM Protocol — Claim On Behalf Tests
// ─────────────────────────────────────────────────────────────────────────────

mod helpers;
use helpers::*;

use mollusk_svm_programs_token::token as token_program_helper;
use solana_program_option::COption;
use solana_sdk::{
    account::Account,
    instruction::{AccountMeta, Instruction},
    pubkey::Pubkey,
    sysvar,
};
use spl_token_interface::state::{Account as TokenAccount, AccountState};

use seam::constants::*;
use seam::state::winner_queue as wq;

#[test]
fn test_claim_on_behalf_bounty_split() {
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

    // Bot claims on behalf
    let bot = Pubkey::new_unique();
    let (winner_pda, _) = find_pda(&[MINER_SEED, winner.as_ref()], &program_id);
    let winner_ata = Pubkey::new_unique();
    let bot_ata = Pubkey::new_unique();

    let cob_ix = Instruction::new_with_bytes(
        program_id,
        &build_claim_on_behalf_data(slot_a),
        vec![
            AccountMeta::new(bot, true),                     // [0] caller (bot)
            AccountMeta::new(winner_pda, false),             // [1] winner_miner_pda
            AccountMeta::new(winner_ata, false),             // [2] winner_ata
            AccountMeta::new(bot_ata, false),                // [3] caller_ata (bounty)
            AccountMeta::new(winner_queue_pda, false),       // [4]
            AccountMeta::new(mint_pda, false),               // [5]
            AccountMeta::new_readonly(mint_auth_pda, false), // [6]
            AccountMeta::new_readonly(token_program_helper::ID, false), // [7]
            AccountMeta::new(global_stats_pda, false),       // [8]
        ],
    );

    let r = mollusk.process_instruction(
        &cob_ix,
        &[
            (bot, funded_account(1_000_000_000)),
            (winner_pda, build_miner_account(&program_id, &winner)),
            (winner_ata, create_token_account(&mint_pda, &winner)),
            (bot_ata, create_token_account(&mint_pda, &bot)),
            (winner_queue_pda, get_account(&state, &winner_queue_pda)),
            (mint_pda, get_account(&state, &mint_pda)),
            (mint_auth_pda, uninit_pda_account()),
            token_program_helper::keyed_account(),
            (global_stats_pda, get_account(&state, &global_stats_pda)),
        ],
    );

    assert!(
        r.program_result.is_ok(),
        "claim_on_behalf failed: {:?}",
        r.program_result
    );

    // Verify 95/5 split
    let winner_reward = INITIAL_REWARD - (INITIAL_REWARD * RESOLVER_SHARE_NUM / RESOLVER_SHARE_DEN);
    let bounty = winner_reward * CLAIM_BOUNTY_NUM / CLAIM_BOUNTY_DEN;
    let winner_net = winner_reward - bounty;

    let winner_token = get_account(&r.resulting_accounts, &winner_ata);
    let winner_balance = u64::from_le_bytes(winner_token.data[64..72].try_into().unwrap());
    assert_eq!(winner_balance, winner_net, "winner should get 95%");

    let bot_token = get_account(&r.resulting_accounts, &bot_ata);
    let bot_balance = u64::from_le_bytes(bot_token.data[64..72].try_into().unwrap());
    assert_eq!(bot_balance, bounty, "bot should get 5% bounty");

    // Verify total amounts
    assert_eq!(winner_net + bounty, winner_reward, "split must total 100%");
    assert_eq!(winner_net, 33_250_000, "95% of 35M");
    assert_eq!(bounty, 1_750_000, "5% of 35M");
}

#[test]
fn test_claim_on_behalf_after_self_claim_is_idempotent_noop() {
    let program_id = Pubkey::new_unique();
    let mut mollusk = setup_mollusk(&program_id);
    let vanity_seed = b"test";
    let (mint_pda, _) = find_pda(&[vanity_seed.as_ref()], &program_id);
    let (mint_auth_pda, _) = find_pda(&[MINT_AUTHORITY_SEED], &program_id);
    let (global_stats_pda, gs) = build_global_stats(&program_id, 1000);
    let (mining_slot_pda, ms) = build_mining_slot(&program_id, 1000);
    let (winner_queue_pda, wq) = build_winner_queue(&program_id);
    let (burn_tracker_pda, bt) = build_burn_tracker(&program_id);

    // Mine + resolve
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

    // Self-claim first
    let (winner_pda, _) = find_pda(&[MINER_SEED, winner.as_ref()], &program_id);
    let winner_ata = Pubkey::new_unique();
    let claim_ix = Instruction::new_with_bytes(
        program_id,
        &build_claim_data(1000),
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
    assert!(r1.program_result.is_ok(), "self-claim should succeed");

    // Now bot tries claim_on_behalf — should fail (already claimed)
    let bot = Pubkey::new_unique();
    let bot_ata = Pubkey::new_unique();
    let cob_ix = Instruction::new_with_bytes(
        program_id,
        &build_claim_on_behalf_data(1000),
        vec![
            AccountMeta::new(bot, true),
            AccountMeta::new(winner_pda, false),
            AccountMeta::new(winner_ata, false),
            AccountMeta::new(bot_ata, false),
            AccountMeta::new(winner_queue_pda, false),
            AccountMeta::new(mint_pda, false),
            AccountMeta::new_readonly(mint_auth_pda, false),
            AccountMeta::new_readonly(token_program_helper::ID, false),
            AccountMeta::new(global_stats_pda, false),
        ],
    );
    let r2 = mollusk.process_instruction(
        &cob_ix,
        &[
            (bot, funded_account(1_000_000_000)),
            (winner_pda, get_account(&r1.resulting_accounts, &winner_pda)),
            (winner_ata, get_account(&r1.resulting_accounts, &winner_ata)),
            (bot_ata, create_token_account(&mint_pda, &bot)),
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
        "claim_on_behalf after self-claim should succeed as idempotent no-op: {:?}",
        r2.program_result
    );
}

#[test]
fn test_claim_on_behalf_wrong_ata_owner_rejected() {
    let program_id = Pubkey::new_unique();
    let mut mollusk = setup_mollusk(&program_id);
    let vanity_seed = b"test";
    let (mint_pda, _) = find_pda(&[vanity_seed.as_ref()], &program_id);
    let (mint_auth_pda, _) = find_pda(&[MINT_AUTHORITY_SEED], &program_id);
    let (global_stats_pda, gs) = build_global_stats(&program_id, 1000);
    let (mining_slot_pda, ms) = build_mining_slot(&program_id, 1000);
    let (winner_queue_pda, wq) = build_winner_queue(&program_id);
    let (burn_tracker_pda, bt) = build_burn_tracker(&program_id);

    // Mine + resolve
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

    let bot = Pubkey::new_unique();
    let (winner_pda, _) = find_pda(&[MINER_SEED, winner.as_ref()], &program_id);
    let wrong_owner = Pubkey::new_unique(); // NOT the winner
    let bad_winner_ata = Pubkey::new_unique();
    let bot_ata = Pubkey::new_unique();

    // Create ATA with wrong owner (bot's pubkey instead of winner's)
    let ix = Instruction::new_with_bytes(
        program_id,
        &build_claim_on_behalf_data(1000),
        vec![
            AccountMeta::new(bot, true),
            AccountMeta::new(winner_pda, false),
            AccountMeta::new(bad_winner_ata, false), // wrong owner
            AccountMeta::new(bot_ata, false),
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
            (bot, funded_account(1_000_000_000)),
            (winner_pda, build_miner_account(&program_id, &winner)),
            (
                bad_winner_ata,
                create_token_account(&mint_pda, &wrong_owner),
            ), // wrong owner!
            (bot_ata, create_token_account(&mint_pda, &bot)),
            (winner_queue_pda, get_account(&state, &winner_queue_pda)),
            (mint_pda, get_account(&state, &mint_pda)),
            (mint_auth_pda, uninit_pda_account()),
            token_program_helper::keyed_account(),
            (global_stats_pda, get_account(&state, &global_stats_pda)),
        ],
    );

    assert!(
        r.program_result.is_err(),
        "claim_on_behalf with wrong ATA owner should fail"
    );
}

#[test]
fn test_claim_on_behalf_wrong_ata_mint_rejected() {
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

    let bot = Pubkey::new_unique();
    let (winner_pda, _) = find_pda(&[MINER_SEED, winner.as_ref()], &program_id);
    let wrong_mint = Pubkey::new_unique(); // NOT the SEAM mint
    let bad_winner_ata = Pubkey::new_unique();
    let bot_ata = Pubkey::new_unique();

    let ix = Instruction::new_with_bytes(
        program_id,
        &build_claim_on_behalf_data(1000),
        vec![
            AccountMeta::new(bot, true),
            AccountMeta::new(winner_pda, false),
            AccountMeta::new(bad_winner_ata, false),
            AccountMeta::new(bot_ata, false),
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
            (bot, funded_account(1_000_000_000)),
            (winner_pda, build_miner_account(&program_id, &winner)),
            (bad_winner_ata, create_token_account(&wrong_mint, &winner)), // wrong mint!
            (bot_ata, create_token_account(&mint_pda, &bot)),
            (winner_queue_pda, get_account(&state, &winner_queue_pda)),
            (mint_pda, get_account(&state, &mint_pda)),
            (mint_auth_pda, uninit_pda_account()),
            token_program_helper::keyed_account(),
            (global_stats_pda, get_account(&state, &global_stats_pda)),
        ],
    );

    assert!(
        r.program_result.is_err(),
        "claim_on_behalf with wrong ATA mint should fail"
    );
}

#[test]
fn test_claim_on_behalf_frozen_ata_rejected() {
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

    let bot = Pubkey::new_unique();
    let (winner_pda, _) = find_pda(&[MINER_SEED, winner.as_ref()], &program_id);
    let frozen_ata = Pubkey::new_unique();
    let bot_ata = Pubkey::new_unique();

    // Create a frozen token account (state = Frozen = 2)
    let frozen_account = token_program_helper::create_account_for_token_account(TokenAccount {
        mint: mint_pda,
        owner: winner,
        amount: 0,
        delegate: COption::None,
        state: AccountState::Frozen, // FROZEN
        is_native: COption::None,
        delegated_amount: 0,
        close_authority: COption::None,
    });

    let ix = Instruction::new_with_bytes(
        program_id,
        &build_claim_on_behalf_data(1000),
        vec![
            AccountMeta::new(bot, true),
            AccountMeta::new(winner_pda, false),
            AccountMeta::new(frozen_ata, false),
            AccountMeta::new(bot_ata, false),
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
            (bot, funded_account(1_000_000_000)),
            (winner_pda, build_miner_account(&program_id, &winner)),
            (frozen_ata, frozen_account),
            (bot_ata, create_token_account(&mint_pda, &bot)),
            (winner_queue_pda, get_account(&state, &winner_queue_pda)),
            (mint_pda, get_account(&state, &mint_pda)),
            (mint_auth_pda, uninit_pda_account()),
            token_program_helper::keyed_account(),
            (global_stats_pda, get_account(&state, &global_stats_pda)),
        ],
    );
    assert!(
        r.program_result.is_err(),
        "frozen ATA should fail (FrozenAccount)"
    );
}

#[test]
fn test_claim_on_behalf_ata_not_owned_by_token_program() {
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

    let bot = Pubkey::new_unique();
    let (winner_pda, _) = find_pda(&[MINER_SEED, winner.as_ref()], &program_id);
    let fake_ata = Pubkey::new_unique();
    let bot_ata = Pubkey::new_unique();

    // Create a fake ATA owned by system program (not token program)
    let fake_ata_account = Account {
        lamports: 1_000_000,
        data: vec![0u8; 165],       // token account size but wrong owner
        owner: system_program_id(), // NOT token program
        executable: false,
        rent_epoch: 0,
    };

    let ix = Instruction::new_with_bytes(
        program_id,
        &build_claim_on_behalf_data(1000),
        vec![
            AccountMeta::new(bot, true),
            AccountMeta::new(winner_pda, false),
            AccountMeta::new(fake_ata, false),
            AccountMeta::new(bot_ata, false),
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
            (bot, funded_account(1_000_000_000)),
            (winner_pda, build_miner_account(&program_id, &winner)),
            (fake_ata, fake_ata_account),
            (bot_ata, create_token_account(&mint_pda, &bot)),
            (winner_queue_pda, get_account(&state, &winner_queue_pda)),
            (mint_pda, get_account(&state, &mint_pda)),
            (mint_auth_pda, uninit_pda_account()),
            token_program_helper::keyed_account(),
            (global_stats_pda, get_account(&state, &global_stats_pda)),
        ],
    );
    assert!(
        r.program_result.is_err(),
        "ATA not owned by token program should fail (InvalidTokenAccount)"
    );
}

#[test]
fn test_claim_on_behalf_slot_zero_on_fresh_queue() {
    // Same as claim test but via claim_on_behalf. The winner_pubkey from
    // the zeroed record is [0; 32]. MinerAccountPDA lookup fails.
    let program_id = Pubkey::new_unique();
    let mollusk = setup_mollusk(&program_id);
    let vanity_seed = b"test";
    let (mint_pda, _) = find_pda(&[vanity_seed.as_ref()], &program_id);
    let (mint_auth_pda, _) = find_pda(&[MINT_AUTHORITY_SEED], &program_id);
    let (global_stats_pda, gs) = build_global_stats(&program_id, 1000);
    let (winner_queue_pda, wq) = build_winner_queue(&program_id);

    let bot = Pubkey::new_unique();
    // The "winner" from zeroed record is [0; 32] — create a fake miner PDA for it
    let fake_winner = Pubkey::new_from_array([0u8; 32]);
    let (fake_winner_pda, _) = find_pda(&[MINER_SEED, fake_winner.as_ref()], &program_id);
    let fake_winner_ata = Pubkey::new_unique();
    let bot_ata = Pubkey::new_unique();

    let ix = Instruction::new_with_bytes(
        program_id,
        &build_claim_on_behalf_data(0), // slot = 0
        vec![
            AccountMeta::new(bot, true),
            AccountMeta::new(fake_winner_pda, false),
            AccountMeta::new(fake_winner_ata, false),
            AccountMeta::new(bot_ata, false),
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
            (bot, funded_account(1_000_000_000)),
            (fake_winner_pda, uninit_pda_account()), // doesn't exist as program-owned
            (
                fake_winner_ata,
                create_token_account(&mint_pda, &fake_winner),
            ),
            (bot_ata, create_token_account(&mint_pda, &bot)),
            (winner_queue_pda, wq),
            (mint_pda, create_mint_account(&mint_auth_pda)),
            (mint_auth_pda, uninit_pda_account()),
            token_program_helper::keyed_account(),
            (global_stats_pda, gs),
        ],
    );

    // Must fail — fake_winner_pda is not program-owned (no MinerAccount for [0;32])
    assert!(
        r.program_result.is_err(),
        "claim_on_behalf(slot=0) on fresh queue should fail"
    );
}
