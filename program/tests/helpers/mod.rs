// ─────────────────────────────────────────────────────────────────────────────
// SEAM Protocol — Shared Test Helpers (Mollusk SVM)
// ─────────────────────────────────────────────────────────────────────────────

#![allow(dead_code)]

use mollusk_svm::Mollusk;
use mollusk_svm_programs_token::token as token_program_helper;
use solana_program_option::COption;
use solana_program_pack::Pack;
use solana_sdk::{
    account::Account,
    instruction::{AccountMeta, Instruction},
    pubkey::Pubkey,
    rent::Rent,
    sysvar,
};
use spl_token_interface::state::{Account as TokenAccount, AccountState, Mint};

use seam::constants::*;
use seam::state::{
    burn_tracker as bt,
    global_stats as gs,
    miner_account as ma,
    mining_slot as ms,
    winner_queue as wq,
};

// Re-export modules so test files can use them via helpers::*
pub use mollusk_svm;
pub use mollusk_svm_programs_token;
pub use solana_program_option;
pub use solana_program_pack;
pub use solana_sdk;
pub use spl_token_interface;
pub use seam;

pub const PROGRAM_PATH: &str = "target/deploy/seam";

pub fn system_program_keyed() -> (Pubkey, Account) {
    mollusk_svm::program::keyed_account_for_system_program()
}

pub fn system_program_id() -> Pubkey {
    system_program_keyed().0
}

pub fn setup_mollusk(program_id: &Pubkey) -> Mollusk {
    let mut mollusk = Mollusk::new(program_id, PROGRAM_PATH);
    token_program_helper::add_program(&mut mollusk);
    mollusk.warp_to_slot(1000);
    mollusk
}

pub fn find_pda(seeds: &[&[u8]], program_id: &Pubkey) -> (Pubkey, u8) {
    Pubkey::find_program_address(seeds, program_id)
}

pub fn funded_account(lamports: u64) -> Account {
    Account {
        lamports,
        data: vec![],
        owner: system_program_id(),
        executable: false,
        rent_epoch: 0,
    }
}

pub fn uninit_pda_account() -> Account {
    Account {
        lamports: 0,
        data: vec![],
        owner: system_program_id(),
        executable: false,
        rent_epoch: 0,
    }
}

pub fn program_account_with_data(program_id: &Pubkey, data: Vec<u8>) -> Account {
    Account {
        lamports: Rent::default().minimum_balance(data.len()),
        data,
        owner: *program_id,
        executable: false,
        rent_epoch: 0,
    }
}

pub fn create_mint_account(authority: &Pubkey) -> Account {
    token_program_helper::create_account_for_mint(Mint {
        mint_authority: COption::Some(*authority),
        supply: 0,
        decimals: TOKEN_DECIMALS,
        is_initialized: true,
        freeze_authority: COption::None,
    })
}

pub fn create_token_account(mint: &Pubkey, owner: &Pubkey) -> Account {
    token_program_helper::create_account_for_token_account(TokenAccount {
        mint: *mint,
        owner: *owner,
        amount: 0,
        delegate: COption::None,
        state: AccountState::Initialized,
        is_native: COption::None,
        delegated_amount: 0,
        close_authority: COption::None,
    })
}

