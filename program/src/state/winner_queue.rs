//! # WinnerQueuePDA -- Expandable Ring Buffer of Winner Records
//!
//! The `WinnerQueuePDA` stores slot winners in an expandable ring buffer.
//! Winners are written at `resolve()` time and read at `claim()` time.
//! The ring structure provides O(1) lookup by slot number and automatically
//! expires unclaimed rewards after the buffer wraps.
//!
//! ## PDA Seeds
//!
//! `[b"winner_queue"]`
//!
//! ## Discriminator
//!
//! `0x04`
//!
//! ## Layout (whitepaper §5.4)
//!
//! ### Header (24 bytes)
//!
//! | offset | size | field         | type | notes                      |
//! |--------|------|---------------|------|----------------------------|
//! | 0      | 1    | discriminator | u8   | 0x04                       |
//! | 1      | 7    | _pad          |      | align to 8                 |
//! | 8      | 4    | head          | u32  | last write position (analytics) |
//! | 12     | 4    | capacity      | u32  | current ring buffer size   |
//! | 16     | 8    | total_wins    | u64  | all-time counter           |
//!
//! ### Winner Record (56 bytes each, starting at offset 24)
//!
//! | offset | size | field   | type     | notes                            |
//! |--------|------|---------|----------|----------------------------------|
//! | 0      | 8    | slot    | u64      |                                  |
//! | 8      | 32   | pubkey  | [u8; 32] | winner miner pubkey              |
//! | 40     | 8    | amount  | u64      | 70% of slot reward (raw units)   |
//! | 48     | 1    | claimed | u8       | 0 = unclaimed, 1 = claimed       |
//! | 49     | 7    | _pad    |          |                                  |
//!
//! ## Initial Size
//!
//! 24 + (182 * 56) = 10,216 bytes (fits 10KB CPI CreateAccount limit).
//!
//! ## Maximum Size
//!
//! 24 + (9,000 * 56) = 504,024 bytes (~492 KB).
//! Claim window at max: 9,000 slots × 400ms = ~1 hour.
//!
//! ## O(1) Lookup
//!
//! `ring_index = slot % capacity`

use super::{
    read_pubkey, read_u32, read_u64, read_u8, write_pubkey, write_u32, write_u64, write_u8,
};
use crate::constants::{WINNER_QUEUE_DISC, WINNER_QUEUE_HEADER_SIZE, WINNER_RECORD_SIZE};

/// Account discriminator byte (`0x04`), written at offset 0.
pub const DISCRIMINATOR: u8 = WINNER_QUEUE_DISC;

// ── Header offsets ──────────────────────────────────────────────────────────

/// Byte offset of the discriminator field (offset 0, 1 byte).
pub const DISCRIMINATOR_OFFSET: usize = 0;

/// Byte offset of the ring buffer head (analytics/write position, offset 8, 4 bytes, `u32`).
/// Range: 0..(capacity-1). Wraps around when the buffer is full.
pub const HEAD_OFFSET: usize = 8;

/// Byte offset of the ring buffer capacity (offset 12, 4 bytes, `u32`).
/// Stores the current number of record slots in the ring buffer.
/// Updated by `expand_winner_queue()`, read by `ring_index()`.
pub const CAPACITY_OFFSET: usize = 12;

/// Byte offset of the all-time total wins counter (offset 16, 8 bytes, `u64`).
pub const TOTAL_WINS_OFFSET: usize = 16;

// ── Record offsets (relative to record base) ────────────────────────────────

/// Offset of the slot field within a winner record (relative, 0).
pub const REC_SLOT_OFFSET: usize = 0;

/// Offset of the winner pubkey within a winner record (relative, 8).
pub const REC_PUBKEY_OFFSET: usize = 8;

/// Offset of the reward amount within a winner record (relative, 40).
pub const REC_AMOUNT_OFFSET: usize = 40;

