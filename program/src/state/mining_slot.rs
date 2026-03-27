//! # MiningSlotPDA -- Per-Slot Mining Entry Buffer
//!
//! The `MiningSlotPDA` is the most frequently written account in the protocol.
//! Every `mine` instruction appends a 32-byte entry (the miner's pubkey) to
//! this buffer. At `resolve` time, one entry is selected as the winner.
//!
//! ## PDA Seeds
//!
//! `[b"mining_slot"]`
//!
//! ## Discriminator
//!
//! `0x02`
//!
//! ## Layout (whitepaper §5.3)
//!
//! ### Header (32 bytes)
//!
//! | offset | size | field         | type | notes                                |
//! |--------|------|---------------|------|--------------------------------------|
//! | 0      | 1    | discriminator | u8   | 0x02                                 |
//! | 1      | 1    | is_resolving  | u8   | reentrancy guard (0 or 1)            |
//! | 2      | 6    | _pad          |      | align to 8                           |
//! | 8      | 8    | slot_number   | u64  | slot this PDA is active for          |
//! | 16     | 4    | entry_count   | u32  | current entries this slot             |
//! | 20     | 4    | max_entries   | u32  | buffer capacity (set by expand_buffer)|
//! | 24     | 8    | _pad2         |      | pad header to 32 bytes               |
//!
//! ### Entry (32 bytes each, starting at offset 32)
//!
//! | offset | size | field        | type     | notes |
//! |--------|------|------------- |----------|-------|
//! | 0      | 32   | miner_pubkey | [u8; 32] |       |
//!
//! Array position IS the counter index -- no separate field stored.
//! Entry is just the 32-byte pubkey — no counter_index or padding.
//!
//! ## Capacity
//!
//! Deploys with 309 entries (9,920 bytes). Sized to fit within the 10KB CPI
//! CreateAccount limit.
//! Expandable permissionlessly via `expand_buffer()` up to 10 MiB (327,679 entries).
//!
//! ## Reset Strategy (whitepaper §5.3)
//!
//! Only 3 header fields are reset (~150 CU). Entry data beyond `entry_count`
//! is logically invisible and never read. Stale bytes are overwritten organically.

use super::{
    read_pubkey, read_u32, read_u64, read_u8, write_pubkey, write_u32, write_u64, write_u8,
};
use crate::constants::{ENTRY_SIZE, MINING_SLOT_DISC, MINING_SLOT_HEADER_SIZE};

/// Account discriminator byte (`0x02`), written at offset 0.
pub const DISCRIMINATOR: u8 = MINING_SLOT_DISC;

// ── Header offsets ──────────────────────────────────────────────────────────

/// Byte offset of the discriminator field (offset 0, 1 byte).
pub const DISCRIMINATOR_OFFSET: usize = 0;

/// Byte offset of the reentrancy guard flag (offset 1, 1 byte).
/// Value is 0 (not resolving) or 1 (currently resolving).
pub const IS_RESOLVING_OFFSET: usize = 1;

/// Byte offset of the slot number this buffer is active for (offset 8, 8 bytes, `u64`).
pub const SLOT_NUMBER_OFFSET: usize = 8;

/// Byte offset of the current entry count (offset 16, 4 bytes, `u32`).
/// Entries at indices `>= entry_count` are logically invisible.
pub const ENTRY_COUNT_OFFSET: usize = 16;

/// Byte offset of the maximum entry capacity (offset 20, 4 bytes, `u32`).
/// Set by `expand_buffer()` and persists across slot resets.
pub const MAX_ENTRIES_OFFSET: usize = 20;

// ── Header readers ──────────────────────────────────────────────────────────

/// Reads the discriminator byte from offset 0.
///
/// Returns `0x02` for a valid `MiningSlotPDA`.
#[inline(always)]
pub fn get_discriminator(data: &[u8]) -> u8 {
    read_u8(data, DISCRIMINATOR_OFFSET)
}

/// Reads the reentrancy guard flag from offset 1.
///
/// Returns `0` if idle, `1` if a `resolve()` is in progress.
/// Used to prevent concurrent resolution of the same slot.
#[inline(always)]
pub fn get_is_resolving(data: &[u8]) -> u8 {
    read_u8(data, IS_RESOLVING_OFFSET)
}

/// Reads the slot number from offset 8.
///
/// This is the Solana slot that this mining buffer is currently
/// collecting entries for.
#[inline(always)]
pub fn get_slot_number(data: &[u8]) -> u64 {
    read_u64(data, SLOT_NUMBER_OFFSET)
}

/// Reads the current number of mining entries from offset 16.
///
/// Entries at indices `[0, entry_count)` contain valid miner pubkeys.
/// Entries beyond this count are stale data from prior slots and must
/// not be read.
#[inline(always)]
pub fn get_entry_count(data: &[u8]) -> u32 {
    read_u32(data, ENTRY_COUNT_OFFSET)
}

