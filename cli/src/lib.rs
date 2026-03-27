//! # SEAM Protocol CLI — Shared Helpers
//!
//! PDA derivation, instruction builders, and ATA helpers for the CLI tools.
//! All protocol constants are imported from `seam-common` — the single source
//! of truth shared with the on-chain program.

use solana_sdk::{
    instruction::{AccountMeta, Instruction},
    pubkey::Pubkey,
};

// Re-export all protocol constants from the shared crate.
pub use seam_common::*;

/// Mainnet program ID. Used as default for CLI tools.
pub const DEFAULT_PROGRAM_ID: &str = "SEAMoEpc4YkQM8cajQnWT85NMx3AajQW5dPNJKkoDfM";

// ═════════════════════════════════════════════════════════════════════════════
// External Program IDs (Pubkey format for solana-sdk)
// ═════════════════════════════════════════════════════════════════════════════

pub const TOKEN_PROGRAM_ID: Pubkey =
    solana_sdk::pubkey!("TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA");

pub const METAPLEX_PROGRAM_ID: Pubkey =
    solana_sdk::pubkey!("metaqbxxUerdq28cj1RbAWkYQm3ybzjb6a8bt518x1s");

pub const MEMO_PROGRAM_PUBKEY: Pubkey =
    solana_sdk::pubkey!("MemoSq4gqABAXKb96qnH8TysNcWxMyWCqXgDLGmfcHr");

pub const SYSTEM_PROGRAM_ID: Pubkey = solana_sdk::pubkey!("11111111111111111111111111111111");

pub const SYSVAR_INSTRUCTIONS_ID: Pubkey =
    solana_sdk::pubkey!("Sysvar1nstructions1111111111111111111111111");

pub const ASSOCIATED_TOKEN_PROGRAM_ID: Pubkey =
    solana_sdk::pubkey!("ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL");

// ═════════════════════════════════════════════════════════════════════════════
// PDA Derivation
// ═════════════════════════════════════════════════════════════════════════════

/// All protocol PDAs derived from the program ID.
pub struct SeamPDAs {
    pub mint: Pubkey,
    pub mint_authority: Pubkey,
    pub global_stats: Pubkey,
    pub mining_slot: Pubkey,
    pub winner_queue: Pubkey,
    pub burn_tracker: Pubkey,
    pub genesis: Pubkey,
    pub metadata: Pubkey,
}

impl SeamPDAs {
    /// Derive all protocol PDAs from the program ID.
    pub fn derive(program_id: &Pubkey) -> Self {
        let (mint, _) = Pubkey::find_program_address(&[VANITY_SEED], program_id);
        let (mint_authority, _) = Pubkey::find_program_address(&[MINT_AUTHORITY_SEED], program_id);
        let (global_stats, _) = Pubkey::find_program_address(&[GLOBAL_STATS_SEED], program_id);
        let (mining_slot, _) = Pubkey::find_program_address(&[MINING_SLOT_SEED], program_id);
        let (winner_queue, _) = Pubkey::find_program_address(&[WINNER_QUEUE_SEED], program_id);
        let (burn_tracker, _) = Pubkey::find_program_address(&[BURN_TRACKER_SEED], program_id);
        let (genesis, _) = Pubkey::find_program_address(&[GENESIS_SEED], program_id);
        let (metadata, _) = Pubkey::find_program_address(
            &[METADATA_SEED, METAPLEX_PROGRAM_ID.as_ref(), mint.as_ref()],
            &METAPLEX_PROGRAM_ID,
        );

        Self {
            mint,
            mint_authority,
            global_stats,
            mining_slot,
            winner_queue,
            burn_tracker,
            genesis,
            metadata,
        }
    }

    /// Derive a miner's MinerAccountPDA.
    pub fn derive_miner(program_id: &Pubkey, wallet: &Pubkey) -> Pubkey {
        let (pda, _) = Pubkey::find_program_address(&[MINER_SEED, wallet.as_ref()], program_id);
        pda
    }
}

// ═════════════════════════════════════════════════════════════════════════════
// ATA Helpers
// ═════════════════════════════════════════════════════════════════════════════
//
// Built manually to avoid the heavy spl-associated-token-account dependency
// which has deep transitive conflicts with solana-sdk v3.

/// Derive the Associated Token Account address for a wallet + mint pair.
pub fn get_associated_token_address(wallet: &Pubkey, mint: &Pubkey) -> Pubkey {
    let (ata, _) = Pubkey::find_program_address(
        &[wallet.as_ref(), TOKEN_PROGRAM_ID.as_ref(), mint.as_ref()],
        &ASSOCIATED_TOKEN_PROGRAM_ID,
    );
    ata
}

