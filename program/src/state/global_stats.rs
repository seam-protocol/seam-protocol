//! # GlobalStatsPDA -- Protocol-Wide Configuration and Counters
//!
//! The `GlobalStatsPDA` is a singleton account that stores protocol-level
//! configuration and cumulative counters for the SEAM mining protocol.
//!
//! ## PDA Seeds
//!
//! `[b"global_stats"]`
//!
//! ## Discriminator
//!
//! `0x03`
//!
//! ## Size
//!
//! 48 bytes total.
//!
//! ## Layout (whitepaper §5.6)
//!
//! | offset | size | field               | type | notes                                  |
//! |--------|------|---------------------|------|----------------------------------------|
//! | 0      | 1    | discriminator       | u8   | 0x03                                   |
//! | 1      | 1    | current_era         | u8   | halving era counter                    |
//! | 2      | 1    | mint_authority_bump | u8   | stored at init, used for MintTo signing|
//! | 3      | 5    | _pad                |      | align to 8                             |
//! | 8      | 8    | total_minted        | u64  | cumulative SEAM minted (raw units)     |
//! | 16     | 8    | last_resolved_slot  | u64  | most recent resolved slot              |
//! | 24     | 8    | current_era_start   | u64  | slot where current era began           |
//! | 32     | 8    | current_reward      | u64  | SEAM per slot (raw units, halves each era) |
//! | 40     | 8    | genesis_slot        | u64  | SET ONCE at init, NEVER changed        |
//!
//! ## Era Boundary
//!
//! `genesis_slot + (SLOTS_PER_ERA * era_number)`

use super::{read_u64, read_u8, write_u64, write_u8};
use crate::constants::{GLOBAL_STATS_DISC, GLOBAL_STATS_SIZE};

/// Total account size in bytes (48).
pub const SIZE: usize = GLOBAL_STATS_SIZE;

/// Account discriminator byte (`0x03`), written at offset 0.
pub const DISCRIMINATOR: u8 = GLOBAL_STATS_DISC;

/// Byte offset of the discriminator field (offset 0, 1 byte).
pub const DISCRIMINATOR_OFFSET: usize = 0;

/// Byte offset of the current halving era counter (offset 1, 1 byte).
pub const CURRENT_ERA_OFFSET: usize = 1;

/// Byte offset of the mint authority PDA bump seed (offset 2, 1 byte).
pub const MINT_AUTHORITY_BUMP_OFFSET: usize = 2;

/// Byte offset of the cumulative total SEAM minted (offset 8, 8 bytes, `u64`).
pub const TOTAL_MINTED_OFFSET: usize = 8;

/// Byte offset of the most recently resolved slot number (offset 16, 8 bytes, `u64`).
pub const LAST_RESOLVED_SLOT_OFFSET: usize = 16;

/// Byte offset of the slot where the current era began (offset 24, 8 bytes, `u64`).
pub const CURRENT_ERA_START_OFFSET: usize = 24;

/// Byte offset of the current reward per slot in raw units (offset 32, 8 bytes, `u64`).
pub const CURRENT_REWARD_OFFSET: usize = 32;

/// Byte offset of the genesis slot, set once at init (offset 40, 8 bytes, `u64`).
pub const GENESIS_SLOT_OFFSET: usize = 40;

// ── Readers ─────────────────────────────────────────────────────────────────

/// Reads the discriminator byte from offset 0.
///
/// Returns `0x03` for a valid `GlobalStatsPDA`.
#[inline(always)]
pub fn get_discriminator(data: &[u8]) -> u8 {
    read_u8(data, DISCRIMINATOR_OFFSET)
}

/// Reads the current halving era counter from offset 1.
///
/// Era 0 is the initial era. The era increments each time
/// `SLOTS_PER_ERA` slots have elapsed since the era start.
#[inline(always)]
pub fn get_current_era(data: &[u8]) -> u8 {
    read_u8(data, CURRENT_ERA_OFFSET)
}

/// Reads the mint authority PDA bump seed from offset 2.
///
/// This bump is stored once during `init()` and reused for every
/// `MintTo` CPI to avoid re-deriving the PDA on the hot path.
#[inline(always)]
pub fn get_mint_authority_bump(data: &[u8]) -> u8 {
    read_u8(data, MINT_AUTHORITY_BUMP_OFFSET)
}