/// Build a fully initialized GlobalStatsPDA for testing.
pub fn build_global_stats(program_id: &Pubkey, slot: u64) -> (Pubkey, Account) {
    let (pda, _) = find_pda(&[GLOBAL_STATS_SEED], program_id);
    let mut data = vec![0u8; GLOBAL_STATS_SIZE];
    let (_, mint_auth_bump) = find_pda(&[MINT_AUTHORITY_SEED], program_id);
    data[gs::DISCRIMINATOR_OFFSET] = GLOBAL_STATS_DISC;
    data[gs::CURRENT_ERA_OFFSET] = 0;
    data[gs::MINT_AUTHORITY_BUMP_OFFSET] = mint_auth_bump;
    data[gs::TOTAL_MINTED_OFFSET..gs::TOTAL_MINTED_OFFSET + 8].copy_from_slice(&0u64.to_le_bytes());
    data[gs::LAST_RESOLVED_SLOT_OFFSET..gs::LAST_RESOLVED_SLOT_OFFSET + 8].copy_from_slice(&slot.to_le_bytes());
    data[gs::CURRENT_ERA_START_OFFSET..gs::CURRENT_ERA_START_OFFSET + 8].copy_from_slice(&slot.to_le_bytes());
    data[gs::CURRENT_REWARD_OFFSET..gs::CURRENT_REWARD_OFFSET + 8].copy_from_slice(&INITIAL_REWARD.to_le_bytes());
    data[gs::GENESIS_SLOT_OFFSET..gs::GENESIS_SLOT_OFFSET + 8].copy_from_slice(&slot.to_le_bytes());
    (pda, program_account_with_data(program_id, data))
}

/// Build a fully initialized MiningSlotPDA for testing.
pub fn build_mining_slot(program_id: &Pubkey, slot: u64) -> (Pubkey, Account) {
    let (pda, _) = find_pda(&[MINING_SLOT_SEED], program_id);
    let mut data = vec![0u8; MINING_SLOT_INITIAL_SIZE];
    data[ms::DISCRIMINATOR_OFFSET] = MINING_SLOT_DISC;
    data[ms::SLOT_NUMBER_OFFSET..ms::SLOT_NUMBER_OFFSET + 8].copy_from_slice(&slot.to_le_bytes());
    data[ms::ENTRY_COUNT_OFFSET..ms::ENTRY_COUNT_OFFSET + 4].copy_from_slice(&0u32.to_le_bytes());
    data[ms::MAX_ENTRIES_OFFSET..ms::MAX_ENTRIES_OFFSET + 4].copy_from_slice(&INITIAL_MAX_ENTRIES.to_le_bytes());
    (pda, program_account_with_data(program_id, data))
}

/// Build a fully initialized WinnerQueuePDA for testing.
pub fn build_winner_queue(program_id: &Pubkey) -> (Pubkey, Account) {
    let (pda, _) = find_pda(&[WINNER_QUEUE_SEED], program_id);
    let mut data = vec![0u8; WINNER_QUEUE_SIZE_BYTES];
    data[wq::DISCRIMINATOR_OFFSET] = WINNER_QUEUE_DISC;
    // Set capacity at offset 12 (CAPACITY_OFFSET)
    let cap_bytes = WINNER_QUEUE_SIZE.to_le_bytes();
    data[wq::CAPACITY_OFFSET] = cap_bytes[0];
    data[wq::CAPACITY_OFFSET + 1] = cap_bytes[1];
    data[wq::CAPACITY_OFFSET + 2] = cap_bytes[2];
    data[wq::CAPACITY_OFFSET + 3] = cap_bytes[3];
    (pda, program_account_with_data(program_id, data))
}

/// Build a fully initialized BurnTrackerPDA for testing.
pub fn build_burn_tracker(program_id: &Pubkey) -> (Pubkey, Account) {
    let (pda, _) = find_pda(&[BURN_TRACKER_SEED], program_id);
    let mut data = vec![0u8; BURN_TRACKER_SIZE];
    data[bt::DISCRIMINATOR_OFFSET] = BURN_TRACKER_DISC;
    (pda, program_account_with_data(program_id, data))
}

pub fn get_account(accounts: &[(Pubkey, Account)], key: &Pubkey) -> Account {
    accounts.iter().find(|(k, _)| k == key).unwrap().1.clone()
}

