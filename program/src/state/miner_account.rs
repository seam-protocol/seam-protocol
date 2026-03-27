//! # MinerAccountPDA -- Lifetime Stats Tracker Per Miner
//!
//! Each miner wallet has one `MinerAccountPDA` that accumulates lifetime
//! statistics: total earned, total claimed, win count, and the slot of
//! the most recent win. This account is created on the miner's first
//! interaction and updated exclusively during `claim()`.
//!
//! ## PDA Seeds
//!
//! `[b"miner", owner_pubkey]`
//!
//! ## Discriminator
//!
//! `0x01`
//!
//! ## Size
//!
//! 72 bytes total.
//!
//! ## Layout (whitepaper §5.5)
//!
//! | offset | size | field         | type     | notes                   |
//! |--------|------|---------------|----------|-------------------------|
//! | 0      | 1    | discriminator | u8       | 0x01                    |
//! | 1      | 1    | bump          | u8       | PDA bump seed           |
//! | 2      | 6    | _pad          |          | align to 8              |
//! | 8      | 32   | owner         | [u8; 32] | miner wallet pubkey     |
//! | 40     | 8    | total_earned  | u64      | lifetime SEAM won       |
//! | 48     | 8    | total_claimed | u64      | lifetime SEAM claimed   |
//! | 56     | 8    | last_win_slot | u64      | slot of most recent win |
//! | 64     | 4    | wins          | u32      | total win count         |
//! | 68     | 4    | _pad2         |          |                         |
//!
//! ## Write Timing
//!
//! ALL fields are written at `claim(slot)` time ONLY -- never at resolution
//! time. The resolver cannot write here because the winner's identity is
//! unknown at transaction submission time (whitepaper §5.5).
//!
//! ## Indexing
//!
//! `getProgramAccounts` filter:
//! `memcmp { offset: 0, bytes: [0x01] }` + `dataSize: 72`

use super::{
    read_pubkey, read_u32, read_u64, read_u8, write_pubkey, write_u32, write_u64, write_u8,
};
use crate::constants::{MINER_ACCOUNT_DISC, MINER_ACCOUNT_SIZE};

/// Total account size in bytes (72).
pub const SIZE: usize = MINER_ACCOUNT_SIZE;

/// Account discriminator byte (`0x01`), written at offset 0.
pub const DISCRIMINATOR: u8 = MINER_ACCOUNT_DISC;

/// Byte offset of the discriminator field (offset 0, 1 byte).
pub const DISCRIMINATOR_OFFSET: usize = 0;

/// Byte offset of the PDA bump seed (offset 1, 1 byte).
pub const BUMP_OFFSET: usize = 1;

/// Byte offset of the miner's wallet pubkey (offset 8, 32 bytes).
pub const OWNER_OFFSET: usize = 8;

/// Byte offset of the lifetime total SEAM earned (offset 40, 8 bytes, `u64`).
pub const TOTAL_EARNED_OFFSET: usize = 40;

/// Byte offset of the lifetime total SEAM claimed (offset 48, 8 bytes, `u64`).
pub const TOTAL_CLAIMED_OFFSET: usize = 48;

/// Byte offset of the slot of the most recent win (offset 56, 8 bytes, `u64`).
pub const LAST_WIN_SLOT_OFFSET: usize = 56;

/// Byte offset of the total win count (offset 64, 4 bytes, `u32`).
pub const WINS_OFFSET: usize = 64;

// ── Readers ─────────────────────────────────────────────────────────────────

/// Reads the discriminator byte from offset 0.
///
/// Returns `0x01` for a valid `MinerAccountPDA`.
#[inline(always)]
pub fn get_discriminator(data: &[u8]) -> u8 {
    read_u8(data, DISCRIMINATOR_OFFSET)
}

/// Reads the PDA bump seed from offset 1.
///
/// Stored at account creation so the bump does not need to be
/// re-derived on subsequent instructions.
#[inline(always)]
pub fn get_bump(data: &[u8]) -> u8 {
    read_u8(data, BUMP_OFFSET)
}

/// Reads the miner's 32-byte wallet pubkey from offset 8.
///
/// Returns a borrowed `&[u8]` slice. Used during `claim()` to verify
/// the claimer is the account owner.
#[inline(always)]
pub fn get_owner(data: &[u8]) -> &[u8] {
    read_pubkey(data, OWNER_OFFSET)
}

