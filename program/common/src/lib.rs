//! # SEAM Protocol — Shared Constants
//!
//! Single source of truth for all protocol constants, PDA seeds, instruction
//! tags, account discriminators, and deployment configuration. Used by both
//! the on-chain program and CLI tools.
//!
//! **Why a separate crate?** The on-chain program uses Pinocchio (BPF target)
//! and the CLI uses solana-sdk (native target). Neither can depend on the
//! other without pulling in incompatible dependencies. This crate has zero
//! dependencies and compiles for both targets.
//!
//! No feature flags — all constants are compile-time fixed.

#![no_std]

// ═════════════════════════════════════════════════════════════════════════════
// Tokenomics
// ═════════════════════════════════════════════════════════════════════════════

/// Slots per halving era (~1 year at 400ms/slot).
///
/// Canonical: whitepaper §4.1. Computed as 216,000 slots/day × 365 days.
/// The halving schedule is slot-count-based — year descriptions are approximations.
pub const SLOTS_PER_ERA: u64 = 78_840_000;

/// Initial reward per slot in raw units (50 SEAM × 10^6 decimals).
///
/// u64 safety: 21B × 10^6 = 21 × 10^15, well within u64 max (18.4 × 10^18).
pub const INITIAL_REWARD: u64 = 50_000_000;

/// Token decimals. **MUST be 6** — 9 would overflow u64 at max supply.
pub const TOKEN_DECIMALS: u8 = 6;

/// SPL Token mint account size (bytes). Well-known constant.
pub const MINT_SIZE: u64 = 82;

// ═════════════════════════════════════════════════════════════════════════════
// Ring Buffer
// ═════════════════════════════════════════════════════════════════════════════

/// Initial number of WinnerRecord slots in the ring buffer.
///
/// Sized to fit within the 10KB CPI CreateAccount limit (10,240 bytes).
/// 182 records × 56 bytes + 24 header = 10,216 bytes.
/// Claim window: 182 slots × 400ms = ~73 seconds.
/// Claims use O(1) lookup: `ring_index = slot % capacity`.
///
/// The buffer is permissionlessly expandable via `expand_winner_queue()`
/// up to `WINNER_QUEUE_MAX_CAPACITY` (9,000 records).
pub const WINNER_QUEUE_SIZE: u32 = 182;

/// Maximum WinnerQueuePDA capacity (~1 hour claim window at 400ms slots).
/// 9,000 slots × 0.4s = 3,600 seconds = 1 hour.
pub const WINNER_QUEUE_MAX_CAPACITY: u32 = 9_000;

// ═════════════════════════════════════════════════════════════════════════════
// MiningSlotPDA
// ═════════════════════════════════════════════════════════════════════════════

/// Initial entries at deployment. Sized so that MiningSlotPDA + all other
/// init() accounts fit within the 10KB CPI CreateAccount limit.
/// 309 entries × 32 + 32 header = 9,920 bytes.
///
/// Buffer is permissionlessly expandable via `expand_buffer()` up to 327,679
/// entries (10 MiB Solana account limit).
pub const INITIAL_MAX_ENTRIES: u32 = 309;

/// Size of each mining entry (bytes): just the 32-byte pubkey.
///
/// Array position IS the counter index — no separate field stored.
pub const ENTRY_SIZE: usize = 32;

/// MiningSlotPDA header size (bytes).
///
/// Includes `max_entries` field for expandable buffer tracking.
pub const MINING_SLOT_HEADER_SIZE: usize = 32;

/// Maximum bytes per realloc call (Solana runtime limit).
pub const MAX_PERMITTED_DATA_INCREASE: usize = 10_240;

/// Absolute maximum account size (Solana 10 MiB limit).
pub const MAX_PERMITTED_DATA_LENGTH: usize = 10 * 1024 * 1024;

/// Maximum possible entries: (10,485,760 - 32) / 32 = 327,679.
pub const ABSOLUTE_MAX_ENTRIES: u32 =
    ((MAX_PERMITTED_DATA_LENGTH - MINING_SLOT_HEADER_SIZE) / ENTRY_SIZE) as u32;