/// Build the instruction to create an Associated Token Account.
pub fn create_associated_token_account_instruction(
    payer: &Pubkey,
    wallet: &Pubkey,
    mint: &Pubkey,
) -> Instruction {
    let ata = get_associated_token_address(wallet, mint);
    Instruction::new_with_bytes(
        ASSOCIATED_TOKEN_PROGRAM_ID,
        &[],
        vec![
            AccountMeta::new(*payer, true),
            AccountMeta::new(ata, false),
            AccountMeta::new_readonly(*wallet, false),
            AccountMeta::new_readonly(*mint, false),
            AccountMeta::new_readonly(SYSTEM_PROGRAM_ID, false),
            AccountMeta::new_readonly(TOKEN_PROGRAM_ID, false),
        ],
    )
}

// ═════════════════════════════════════════════════════════════════════════════
// Instruction Builders
// ═════════════════════════════════════════════════════════════════════════════

/// Build the `init()` instruction. Requires 12 accounts.
///
/// Creates all accounts EXCEPT WinnerQueuePDA (which needs its own
/// instruction due to the 10KB CPI CreateAccount limit).
///
/// Instruction data: `[0xFF]` — all config hardcoded in program constants.
pub fn build_init_instruction(program_id: &Pubkey, payer: &Pubkey, pdas: &SeamPDAs) -> Instruction {
    Instruction::new_with_bytes(
        *program_id,
        &[INIT_TAG],
        vec![
            AccountMeta::new(*payer, true),                            // [0]  payer/deployer
            AccountMeta::new(pdas.mint, false),                        // [1]  mint_pda
            AccountMeta::new_readonly(pdas.mint_authority, false),      // [2]  mint_authority_pda
            AccountMeta::new(pdas.global_stats, false),                // [3]  global_stats_pda
            AccountMeta::new(pdas.mining_slot, false),                 // [4]  mining_slot_pda
            AccountMeta::new(pdas.burn_tracker, false),                // [5]  burn_tracker_pda
            AccountMeta::new(pdas.genesis, false),                     // [6]  genesis_pda
            AccountMeta::new_readonly(TOKEN_PROGRAM_ID, false),        // [7]  token_program
            AccountMeta::new_readonly(SYSTEM_PROGRAM_ID, false),       // [8]  system_program
            AccountMeta::new(pdas.metadata, false),                    // [9]  metadata_pda
            AccountMeta::new_readonly(METAPLEX_PROGRAM_ID, false),     // [10] metaplex_program
            AccountMeta::new_readonly(MEMO_PROGRAM_PUBKEY, false),     // [11] memo_program
        ],
    )
}

/// Build the `init_winner_queue()` instruction. Requires 4 accounts.
///
/// Must be called after `init()` to create the WinnerQueuePDA.
/// Separated due to the 10KB CPI CreateAccount limit.
///
/// Instruction data: `[0xFE]`.
pub fn build_init_winner_queue_instruction(
    program_id: &Pubkey,
    payer: &Pubkey,
    pdas: &SeamPDAs,
) -> Instruction {
    Instruction::new_with_bytes(
        *program_id,
        &[INIT_WINNER_QUEUE_TAG],
        vec![
            AccountMeta::new(*payer, true),                            // [0]
            AccountMeta::new(pdas.winner_queue, false),                // [1]
            AccountMeta::new_readonly(SYSTEM_PROGRAM_ID, false),       // [2]
            AccountMeta::new_readonly(pdas.global_stats, false),       // [3]
        ],
    )
}

