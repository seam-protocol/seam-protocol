//! # SEAM Protocol -- Zero-Copy Account State Helpers
//!
//! This module provides the foundational primitives for all on-chain account
//! access in the SEAM protocol. Every field read and write goes through
//! explicit byte-offset constants and inline helper functions defined here.
//!
//! ## Why Zero-Copy?
//!
//! Pinocchio operates on raw `&[u8]` byte slices -- there are no deserialized
//! structs. This zero-copy pattern eliminates **all** serialization and
//! deserialization overhead on the hot path (the `mine` instruction), and makes
//! every memory access directly auditable against the whitepaper byte layouts.
//!
//! ## Convention
//!
//! Each sub-module in `state::*` exposes:
//!
//! - **Byte offset constants** (e.g., `TOTAL_MINTED_OFFSET`) -- named offsets
//!   into the raw account data, so no magic numbers appear in instruction code.
//! - **`SIZE` constant** -- the total account size in bytes.
//! - **`DISCRIMINATOR` constant** -- the single-byte account type tag at offset 0.
//! - **`get_*` / `set_*` inline functions** -- typed accessors that delegate to
//!   the shared helpers in this module.
//!
//! ## Shared Helpers
//!
//! The `read_*` and `write_*` functions below are the building blocks for all
//! account access. They are intentionally minimal (no bounds-checking beyond
//! Rust's built-in slice panics) and marked `#[inline(always)]` to ensure zero
//! call overhead in the compiled BPF bytecode.
//!
//! All multi-byte reads and writes use **little-endian** byte order, matching
//! the Solana runtime's native representation.

pub mod burn_tracker;
pub mod genesis;
pub mod global_stats;
pub mod miner_account;
pub mod mining_slot;
pub mod winner_queue;

/// Reads a single `u8` from the account data at the given byte `offset`.
///
/// This is the simplest primitive -- a direct byte index. Used for
/// discriminators, boolean flags, bump seeds, and era counters.
///
/// # Panics
///
/// Panics if `offset >= data.len()`.
#[inline(always)]
pub fn read_u8(data: &[u8], offset: usize) -> u8 {
    data[offset]
}

/// Writes a single `u8` into the account data at the given byte `offset`.
///
/// # Panics
///
/// Panics if `offset >= data.len()`.
#[inline(always)]
pub fn write_u8(data: &mut [u8], offset: usize, val: u8) {
    data[offset] = val;
}

/// Reads a little-endian `u32` from 4 consecutive bytes starting at `offset`.
///
/// Used for entry counts, max-entries capacities, win counters, and ring
/// buffer head positions.
///
/// # Panics
///
/// Panics if `offset + 3 >= data.len()`.
#[inline(always)]
pub fn read_u32(data: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        data[offset],
        data[offset + 1],
        data[offset + 2],
        data[offset + 3],
    ])
}

/// Writes a `u32` as 4 little-endian bytes starting at `offset`.
///
/// # Panics
///
/// Panics if `offset + 3 >= data.len()`.
#[inline(always)]
pub fn write_u32(data: &mut [u8], offset: usize, val: u32) {
    let bytes = val.to_le_bytes();
    data[offset] = bytes[0];
    data[offset + 1] = bytes[1];
    data[offset + 2] = bytes[2];
    data[offset + 3] = bytes[3];
}

/// Reads a little-endian `u64` from 8 consecutive bytes starting at `offset`.
///
/// Used for slot numbers, token amounts (raw lamport-scale units), cumulative
/// counters (total minted, total burned), and reward values.
///
/// # Panics
///
/// Panics if `offset + 7 >= data.len()`.
#[inline(always)]
pub fn read_u64(data: &[u8], offset: usize) -> u64 {
    u64::from_le_bytes([
        data[offset],
        data[offset + 1],
        data[offset + 2],
        data[offset + 3],
        data[offset + 4],
        data[offset + 5],
        data[offset + 6],
        data[offset + 7],
    ])
}

/// Writes a `u64` as 8 little-endian bytes starting at `offset`.
///
/// # Panics
///
/// Panics if `offset + 7 >= data.len()`.
#[inline(always)]
pub fn write_u64(data: &mut [u8], offset: usize, val: u64) {
    let bytes = val.to_le_bytes();
    data[offset] = bytes[0];
    data[offset + 1] = bytes[1];
    data[offset + 2] = bytes[2];
    data[offset + 3] = bytes[3];
    data[offset + 4] = bytes[4];
    data[offset + 5] = bytes[5];
    data[offset + 6] = bytes[6];
    data[offset + 7] = bytes[7];
}

/// Reads a little-endian `i64` from 8 consecutive bytes starting at `offset`.
///
/// Used for Unix timestamps (e.g., the genesis timestamp in `GenesisPDA`).
/// Signed because `Clock::unix_timestamp` is `i64`.
///
/// # Panics
///
/// Panics if `offset + 7 >= data.len()`.
#[inline(always)]
pub fn read_i64(data: &[u8], offset: usize) -> i64 {
    i64::from_le_bytes([
        data[offset],
        data[offset + 1],
        data[offset + 2],
        data[offset + 3],
        data[offset + 4],
        data[offset + 5],
        data[offset + 6],
        data[offset + 7],
    ])
}

/// Writes an `i64` as 8 little-endian bytes starting at `offset`.
///
/// # Panics
///
/// Panics if `offset + 7 >= data.len()`.
#[inline(always)]
pub fn write_i64(data: &mut [u8], offset: usize, val: i64) {
    let bytes = val.to_le_bytes();
    data[offset] = bytes[0];
    data[offset + 1] = bytes[1];
    data[offset + 2] = bytes[2];
    data[offset + 3] = bytes[3];
    data[offset + 4] = bytes[4];
    data[offset + 5] = bytes[5];
    data[offset + 6] = bytes[6];
    data[offset + 7] = bytes[7];
}

/// Reads a 32-byte public key slice from the account data starting at `offset`.
///
/// Returns a borrowed `&[u8]` of exactly 32 bytes. This avoids copying the
/// key and is sufficient for comparisons (`==`) and for passing into
/// [`write_pubkey`] or CPI calls.
///
/// # Panics
///
/// Panics if `offset + 32 > data.len()`.
#[inline(always)]
pub fn read_pubkey(data: &[u8], offset: usize) -> &[u8] {
    &data[offset..offset + 32]
}

/// Writes a 32-byte public key into the account data starting at `offset`.
///
/// Copies exactly 32 bytes from `pubkey` into `data[offset..offset+32]`.
///
/// # Safety Considerations
///
/// The caller must ensure `pubkey` is at least 32 bytes long. Only the first
/// 32 bytes are read from the source slice.
///
/// # Panics
///
/// Panics if `offset + 32 > data.len()` or if `pubkey.len() < 32`.
#[inline(always)]
pub fn write_pubkey(data: &mut [u8], offset: usize, pubkey: &[u8]) {
    data[offset..offset + 32].copy_from_slice(&pubkey[..32]);
}
