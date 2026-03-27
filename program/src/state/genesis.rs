//! # GenesisPDA -- On-Chain Timestamp Artifact
//!
//! The `GenesisPDA` is a discovery-only account containing a hard-coded
//! message, the genesis slot, and a Unix timestamp.
//!
//! ## PDA Seeds
//!
//! `[b"genesis"]`
//!
//! ## Discriminator
//!
//! `0x06`
//!
//! ## Size
//!
//! 152 bytes total.
//!
//! ## Layout
//!
//! | offset | size | field         | type     | notes                     |
//! |--------|------|---------------|----------|---------------------------|
//! | 0      | 1    | discriminator | u8       | 0x06                      |
//! | 1      | 7    | _pad          |          | align to 8                |
//! | 8      | 8    | slot          | u64      | genesis_slot              |
//! | 16     | 8    | timestamp     | i64      | Unix timestamp at init    |
//! | 24     | 128  | message       | `[u8;128]` | UTF-8, null-padded        |
//!
//! ## Message
//!
//! `"SEAM genesis — SIMD-0266 passed — Mine the seam."` (em dashes, UTF-8)
//!
//! Written once at `init()`, never modified.
//!
//! ## Satoshi Parallel
//!
//! Bitcoin's genesis block coinbase contains
//! *"The Times 03/Jan/2009 Chancellor on brink of second bailout for banks"*
//! -- a timestamp proof + cultural reference. Same structure here.

use super::{write_i64, write_u64, write_u8};
use crate::constants::{GENESIS_DISC, GENESIS_MESSAGE, GENESIS_MESSAGE_CAPACITY, GENESIS_SIZE};

/// Total account size in bytes (152).
pub const SIZE: usize = GENESIS_SIZE;

/// Account discriminator byte (`0x06`), written at offset 0.
pub const DISCRIMINATOR: u8 = GENESIS_DISC;

/// Byte offset of the discriminator field (offset 0, 1 byte).
pub const DISCRIMINATOR_OFFSET: usize = 0;

/// Byte offset of the genesis slot number (offset 8, 8 bytes, `u64`).
pub const SLOT_OFFSET: usize = 8;

/// Byte offset of the Unix timestamp at genesis (offset 16, 8 bytes, `i64`).
pub const TIMESTAMP_OFFSET: usize = 16;

/// Byte offset of the 128-byte UTF-8 message field (offset 24, 128 bytes).
/// Null-padded from account creation.
pub const MESSAGE_OFFSET: usize = 24;

/// Initializes the `GenesisPDA`. Called exactly once during `init()`.
///
/// Writes:
/// - `discriminator` (`0x06`) at offset 0
/// - `slot` (genesis slot number) at offset 8
/// - `timestamp` (Unix timestamp from `Clock`) at offset 16
/// - `message` (hard-coded genesis message) at offset 24
///
/// The message is a compile-time constant -- no user input touches this
/// field. Remaining bytes after the message are zero (null-padded from
/// the `CreateAccount` system instruction).
///
/// This function must never be called more than once. The GenesisPDA
/// is an immutable on-chain artifact after initialization.
pub fn initialize(data: &mut [u8], slot: u64, timestamp: i64) {
    write_u8(data, DISCRIMINATOR_OFFSET, DISCRIMINATOR);
    write_u64(data, SLOT_OFFSET, slot);
    write_i64(data, TIMESTAMP_OFFSET, timestamp);

    // Write the genesis message into the 128-byte field.
    // The account data is already zeroed from CreateAccount, so remaining
    // bytes are null-padded automatically.
    let msg_len = GENESIS_MESSAGE.len().min(GENESIS_MESSAGE_CAPACITY);
    data[MESSAGE_OFFSET..MESSAGE_OFFSET + msg_len].copy_from_slice(&GENESIS_MESSAGE[..msg_len]);
}