/// Reads the lifetime total SEAM earned (raw units) from offset 40.
///
/// Monotonically increasing. Incremented by the reward amount each
/// time the miner successfully claims a win.
#[inline(always)]
pub fn get_total_earned(data: &[u8]) -> u64 {
    read_u64(data, TOTAL_EARNED_OFFSET)
}

/// Reads the lifetime total SEAM claimed (raw units) from offset 48.
///
/// Tracks the cumulative amount actually transferred to the miner's
/// token account via `MintTo` CPIs.
#[inline(always)]
pub fn get_total_claimed(data: &[u8]) -> u64 {
    read_u64(data, TOTAL_CLAIMED_OFFSET)
}

/// Reads the slot number of the miner's most recent win from offset 56.
///
/// Updated during `claim()`. A value of 0 indicates no wins yet.
#[inline(always)]
pub fn get_last_win_slot(data: &[u8]) -> u64 {
    read_u64(data, LAST_WIN_SLOT_OFFSET)
}

/// Reads the total win count from offset 64.
///
/// Monotonically increasing `u32`. Incremented by 1 for each
/// successful `claim()`.
#[inline(always)]
pub fn get_wins(data: &[u8]) -> u32 {
    read_u32(data, WINS_OFFSET)
}

// ── Writers ─────────────────────────────────────────────────────────────────

/// Writes the discriminator byte (`0x01`) at offset 0.
///
/// Called once during account initialization via [`initialize`].
#[inline(always)]
pub fn set_discriminator(data: &mut [u8]) {
    write_u8(data, DISCRIMINATOR_OFFSET, DISCRIMINATOR);
}

/// Writes the PDA bump seed at offset 1.
///
/// Set once during account initialization. Never changed afterward.
#[inline(always)]
pub fn set_bump(data: &mut [u8], val: u8) {
    write_u8(data, BUMP_OFFSET, val);
}

/// Writes the miner's 32-byte wallet pubkey at offset 8.
///
/// Set once during account initialization via [`initialize`].
#[inline(always)]
pub fn set_owner(data: &mut [u8], pubkey: &[u8]) {
    write_pubkey(data, OWNER_OFFSET, pubkey);
}

/// Writes the lifetime total SEAM earned at offset 40.
///
/// Updated during `claim()` by adding the new reward amount to
/// the existing value.
#[inline(always)]
pub fn set_total_earned(data: &mut [u8], val: u64) {
    write_u64(data, TOTAL_EARNED_OFFSET, val);
}

/// Writes the lifetime total SEAM claimed at offset 48.
///
/// Updated during `claim()` after a successful `MintTo` CPI.
#[inline(always)]
pub fn set_total_claimed(data: &mut [u8], val: u64) {
    write_u64(data, TOTAL_CLAIMED_OFFSET, val);
}

/// Writes the slot of the most recent win at offset 56.
///
/// Updated during `claim()` to record which slot the miner just won.
#[inline(always)]
pub fn set_last_win_slot(data: &mut [u8], val: u64) {
    write_u64(data, LAST_WIN_SLOT_OFFSET, val);
}

/// Writes the total win count at offset 64.
///
/// Incremented by 1 during each successful `claim()`.
#[inline(always)]
pub fn set_wins(data: &mut [u8], val: u32) {
    write_u32(data, WINS_OFFSET, val);
}

/// Initializes a new `MinerAccountPDA` with default values.
///
/// Sets:
/// - `discriminator` to `0x01`
/// - `bump` to the provided PDA bump seed
/// - `owner` to the miner's wallet pubkey
/// - `total_earned`, `total_claimed`, `last_win_slot` to `0`
/// - `wins` to `0`
///
/// Called once when the miner account is first created. All counters
/// start at zero and are updated exclusively during `claim()`.
pub fn initialize(data: &mut [u8], bump: u8, owner_pubkey: &[u8]) {
    set_discriminator(data);
    set_bump(data, bump);
    set_owner(data, owner_pubkey);
    set_total_earned(data, 0);
    set_total_claimed(data, 0);
    set_last_win_slot(data, 0);
    set_wins(data, 0);
}