/// Reads the maximum entry capacity from offset 20.
///
/// This value is set by `expand_buffer()` and persists across slot
/// resets. Mining entries cannot exceed this capacity.
#[inline(always)]
pub fn get_max_entries(data: &[u8]) -> u32 {
    read_u32(data, MAX_ENTRIES_OFFSET)
}

// ── Header writers ──────────────────────────────────────────────────────────

/// Writes the discriminator byte (`0x02`) at offset 0.
///
/// Called once during account initialization.
#[inline(always)]
pub fn set_discriminator(data: &mut [u8]) {
    write_u8(data, DISCRIMINATOR_OFFSET, DISCRIMINATOR);
}

/// Writes the reentrancy guard flag at offset 1.
///
/// Set to `1` at the start of `resolve()` and back to `0` at the end
/// (or via `reset_header`). Prevents double resolution of a slot.
#[inline(always)]
pub fn set_is_resolving(data: &mut [u8], val: u8) {
    write_u8(data, IS_RESOLVING_OFFSET, val);
}

/// Writes the slot number at offset 8.
///
/// Updated when the header is reset for a new slot.
#[inline(always)]
pub fn set_slot_number(data: &mut [u8], val: u64) {
    write_u64(data, SLOT_NUMBER_OFFSET, val);
}

/// Writes the current entry count at offset 16.
///
/// Incremented by 1 each time a `mine` instruction appends an entry.
/// Reset to 0 when the slot transitions via `reset_header()`.
#[inline(always)]
pub fn set_entry_count(data: &mut [u8], val: u32) {
    write_u32(data, ENTRY_COUNT_OFFSET, val);
}

/// Writes the maximum entry capacity at offset 20.
///
/// Only modified by `expand_buffer()`. Not reset across slots.
#[inline(always)]
pub fn set_max_entries(data: &mut [u8], val: u32) {
    write_u32(data, MAX_ENTRIES_OFFSET, val);
}

// ── Entry access ────────────────────────────────────────────────────────────

/// Computes the byte offset of entry `index` within the MiningSlotPDA data.
///
/// Each entry is `ENTRY_SIZE` bytes (32 bytes -- just the pubkey).
/// The entry array begins immediately after the header at byte
/// `MINING_SLOT_HEADER_SIZE` (32).
///
/// Formula: `MINING_SLOT_HEADER_SIZE + (index * ENTRY_SIZE)`
#[inline(always)]
pub fn entry_offset(index: u32) -> usize {
    MINING_SLOT_HEADER_SIZE + (index as usize * ENTRY_SIZE)
}

/// Reads the miner pubkey from the entry at `index`.
///
/// Returns a 32-byte borrowed slice. The array position IS the counter
/// index -- no separate field is stored per entry.
///
/// # Safety Considerations
///
/// Caller must ensure `index < entry_count` to avoid reading stale data.
#[inline(always)]
pub fn get_entry_pubkey(data: &[u8], index: u32) -> &[u8] {
    let base = entry_offset(index);
    read_pubkey(data, base)
}

/// Writes a new mining entry (32-byte pubkey) at `index`.
///
/// The entry position is the implicit counter index -- no additional
/// metadata is stored per entry.
///
/// # Safety Considerations
///
/// Caller must verify `index < max_entries` before calling to avoid
/// writing beyond the allocated buffer.
#[inline(always)]
pub fn write_entry(data: &mut [u8], index: u32, pubkey: &[u8]) {
    let base = entry_offset(index);
    write_pubkey(data, base, pubkey);
}

/// Resets the MiningSlotPDA header for a new slot.
///
/// Only touches 3 fields (~150 CU):
/// - `is_resolving` -> 0
/// - `slot_number` -> `new_slot`
/// - `entry_count` -> 0
///
/// Entry data in the body is left untouched. Setting `entry_count = 0`
/// makes all prior entries logically invisible -- they will never be read
/// and are overwritten organically as new entries arrive.
///
/// `max_entries` is intentionally NOT touched -- it persists across slot
/// resets since the buffer capacity is independent of the current slot.
#[inline(always)]
pub fn reset_header(data: &mut [u8], new_slot: u64) {
    set_is_resolving(data, 0);
    set_slot_number(data, new_slot);
    set_entry_count(data, 0);
}

/// Returns `true` if the mining slot is at capacity.
///
/// Compares the current `entry_count` against the dynamic `max_entries`
/// from the header (NOT a compile-time constant). When full, additional
/// `mine` instructions for this slot must be rejected.
#[inline(always)]
pub fn is_full(entry_count: u32, max_entries: u32) -> bool {
    entry_count >= max_entries
}