/// Offset of the claimed flag within a winner record (relative, 48).
/// Value is 0 (unclaimed) or 1 (claimed).
pub const REC_CLAIMED_OFFSET: usize = 48;

// ── Header readers/writers ──────────────────────────────────────────────────

/// Reads the discriminator byte from offset 0.
///
/// Returns `0x04` for a valid `WinnerQueuePDA`.
#[inline(always)]
pub fn get_discriminator(data: &[u8]) -> u8 {
    read_u8(data, DISCRIMINATOR_OFFSET)
}

/// Writes the discriminator byte (`0x04`) at offset 0.
///
/// Called once during account initialization.
#[inline(always)]
pub fn set_discriminator(data: &mut [u8]) {
    write_u8(data, DISCRIMINATOR_OFFSET, DISCRIMINATOR);
}

/// Reads the ring buffer head from offset 8. Informational only —
///
/// The actual write position is ring_index(resolved_slot), not head.
/// Head is set to (write_pos + 1) % WINNER_QUEUE_SIZE for monitoring.
#[inline(always)]
pub fn get_head(data: &[u8]) -> u32 {
    read_u32(data, HEAD_OFFSET)
}

/// Writes the ring buffer head at offset 8. Updated after each resolution
///
/// Set for monitoring after each resolution. Not used for write positioning.
#[inline(always)]
pub fn set_head(data: &mut [u8], val: u32) {
    write_u32(data, HEAD_OFFSET, val);
}

/// Reads the all-time total wins counter from offset 16.
///
/// Monotonically increasing. Incremented once per successful `resolve()`.
#[inline(always)]
pub fn get_total_wins(data: &[u8]) -> u64 {
    read_u64(data, TOTAL_WINS_OFFSET)
}

/// Writes the all-time total wins counter at offset 16.
///
/// Must only increase. Updated during `resolve()`.
#[inline(always)]
pub fn set_total_wins(data: &mut [u8], val: u64) {
    write_u64(data, TOTAL_WINS_OFFSET, val);
}

/// Reads the ring buffer capacity from offset 12.
///
/// The capacity is the current number of record slots in the ring buffer.
/// Initially set to `WINNER_QUEUE_SIZE` (182), expandable up to
/// `WINNER_QUEUE_MAX_CAPACITY` (9,000) via `expand_winner_queue()`.
#[inline(always)]
pub fn get_capacity(data: &[u8]) -> u32 {
    read_u32(data, CAPACITY_OFFSET)
}

/// Writes the ring buffer capacity at offset 12.
///
/// Updated by `init_winner_queue()` and `expand_winner_queue()`.
#[inline(always)]
pub fn set_capacity(data: &mut [u8], val: u32) {
    write_u32(data, CAPACITY_OFFSET, val);
}

// ── Record access ───────────────────────────────────────────────────────────

/// Computes the absolute byte offset of the winner record at ring `position`.
///
/// Formula: `WINNER_QUEUE_HEADER_SIZE + (position * WINNER_RECORD_SIZE)`
///
/// Each record is `WINNER_RECORD_SIZE` bytes (56). The record array begins
/// immediately after the header at byte `WINNER_QUEUE_HEADER_SIZE` (24).
#[inline(always)]
pub fn record_offset(position: u32) -> usize {
    WINNER_QUEUE_HEADER_SIZE + (position as usize * WINNER_RECORD_SIZE)
}

/// Computes the ring buffer index for a given slot number and capacity.
///
/// Formula: `slot % capacity`
///
/// This provides O(1) lookup: given a slot, you can directly compute
/// which record position holds (or should hold) that slot's winner.
/// The capacity is read from the WinnerQueuePDA header at runtime,
/// allowing the ring buffer to be expanded without changing this logic.
#[inline(always)]
pub fn ring_index(slot: u64, capacity: u32) -> u32 {
    (slot % capacity as u64) as u32
}

// ── Record field readers ────────────────────────────────────────────────────