/// The Sysvar program owner ID — required for Instructions sysvar account.
/// The SVM checks this owner when pushing instructions to the stack.
/// "Sysvar1111111111111111111111111111111111111" in base58
pub fn sysvar_owner() -> Pubkey {
    Pubkey::from([
        0x06, 0xa7, 0xd5, 0x17, 0x18, 0x75, 0xf7, 0x29, 0xc7, 0x3d, 0x93, 0x40, 0x8f, 0x21, 0x61,
        0x20, 0x06, 0x7e, 0xd8, 0x8c, 0x76, 0xe0, 0x8c, 0x28, 0x7f, 0xc1, 0x94, 0x60, 0x00, 0x00,
        0x00, 0x00,
    ])
}

/// Create a properly-owned Instructions sysvar account for Mollusk.
/// Must contain at least 2 bytes for store_current_index_checked.
/// We provide a minimal valid sysvar: 1 instruction (the mine() call itself),
/// plus the 2-byte current instruction index at the end.
pub fn instructions_sysvar_account(program_id: &Pubkey, ix_data: &[u8], num_accounts: u16) -> Account {
    // Serialized format of the Instructions sysvar:
    //   u16: num_instructions
    //   u16[num_ix]: offsets
    //   for each instruction at offset:
    //     u16: num_accounts
    //     u8[num_accounts]: flags
    //     [u8;32][num_accounts]: pubkeys
    //     [u8;32]: program_id
    //     u16: data_len
    //     u8[data_len]: data
    //   u16: current_instruction_index (at end)

    let mut data = Vec::new();

    // 1 instruction
    data.extend_from_slice(&1u16.to_le_bytes());

    // Offset of instruction 0 (right after num_ix + offset table)
    let ix_offset = 2 + 2; // num_ix(2) + one offset(2)
    data.extend_from_slice(&(ix_offset as u16).to_le_bytes());

    // Instruction 0:
    data.extend_from_slice(&num_accounts.to_le_bytes()); // num_accounts
                                                         // flags (all writable, first is signer)
    for i in 0..num_accounts {
        let flags: u8 = if i == 0 { 0b11 } else { 0b10 }; // signer+writable for [0], writable for rest
        data.push(flags);
    }
    // pubkeys (dummy — we don't parse them in assert_single_mine, only program_id and data[0])
    for _ in 0..num_accounts {
        data.extend_from_slice(&[0u8; 32]);
    }
    // program_id
    data.extend_from_slice(program_id.as_ref());
    // data_len + data
    data.extend_from_slice(&(ix_data.len() as u16).to_le_bytes());
    data.extend_from_slice(ix_data);

    // Current instruction index (last 2 bytes)
    data.extend_from_slice(&0u16.to_le_bytes());

    Account {
        lamports: 1,
        data,
        owner: sysvar_owner(),
        executable: false,
        rent_epoch: 0,
    }
}

pub fn build_mine_data() -> Vec<u8> {
    vec![MINE_TAG]
}

pub fn build_mine_fast_data() -> Vec<u8> {
    vec![MINE_FAST_TAG]
}

pub fn build_expand_buffer_data() -> Vec<u8> {
    vec![EXPAND_BUFFER_TAG]
}

pub fn build_claim_data(slot: u64) -> Vec<u8> {
    let mut d = vec![CLAIM_TAG];
    d.extend_from_slice(&slot.to_le_bytes());
    d
}

pub fn build_claim_on_behalf_data(slot: u64) -> Vec<u8> {
    let mut d = vec![CLAIM_ON_BEHALF_TAG];
    d.extend_from_slice(&slot.to_le_bytes());
    d
}

pub fn build_resolve_data() -> Vec<u8> {
    vec![RESOLVE_TAG]
}

pub fn build_expand_winner_queue_data() -> Vec<u8> {
    vec![EXPAND_WINNER_QUEUE_TAG]
}