/// Build the `mine()` instruction. Requires 12 accounts.
///
/// Instruction data: `[0x00]` — no arguments.
pub fn build_mine_instruction(
    program_id: &Pubkey,
    miner: &Pubkey,
    miner_ata: &Pubkey,
    pdas: &SeamPDAs,
) -> Instruction {
    let miner_pda = SeamPDAs::derive_miner(program_id, miner);
    Instruction::new_with_bytes(
        *program_id,
        &[MINE_TAG],
        vec![
            AccountMeta::new(*miner, true),                        // [0]  caller
            AccountMeta::new(miner_pda, false),                    // [1]  caller_miner_pda
            AccountMeta::new(*miner_ata, false),                   // [2]  caller_ata
            AccountMeta::new(pdas.mining_slot, false),             // [3]  mining_slot_pda
            AccountMeta::new(pdas.winner_queue, false),            // [4]  winner_queue_pda
            AccountMeta::new(pdas.global_stats, false),            // [5]  global_stats_pda
            AccountMeta::new(pdas.burn_tracker, false),            // [6]  burn_tracker_pda
            AccountMeta::new(pdas.mint, false),                    // [7]  mint
            AccountMeta::new_readonly(pdas.mint_authority, false), // [8]  mint_authority_pda
            AccountMeta::new_readonly(TOKEN_PROGRAM_ID, false),    // [9]  token_program
            AccountMeta::new_readonly(SYSTEM_PROGRAM_ID, false),   // [10] system_program
            AccountMeta::new_readonly(SYSVAR_INSTRUCTIONS_ID, false), // [11] instructions_sysvar
        ],
    )
}

/// Build the standalone `resolve()` instruction. Requires 10 accounts.
///
/// Resolves the pending slot without writing a mining entry. The resolver
/// earns 30% of the slot reward. Leaves MiningSlotPDA in IDLE state
/// (entry_count=0) — required for expand_buffer().
///
/// Instruction data: `[0x01]`.
pub fn build_resolve_instruction(
    program_id: &Pubkey,
    resolver: &Pubkey,
    resolver_ata: &Pubkey,
    pdas: &SeamPDAs,
) -> Instruction {
    Instruction::new_with_bytes(
        *program_id,
        &[RESOLVE_TAG],
        vec![
            AccountMeta::new(*resolver, true),                       // [0]  caller
            AccountMeta::new(*resolver_ata, false),                  // [1]  caller_ata
            AccountMeta::new(pdas.mining_slot, false),               // [2]  mining_slot_pda
            AccountMeta::new(pdas.winner_queue, false),              // [3]  winner_queue_pda
            AccountMeta::new(pdas.global_stats, false),              // [4]  global_stats_pda
            AccountMeta::new(pdas.burn_tracker, false),              // [5]  burn_tracker_pda
            AccountMeta::new(pdas.mint, false),                      // [6]  mint
            AccountMeta::new_readonly(pdas.mint_authority, false),   // [7]  mint_authority_pda
            AccountMeta::new_readonly(TOKEN_PROGRAM_ID, false),      // [8]  token_program
            AccountMeta::new_readonly(SYSVAR_INSTRUCTIONS_ID, false), // [9] instructions_sysvar
        ],
    )
}

/// Build the `mine_fast()` instruction. Requires 3 accounts.
///
/// Same-slot optimistic mine. Fails if slot changed — retry with full mine().
/// Saves ~300 CU vs full mine() by parsing fewer accounts.
/// First-time miners must use full mine() to create their MinerAccountPDA.
///
/// Instruction data: `[0x05]` — no arguments.
pub fn build_mine_fast_instruction(
    program_id: &Pubkey,
    miner: &Pubkey,
    pdas: &SeamPDAs,
) -> Instruction {
    Instruction::new_with_bytes(
        *program_id,
        &[MINE_FAST_TAG],
        vec![
            AccountMeta::new(*miner, true),                            // [0] caller
            AccountMeta::new(pdas.mining_slot, false),                 // [1] mining_slot_pda
            AccountMeta::new_readonly(SYSVAR_INSTRUCTIONS_ID, false),  // [2] instructions_sysvar
        ],
    )
}

/// Build the `claim()` instruction. Requires 8 accounts.
///
/// Instruction data: `[0x02, slot_le_bytes(8)]`.
pub fn build_claim_instruction(
    program_id: &Pubkey,
    winner: &Pubkey,
    winner_ata: &Pubkey,
    slot: u64,
    pdas: &SeamPDAs,
) -> Instruction {
    let winner_pda = SeamPDAs::derive_miner(program_id, winner);
    let mut data = vec![CLAIM_TAG];
    data.extend_from_slice(&slot.to_le_bytes());

    Instruction::new_with_bytes(
        *program_id,
        &data,
        vec![
            AccountMeta::new(*winner, true),                       // [0]
            AccountMeta::new(winner_pda, false),                   // [1]
            AccountMeta::new(*winner_ata, false),                  // [2]
            AccountMeta::new(pdas.winner_queue, false),            // [3]
            AccountMeta::new(pdas.mint, false),                    // [4]
            AccountMeta::new_readonly(pdas.mint_authority, false), // [5]
            AccountMeta::new_readonly(TOKEN_PROGRAM_ID, false),    // [6]
            AccountMeta::new(pdas.global_stats, false),            // [7]
        ],
    )
}