/// Entries added per `expand_buffer()` call: 10,240 / 32 = 320.
pub const ENTRIES_PER_EXPANSION: u32 = (MAX_PERMITTED_DATA_INCREASE / ENTRY_SIZE) as u32;

// ═════════════════════════════════════════════════════════════════════════════
// WinnerQueuePDA
// ═════════════════════════════════════════════════════════════════════════════

/// Size of each WinnerRecord: 8 (slot) + 32 (pubkey) + 8 (amount) + 1 (claimed) + 7 (pad) = 56.
pub const WINNER_RECORD_SIZE: usize = 56;

/// WinnerQueuePDA header size (bytes).
pub const WINNER_QUEUE_HEADER_SIZE: usize = 24;

// ═════════════════════════════════════════════════════════════════════════════
// Reward Splits
// ═════════════════════════════════════════════════════════════════════════════

/// Resolver receives 30% of slot reward via MintTo during resolution.
pub const RESOLVER_SHARE_NUM: u64 = 30;
/// Denominator for resolver share fraction (30/100 = 30%).
pub const RESOLVER_SHARE_DEN: u64 = 100;

/// `claim_on_behalf` bounty: 5% of winner share.
///
/// Winner always gets rounding benefit: `winner_net = amount - bounty`.
pub const CLAIM_BOUNTY_NUM: u64 = 5;
/// Denominator for claim bounty fraction (5/100 = 5%).
pub const CLAIM_BOUNTY_DEN: u64 = 100;

// ═════════════════════════════════════════════════════════════════════════════
// Instruction Tags
// ═════════════════════════════════════════════════════════════════════════════
//
// Single byte at `instruction_data[0]` selects the instruction.
// The anti-exploit check scans for both MINE_TAG and MINE_FAST_TAG by value.

/// Instruction tag for `mine()` -- record mining entry + self-resolve.
pub const MINE_TAG: u8 = 0x00;
/// Instruction tag for `resolve()` -- standalone resolution for bots.
pub const RESOLVE_TAG: u8 = 0x01;
/// Instruction tag for `claim()` -- winner self-claim.
pub const CLAIM_TAG: u8 = 0x02;
/// Instruction tag for `claim_on_behalf()` -- third-party claim with 5% bounty.
pub const CLAIM_ON_BEHALF_TAG: u8 = 0x03;
/// Instruction tag for `expand_buffer()` -- permissionless MiningSlotPDA expansion.
pub const EXPAND_BUFFER_TAG: u8 = 0x04;
/// Instruction tag for `mine_fast()` -- optimistic same-slot mine.
pub const MINE_FAST_TAG: u8 = 0x05;
/// Instruction tag for `expand_winner_queue()` -- permissionless WinnerQueuePDA expansion.
pub const EXPAND_WINNER_QUEUE_TAG: u8 = 0x06;
/// Instruction tag for `sweep_mint_lamports()` -- permissionless excess SOL recovery from mint.
pub const SWEEP_MINT_LAMPORTS_TAG: u8 = 0x07;
/// Instruction tag for `init()` -- one-time protocol initialization.
pub const INIT_TAG: u8 = 0xFF;
/// Instruction tag for `init_winner_queue()` -- create WinnerQueuePDA (post-init).
pub const INIT_WINNER_QUEUE_TAG: u8 = 0xFE;

// ═════════════════════════════════════════════════════════════════════════════
// Account Discriminators
// ═════════════════════════════════════════════════════════════════════════════
//
// Single byte at offset 0 of every program-owned account.
// Six account types, 0x01–0x06.