/// Build a pre-initialized MinerAccountPDA to skip the CreateAccount CPI.
pub fn build_miner_account(program_id: &Pubkey, owner_pubkey: &Pubkey) -> Account {
    let (_, bump) = find_pda(&[MINER_SEED, owner_pubkey.as_ref()], program_id);
    let mut data = vec![0u8; MINER_ACCOUNT_SIZE];
    data[ma::DISCRIMINATOR_OFFSET] = MINER_ACCOUNT_DISC;
    data[ma::BUMP_OFFSET] = bump;
    data[ma::OWNER_OFFSET..ma::OWNER_OFFSET + 32].copy_from_slice(owner_pubkey.as_ref());
    program_account_with_data(program_id, data)
}

/// Helper: mine one entry into slot, return updated accounts.
pub fn mine_one_entry(
    program_id: &Pubkey,
    mollusk: &Mollusk,
    miner: &Pubkey,
    mining_slot_pda: &Pubkey,
    mining_slot_acc: Account,
    winner_queue_pda: &Pubkey,
    winner_queue_acc: Account,
    global_stats_pda: &Pubkey,
    global_stats_acc: Account,
    burn_tracker_pda: &Pubkey,
    burn_tracker_acc: Account,
    mint_pda: &Pubkey,
    mint_auth_pda: &Pubkey,
) -> Vec<(Pubkey, Account)> {
    let (miner_pda, _) = find_pda(&[MINER_SEED, miner.as_ref()], program_id);
    let miner_ata = Pubkey::new_unique();

    let ix = Instruction::new_with_bytes(
        *program_id,
        &build_mine_data(),
        vec![
            AccountMeta::new(*miner, true),
            AccountMeta::new(miner_pda, false),
            AccountMeta::new(miner_ata, false),
            AccountMeta::new(*mining_slot_pda, false),
            AccountMeta::new(*winner_queue_pda, false),
            AccountMeta::new(*global_stats_pda, false),
            AccountMeta::new(*burn_tracker_pda, false),
            AccountMeta::new(*mint_pda, false),
            AccountMeta::new_readonly(*mint_auth_pda, false),
            AccountMeta::new_readonly(token_program_helper::ID, false),
            AccountMeta::new_readonly(system_program_id(), false),
            AccountMeta::new_readonly(sysvar::instructions::id(), false),
        ],
    );

    let r = mollusk.process_instruction(
        &ix,
        &[
            (*miner, funded_account(10_000_000_000)),
            (miner_pda, build_miner_account(program_id, miner)),
            (miner_ata, create_token_account(mint_pda, miner)),
            (*mining_slot_pda, mining_slot_acc),
            (*winner_queue_pda, winner_queue_acc),
            (*global_stats_pda, global_stats_acc),
            (*burn_tracker_pda, burn_tracker_acc),
            (*mint_pda, create_mint_account(mint_auth_pda)),
            (*mint_auth_pda, uninit_pda_account()),
            token_program_helper::keyed_account(),
            system_program_keyed(),
            (
                sysvar::instructions::id(),
                instructions_sysvar_account(program_id, &build_mine_data(), 12),
            ),
        ],
    );
    assert!(
        r.program_result.is_ok(),
        "mine_one_entry failed: {:?}",
        r.program_result
    );
    r.resulting_accounts
}

/// Helper: mine N entries from N different miners, return state and miner pubkeys.
pub fn mine_n_entries(
    program_id: &Pubkey,
    mollusk: &Mollusk,
    n: usize,
    mining_slot_pda: &Pubkey,
    mut mining_slot_acc: Account,
    winner_queue_pda: &Pubkey,
    mut winner_queue_acc: Account,
    global_stats_pda: &Pubkey,
    mut global_stats_acc: Account,
    burn_tracker_pda: &Pubkey,
    mut burn_tracker_acc: Account,
    mint_pda: &Pubkey,
    mint_auth_pda: &Pubkey,
) -> (Vec<(Pubkey, Account)>, Vec<Pubkey>) {
    let mut miners = Vec::new();
    let mut last_state = Vec::new();

    for _ in 0..n {
        let miner = Pubkey::new_unique();
        miners.push(miner);

        let state = mine_one_entry(
            program_id,
            mollusk,
            &miner,
            mining_slot_pda,
            mining_slot_acc.clone(),
            winner_queue_pda,
            winner_queue_acc.clone(),
            global_stats_pda,
            global_stats_acc.clone(),
            burn_tracker_pda,
            burn_tracker_acc.clone(),
            mint_pda,
            mint_auth_pda,
        );

        mining_slot_acc = get_account(&state, mining_slot_pda);
        winner_queue_acc = get_account(&state, winner_queue_pda);
        global_stats_acc = get_account(&state, global_stats_pda);
        burn_tracker_acc = get_account(&state, burn_tracker_pda);
        last_state = state;
    }

    (last_state, miners)
}