/// Reads the cumulative total SEAM minted (raw units) from offset 8.
///
/// This counter only increases. It tracks all tokens ever minted
/// through the protocol, including both winner rewards and protocol fees.
#[inline(always)]
pub fn get_total_minted(data: &[u8]) -> u64 {
    read_u64(data, TOTAL_MINTED_OFFSET)
}

/// Reads the most recently resolved slot number from offset 16.
///
/// Updated each time `resolve()` completes successfully. Used to
/// determine which slot the protocol should resolve next.
#[inline(always)]
pub fn get_last_resolved_slot(data: &[u8]) -> u64 {
    read_u64(data, LAST_RESOLVED_SLOT_OFFSET)
}

/// Reads the slot where the current era began from offset 24.
///
/// Combined with `genesis_slot` and `SLOTS_PER_ERA`, this determines
/// when the next halving boundary will be crossed.
#[inline(always)]
pub fn get_current_era_start(data: &[u8]) -> u64 {
    read_u64(data, CURRENT_ERA_START_OFFSET)
}

/// Reads the current reward per slot in raw token units from offset 32.
///
/// This value halves at each era boundary. It represents the total
/// SEAM distributed for a single slot (before the 70/30 winner/resolver split).
#[inline(always)]
pub fn get_current_reward(data: &[u8]) -> u64 {
    read_u64(data, CURRENT_REWARD_OFFSET)
}

/// Reads the genesis slot from offset 40.
///
/// This is set exactly once during `init()` and never modified afterward.
/// It anchors all era boundary calculations.
#[inline(always)]
pub fn get_genesis_slot(data: &[u8]) -> u64 {
    read_u64(data, GENESIS_SLOT_OFFSET)
}

// ── Writers ─────────────────────────────────────────────────────────────────

/// Writes the discriminator byte (`0x03`) at offset 0.
///
/// Called once during account initialization. The value is the
/// module-level `DISCRIMINATOR` constant.
#[inline(always)]
pub fn set_discriminator(data: &mut [u8]) {
    write_u8(data, DISCRIMINATOR_OFFSET, DISCRIMINATOR);
}

/// Writes the current halving era counter at offset 1.
///
/// Updated when a halving boundary is crossed during `resolve()`.
#[inline(always)]
pub fn set_current_era(data: &mut [u8], val: u8) {
    write_u8(data, CURRENT_ERA_OFFSET, val);
}

/// Writes the mint authority PDA bump seed at offset 2.
///
/// Set once during `init()` and never changed afterward.
#[inline(always)]
pub fn set_mint_authority_bump(data: &mut [u8], val: u8) {
    write_u8(data, MINT_AUTHORITY_BUMP_OFFSET, val);
}

/// Writes the cumulative total SEAM minted at offset 8.
///
/// Updated after every successful `MintTo` CPI during `resolve()`.
/// This value must only increase.
#[inline(always)]
pub fn set_total_minted(data: &mut [u8], val: u64) {
    write_u64(data, TOTAL_MINTED_OFFSET, val);
}

/// Writes the last resolved slot number at offset 16.
///
/// Updated at the end of each successful `resolve()` call.
#[inline(always)]
pub fn set_last_resolved_slot(data: &mut [u8], val: u64) {
    write_u64(data, LAST_RESOLVED_SLOT_OFFSET, val);
}

/// Writes the slot where the current era began at offset 24.
///
/// Updated when a halving boundary is crossed.
#[inline(always)]
pub fn set_current_era_start(data: &mut [u8], val: u64) {
    write_u64(data, CURRENT_ERA_START_OFFSET, val);
}

/// Writes the current reward per slot in raw units at offset 32.
///
/// Updated when a halving boundary is crossed (new value = old value / 2).
#[inline(always)]
pub fn set_current_reward(data: &mut [u8], val: u64) {
    write_u64(data, CURRENT_REWARD_OFFSET, val);
}

/// Writes the genesis slot at offset 40.
///
/// Set exactly once during `init()`. Must never be overwritten afterward.
/// This is the anchor for all era boundary calculations.
#[inline(always)]
pub fn set_genesis_slot(data: &mut [u8], val: u64) {
    write_u64(data, GENESIS_SLOT_OFFSET, val);
}