/// Build the `claim_on_behalf()` instruction. Requires 9 accounts.
///
/// Claims a slot reward on behalf of the winner. Caller earns 5% bounty,
/// winner receives 95%. Idempotent — already-claimed slots are no-ops.
///
/// Instruction data: `[0x03, slot_le_bytes(8)]`.
pub fn build_claim_on_behalf_instruction(
    program_id: &Pubkey,
    caller: &Pubkey,
    winner: &Pubkey,
    winner_ata: &Pubkey,
    caller_ata: &Pubkey,
    slot: u64,
    pdas: &SeamPDAs,
) -> Instruction {
    let winner_pda = SeamPDAs::derive_miner(program_id, winner);
    let mut data = vec![CLAIM_ON_BEHALF_TAG];
    data.extend_from_slice(&slot.to_le_bytes());

    Instruction::new_with_bytes(
        *program_id,
        &data,
        vec![
            AccountMeta::new(*caller, true),                       // [0] caller (bot)
            AccountMeta::new(winner_pda, false),                   // [1] winner_miner_pda
            AccountMeta::new(*winner_ata, false),                  // [2] winner_ata
            AccountMeta::new(*caller_ata, false),                  // [3] caller_ata (bounty)
            AccountMeta::new(pdas.winner_queue, false),            // [4]
            AccountMeta::new(pdas.mint, false),                    // [5]
            AccountMeta::new_readonly(pdas.mint_authority, false), // [6]
            AccountMeta::new_readonly(TOKEN_PROGRAM_ID, false),    // [7]
            AccountMeta::new(pdas.global_stats, false),            // [8]
        ],
    )
}

/// Build the `expand_buffer()` instruction. Requires 3 accounts.
///
/// Instruction data: `[0x04]`.
pub fn build_expand_buffer_instruction(
    program_id: &Pubkey,
    payer: &Pubkey,
    pdas: &SeamPDAs,
) -> Instruction {
    Instruction::new_with_bytes(
        *program_id,
        &[EXPAND_BUFFER_TAG],
        vec![
            AccountMeta::new(*payer, true),                      // [0]
            AccountMeta::new(pdas.mining_slot, false),           // [1]
            AccountMeta::new_readonly(SYSTEM_PROGRAM_ID, false), // [2]
        ],
    )
}

/// Build the `expand_winner_queue()` instruction. Requires 3 accounts.
///
/// Permissionlessly expands the WinnerQueuePDA ring buffer up to
/// `WINNER_QUEUE_MAX_CAPACITY` (9,000 records = ~1 hour claim window).
///
/// Instruction data: `[0x06]`.
pub fn build_expand_winner_queue_instruction(
    program_id: &Pubkey,
    payer: &Pubkey,
    pdas: &SeamPDAs,
) -> Instruction {
    Instruction::new_with_bytes(
        *program_id,
        &[EXPAND_WINNER_QUEUE_TAG],
        vec![
            AccountMeta::new(*payer, true),                      // [0]
            AccountMeta::new(pdas.winner_queue, false),          // [1]
            AccountMeta::new_readonly(SYSTEM_PROGRAM_ID, false), // [2]
        ],
    )
}

/// Build the `sweep_mint_lamports()` instruction. Requires 6 accounts.
///
/// Permissionless recovery of excess lamports from the SEAM mint account.
/// Caller receives the excess SOL. Bots are incentivized to monitor and sweep.
///
/// Instruction data: `[0x07]`.
pub fn build_sweep_mint_lamports_instruction(
    program_id: &Pubkey,
    caller: &Pubkey,
    destination: &Pubkey,
    pdas: &SeamPDAs,
) -> Instruction {
    Instruction::new_with_bytes(
        *program_id,
        &[SWEEP_MINT_LAMPORTS_TAG],
        vec![
            AccountMeta::new(*caller, true),                       // [0] caller
            AccountMeta::new(pdas.mint, false),                    // [1] mint
            AccountMeta::new(*destination, false),                 // [2] destination
            AccountMeta::new_readonly(pdas.mint_authority, false), // [3] mint_authority_pda
            AccountMeta::new_readonly(pdas.global_stats, false),   // [4] global_stats_pda
            AccountMeta::new_readonly(TOKEN_PROGRAM_ID, false),    // [5] token_program
        ],
    )
}