/// Account discriminator for MinerAccountPDA (offset 0).
pub const MINER_ACCOUNT_DISC: u8 = 0x01;
/// Account discriminator for MiningSlotPDA (offset 0).
pub const MINING_SLOT_DISC: u8 = 0x02;
/// Account discriminator for GlobalStatsPDA (offset 0).
pub const GLOBAL_STATS_DISC: u8 = 0x03;
/// Account discriminator for WinnerQueuePDA (offset 0).
pub const WINNER_QUEUE_DISC: u8 = 0x04;
/// Account discriminator for BurnTrackerPDA (offset 0).
pub const BURN_TRACKER_DISC: u8 = 0x05;
/// Account discriminator for GenesisPDA (offset 0).
pub const GENESIS_DISC: u8 = 0x06;

// ═════════════════════════════════════════════════════════════════════════════
// PDA Seeds
// ═════════════════════════════════════════════════════════════════════════════

/// PDA seed for MinerAccountPDA: `[b"miner", owner_pubkey]`.
pub const MINER_SEED: &[u8] = b"miner";
/// PDA seed for MiningSlotPDA: `[b"mining_slot"]`.
pub const MINING_SLOT_SEED: &[u8] = b"mining_slot";
/// PDA seed for GlobalStatsPDA: `[b"global_stats"]`.
pub const GLOBAL_STATS_SEED: &[u8] = b"global_stats";
/// PDA seed for WinnerQueuePDA: `[b"winner_queue"]`.
pub const WINNER_QUEUE_SEED: &[u8] = b"winner_queue";
/// PDA seed for BurnTrackerPDA: `[b"burn_tracker"]`.
pub const BURN_TRACKER_SEED: &[u8] = b"burn_tracker";
/// PDA seed for the mint authority signing PDA: `[b"mint_authority"]`.
pub const MINT_AUTHORITY_SEED: &[u8] = b"mint_authority";
/// PDA seed for GenesisPDA: `[b"genesis"]`.
pub const GENESIS_SEED: &[u8] = b"genesis";
/// PDA seed for Metaplex metadata account derivation.
pub const METADATA_SEED: &[u8] = b"metadata";

// ═════════════════════════════════════════════════════════════════════════════
// Account Sizes (bytes)
// ═════════════════════════════════════════════════════════════════════════════

/// MinerAccountPDA total size in bytes.
pub const MINER_ACCOUNT_SIZE: usize = 72;
/// GlobalStatsPDA total size in bytes.
pub const GLOBAL_STATS_SIZE: usize = 48;
/// BurnTrackerPDA total size in bytes.
pub const BURN_TRACKER_SIZE: usize = 16;
/// GenesisPDA total size in bytes.
pub const GENESIS_SIZE: usize = 152;

/// MiningSlotPDA initial total: header + 309 entries × 32 bytes = 9,920.
pub const MINING_SLOT_INITIAL_SIZE: usize =
    MINING_SLOT_HEADER_SIZE + (INITIAL_MAX_ENTRIES as usize * ENTRY_SIZE);

/// WinnerQueuePDA initial total: header + 182 records × 56 bytes = 10,216.
pub const WINNER_QUEUE_SIZE_BYTES: usize =
    WINNER_QUEUE_HEADER_SIZE + (WINNER_QUEUE_SIZE as usize * WINNER_RECORD_SIZE);

// ═════════════════════════════════════════════════════════════════════════════
// Anti-Exploit
// ═════════════════════════════════════════════════════════════════════════════

/// Stack depth of a transaction-level instruction (not called via CPI).
/// CPI calls arrive at depth ≥ 2.
pub const TRANSACTION_LEVEL_STACK_HEIGHT: u64 = 1;

// ═════════════════════════════════════════════════════════════════════════════
// Genesis Message
// ═════════════════════════════════════════════════════════════════════════════

/// UTF-8 with em dashes (U+2014 = 0xE2 0x80 0x94).
/// Same message for both mainnet and devnet — the genesis record is permanent.
pub const GENESIS_MESSAGE: &[u8] =
    b"SEAM genesis \xe2\x80\x94 SIMD-0266 passed \xe2\x80\x94 Mine the seam";

/// GenesisPDA message field capacity (bytes). Null-padded.
pub const GENESIS_MESSAGE_CAPACITY: usize = 128;