/// Build GlobalStatsPDA near an era boundary for testing halving.
pub fn build_global_stats_near_era_end(
    program_id: &Pubkey,
    genesis_slot: u64,
    current_slot: u64,
) -> (Pubkey, Account) {
    let (pda, _) = find_pda(&[GLOBAL_STATS_SEED], program_id);
    let mut data = vec![0u8; GLOBAL_STATS_SIZE];
    let (_, mint_auth_bump) = find_pda(&[MINT_AUTHORITY_SEED], program_id);
    data[gs::DISCRIMINATOR_OFFSET] = GLOBAL_STATS_DISC;
    data[gs::CURRENT_ERA_OFFSET] = 0; // era 0
    data[gs::MINT_AUTHORITY_BUMP_OFFSET] = mint_auth_bump;
    data[gs::TOTAL_MINTED_OFFSET..gs::TOTAL_MINTED_OFFSET + 8].copy_from_slice(&0u64.to_le_bytes());
    data[gs::LAST_RESOLVED_SLOT_OFFSET..gs::LAST_RESOLVED_SLOT_OFFSET + 8].copy_from_slice(&current_slot.to_le_bytes());
    data[gs::CURRENT_ERA_START_OFFSET..gs::CURRENT_ERA_START_OFFSET + 8].copy_from_slice(&genesis_slot.to_le_bytes());
    data[gs::CURRENT_REWARD_OFFSET..gs::CURRENT_REWARD_OFFSET + 8].copy_from_slice(&INITIAL_REWARD.to_le_bytes());
    data[gs::GENESIS_SLOT_OFFSET..gs::GENESIS_SLOT_OFFSET + 8].copy_from_slice(&genesis_slot.to_le_bytes());
    (pda, program_account_with_data(program_id, data))
}

/// Build init_winner_queue instruction and return (instruction, winner_queue_pda, global_stats_pda).
pub fn build_init_winner_queue_ix(
    program_id: &Pubkey,
    payer: &Pubkey,
) -> (Instruction, Pubkey, Pubkey) {
    let (winner_queue_pda, _) = find_pda(&[WINNER_QUEUE_SEED], program_id);
    let (global_stats_pda, _) = find_pda(&[GLOBAL_STATS_SEED], program_id);
    let ix = Instruction::new_with_bytes(
        *program_id,
        &[seam::constants::INIT_WINNER_QUEUE_TAG],
        vec![
            AccountMeta::new(*payer, true),
            AccountMeta::new(winner_queue_pda, false),
            AccountMeta::new_readonly(system_program_id(), false),
            AccountMeta::new_readonly(global_stats_pda, false),
        ],
    );
    (ix, winner_queue_pda, global_stats_pda)
}

pub fn mine_fast_instruction(
    program_id: &Pubkey,
    miner: &Pubkey,
    mining_slot_pda: &Pubkey,
) -> Instruction {
    Instruction::new_with_bytes(
        *program_id,
        &build_mine_fast_data(),
        vec![
            AccountMeta::new(*miner, true),                                // [0]
            AccountMeta::new(*mining_slot_pda, false),                     // [1]
            AccountMeta::new_readonly(sysvar::instructions::id(), false),  // [2]
        ],
    )
}