/// Reads the slot number from the winner record at ring `pos`.
///
/// Reads 8 bytes at `record_offset(pos) + 0`. Used during `claim()` to
/// verify that the record matches the expected slot.
#[inline(always)]
pub fn get_rec_slot(data: &[u8], pos: u32) -> u64 {
    read_u64(data, record_offset(pos) + REC_SLOT_OFFSET)
}

/// Reads the winner's 32-byte pubkey from the record at ring `pos`.
///
/// Reads 32 bytes at `record_offset(pos) + 8`. Used during `claim()` to
/// verify that the claimer matches the recorded winner.
#[inline(always)]
pub fn get_rec_pubkey(data: &[u8], pos: u32) -> &[u8] {
    read_pubkey(data, record_offset(pos) + REC_PUBKEY_OFFSET)
}

/// Reads the reward amount from the winner record at ring `pos`.
///
/// Reads 8 bytes at `record_offset(pos) + 40`. This is 70% of the slot
/// reward (the remaining 30% is the resolver share, minted during resolution).
#[inline(always)]
pub fn get_rec_amount(data: &[u8], pos: u32) -> u64 {
    read_u64(data, record_offset(pos) + REC_AMOUNT_OFFSET)
}

/// Reads the claimed flag from the winner record at ring `pos`.
///
/// Reads 1 byte at `record_offset(pos) + 48`. Returns `0` if the reward
/// has not been claimed, `1` if it has. Double-claim prevention relies on
/// this flag.
#[inline(always)]
pub fn get_rec_claimed(data: &[u8], pos: u32) -> u8 {
    read_u8(data, record_offset(pos) + REC_CLAIMED_OFFSET)
}

// ── Record field writers ────────────────────────────────────────────────────

/// Writes the slot number into the winner record at ring `pos`.
///
/// Writes 8 bytes at `record_offset(pos) + 0`.
#[inline(always)]
pub fn set_rec_slot(data: &mut [u8], pos: u32, val: u64) {
    write_u64(data, record_offset(pos) + REC_SLOT_OFFSET, val);
}

/// Writes the winner's 32-byte pubkey into the record at ring `pos`.
///
/// Writes 32 bytes at `record_offset(pos) + 8`.
#[inline(always)]
pub fn set_rec_pubkey(data: &mut [u8], pos: u32, pubkey: &[u8]) {
    write_pubkey(data, record_offset(pos) + REC_PUBKEY_OFFSET, pubkey);
}

/// Writes the reward amount into the winner record at ring `pos`.
///
/// Writes 8 bytes at `record_offset(pos) + 40`.
#[inline(always)]
pub fn set_rec_amount(data: &mut [u8], pos: u32, val: u64) {
    write_u64(data, record_offset(pos) + REC_AMOUNT_OFFSET, val);
}

/// Writes the claimed flag into the winner record at ring `pos`.
///
/// Writes 1 byte at `record_offset(pos) + 48`. Set to `1` during
/// `claim()` to prevent double-claiming.
#[inline(always)]
pub fn set_rec_claimed(data: &mut [u8], pos: u32, val: u8) {
    write_u8(data, record_offset(pos) + REC_CLAIMED_OFFSET, val);
}

/// Writes a complete winner record at the given ring `pos`.
///
/// Populates all 4 fields of the record:
/// - `slot` -- the slot number this win occurred in
/// - `pubkey` -- the 32-byte winner miner pubkey
/// - `amount` -- the reward amount (70% of slot reward, raw units)
/// - `claimed` -- initialized to `0` (unclaimed)
///
/// Called by `resolve()` after selecting the winning entry.
pub fn write_record(data: &mut [u8], pos: u32, slot: u64, pubkey: &[u8], amount: u64) {
    set_rec_slot(data, pos, slot);
    set_rec_pubkey(data, pos, pubkey);
    set_rec_amount(data, pos, amount);
    set_rec_claimed(data, pos, 0); // unclaimed
}