// ═════════════════════════════════════════════════════════════════════════════
// Halving Safety
// ═════════════════════════════════════════════════════════════════════════════

/// Maximum era number. At 6 decimals, `current_reward` reaches 0 at ~era 26
/// (50_000_000 >> 26 = 0). Capped at 30 for loop safety in `handle_skipped_and_era`.
pub const MAX_ERA: u8 = 30;

// ═════════════════════════════════════════════════════════════════════════════
// Token Metadata & Deployment
// ═════════════════════════════════════════════════════════════════════════════

/// Vanity seed for the mint PDA.
/// Program SEAMoEpc4YkQM8cajQnWT85NMx3AajQW5dPNJKkoDfM → mint SEAMyeZBEyqv4qfgpFVyA9YJA8NhdEX1DujxbCqVxq6
pub const VANITY_SEED: &[u8] = b"B3dme";

/// Token name shown in wallets and explorers.
pub const TOKEN_NAME: &str = "SEAM";

/// Token ticker symbol.
pub const TOKEN_SYMBOL: &str = "SEAM";

/// URI to off-chain JSON metadata (logo, description, links).
pub const TOKEN_URI: &str = "https://static.seamprotocol.xyz/metadata.json";

/// Memo message logged during `init()` via SPL Memo CPI.
pub const MEMO_MESSAGE: &[u8] = b"SEAM Protocol initialized \xe2\x80\x94 Mine the seam. 774a32d58c388364dcbd6603c5f96b17 30d8e4ac723b466fb68e7894e59808d7";

/// Deployer pubkey — only this address can call `init()`.
/// Deployer: `aditkhd6qys6APRpp3xWadAMkn7YvPrphwNmBkRCrA5`
pub const DEPLOYER_PUBKEY: [u8; 32] = [
    0x08, 0x9d, 0xb0, 0x4f, 0xa0, 0xe6, 0xfd, 0x71, 0xe0, 0x87, 0xf7, 0x4b, 0x7d, 0xc2, 0xe8, 0x10,
    0x79, 0x89, 0x78, 0x18, 0x84, 0x7a, 0x7e, 0x13, 0x6c, 0x0f, 0x7b, 0x62, 0xaa, 0xf1, 0xc6, 0x8a,
];

// ═════════════════════════════════════════════════════════════════════════════
// External Program IDs (raw bytes for framework-agnostic use)
// ═════════════════════════════════════════════════════════════════════════════

/// Metaplex Token Metadata: `metaqbxxUerdq28cj1RbAWkYQm3ybzjb6a8bt518x1s`
pub const METAPLEX_METADATA_PROGRAM_ID: [u8; 32] = [
    0x0b, 0x70, 0x65, 0xb1, 0xe3, 0xd1, 0x7c, 0x45, 0x38, 0x9d, 0x52, 0x7f, 0x6b, 0x04, 0xc3, 0xcd,
    0x58, 0xb8, 0x6c, 0x73, 0x1a, 0xa0, 0xfd, 0xb5, 0x49, 0xb6, 0xd1, 0xbc, 0x03, 0xf8, 0x29, 0x46,
];

/// SPL Memo v2: `MemoSq4gqABAXKb96qnH8TysNcWxMyWCqXgDLGmfcHr`
pub const MEMO_PROGRAM_ID: [u8; 32] = [
    0x05, 0x4a, 0x53, 0x5a, 0x99, 0x29, 0x21, 0x06, 0x4d, 0x24, 0xe8, 0x71, 0x60, 0xda, 0x38, 0x7c,
    0x7c, 0x35, 0xb5, 0xdd, 0xbc, 0x92, 0xbb, 0x81, 0xe4, 0x1f, 0xa8, 0x40, 0x41, 0x05, 0x44, 0x8d,
];

/// Metaplex `CreateMetadataAccountV3` instruction discriminator.
pub const CREATE_METADATA_IX_DISC: u8 = 33;

/// Metaplex `UpdateMetadataAccountV2` instruction discriminator.
pub const UPDATE_METADATA_IX_DISC: u8 = 15;

