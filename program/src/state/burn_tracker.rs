//! # BurnTrackerPDA -- Protocol Analytics Ledger for Unissued Supply
//!
//! The `BurnTrackerPDA` tracks the cumulative amount of SEAM that was
//! designated as "burned" (i.e., never minted). This is NOT a burn
//! instruction target -- tokens credited here simply do not exist.
//! The authoritative circulating supply is `mint_account.supply`
//! (maintained by the token program).
//!
//! ## PDA Seeds
//!
//! `[b"burn_tracker"]`
//!
//! ## Discriminator
//!
//! `0x05`
//!
//! ## Size
//!
//! 16 bytes total.
//!
//! ## Layout (whitepaper §5.7)
//!
//! | offset | size | field         | type | notes                                        |
//! |--------|------|---------------|------|----------------------------------------------|
//! | 0      | 1    | discriminator | u8   | 0x05                                         |
//! | 1      | 7    | _pad          |      | align to 8                                   |
//! | 8      | 8    | total_burned  | u64  | cumulative unissued SEAM (never decrements)  |
//!
//! ## Safety
//!
//! This account is only 16 bytes. The stale `burn_data[16..24]` write that
//! existed in early design was caught and removed (whitepaper §5.7). Do NOT write
//! beyond offset 15.

use super::{read_u64, read_u8, write_u64, write_u8};
use crate::constants::{BURN_TRACKER_DISC, BURN_TRACKER_SIZE};

/// Total account size in bytes (16).
pub const SIZE: usize = BURN_TRACKER_SIZE;

/// Account discriminator byte (`0x05`), written at offset 0.
pub const DISCRIMINATOR: u8 = BURN_TRACKER_DISC;

/// Byte offset of the discriminator field (offset 0, 1 byte).
pub const DISCRIMINATOR_OFFSET: usize = 0;

/// Byte offset of the cumulative burned/unissued SEAM total (offset 8, 8 bytes, `u64`).
/// This value only increases. It represents tokens that were never minted.
pub const TOTAL_BURNED_OFFSET: usize = 8;

/// Reads the discriminator byte from offset 0.
///
/// Returns `0x05` for a valid `BurnTrackerPDA`.
#[inline(always)]
pub fn get_discriminator(data: &[u8]) -> u8 {
    read_u8(data, DISCRIMINATOR_OFFSET)
}

/// Reads the cumulative total burned (unissued) SEAM from offset 8.
///
/// Tracks the cumulative unissued supply: empty-slot rewards, skipped-slot
/// rewards, and forfeited unclaimed winner amounts. Never decrements.
#[inline(always)]
pub fn get_total_burned(data: &[u8]) -> u64 {
    read_u64(data, TOTAL_BURNED_OFFSET)
}

/// Writes the discriminator byte (`0x05`) at offset 0.
///
/// Called once during account initialization.
#[inline(always)]
pub fn set_discriminator(data: &mut [u8]) {
    write_u8(data, DISCRIMINATOR_OFFSET, DISCRIMINATOR);
}

/// Writes the cumulative total burned (unissued) SEAM at offset 8.
///
/// Updated during `resolve()` after computing the burn portion of the
/// slot reward. This value must only increase.
///
/// # Safety Considerations
///
/// Do NOT write beyond offset 15. The account is only 16 bytes.
#[inline(always)]
pub fn set_total_burned(data: &mut [u8], val: u64) {
    write_u64(data, TOTAL_BURNED_OFFSET, val);
}
