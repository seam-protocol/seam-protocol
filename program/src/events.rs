//! Structured binary events emitted via **`sol_log_data`** for off-chain indexing.
//!
//! Each event buffer begins with a **one-byte type discriminator** at offset 0,
//! followed by padding and then the payload fields in little-endian order. The
//! discriminator lets indexers route events without parsing the full buffer.
//!
//! ## Event catalogue
//!
//! | Discriminator | Constant               | Payload | Emitted by              |
//! |---------------|------------------------|---------|-------------------------|
//! | `0x01`        | [`RESOLUTION_EVENT`]   | 112 B   | `resolve()`             |
//! | `0x02`        | [`NEW_MINER_EVENT`]    |  48 B   | `mine()`                |
//! | `0x03`        | [`CLAIM_EVENT`]        |  56 B   | `claim()` / `claim_on_behalf()` |
//! | `0x04`        | [`FORFEITURE_EVENT`]   |  56 B   | `resolve()`             |
//! | `0x05`        | [`BUFFER_EXPANDED_EVENT`] | 64 B | `expand_buffer()` / `expand_winner_queue()` |
//!
//! ## Design decisions
//!
//! * **`mine()` entries are NOT logged.** The `MiningSlotPDA` buffer *is* the
//!   on-chain record; duplicating every entry as a log event would waste CU.
//! * **`ForfeitureEvent` is an anomaly signal.** A burst of these means claim
//!   bots are offline and winners' rewards are being overwritten.

use crate::state::{write_pubkey, write_u32, write_u64, write_u8};

// ── sol_log_data wrapper ─────────────────────────────────────────────────

/// Emit binary event data via `sol_log_data`.
///
/// On Solana: calls the `sol_log_data` syscall.
/// On non-Solana targets (tests, CI): uses `core::hint::black_box` to
/// preserve coverage of buffer construction without linking the syscall.
fn sol_log_data(data: &[&[u8]]) {
    #[cfg(target_os = "solana")]
    // SAFETY: `sol_log_data` is a Solana runtime syscall that reads from the
    // provided pointer and length. `data` is a valid slice reference with a
    // stable layout (`&[&[u8]]`), and the pointer/length are derived from it
    // directly. The syscall performs no writes and the data outlives the call.
    unsafe {
        pinocchio::syscalls::sol_log_data(data.as_ptr() as *const u8, data.len() as u64);
    }

    #[cfg(not(target_os = "solana"))]
    {
        core::hint::black_box(data);
    }
}

// ── Event type discriminators ───────────────────────────────────────────────

/// Discriminator byte for [`emit_resolution`]. Written at offset 0 of every
/// resolution event buffer.
pub const RESOLUTION_EVENT: u8 = 0x01;

/// Discriminator byte for [`emit_new_miner`]. Written at offset 0 of every
/// new-miner event buffer.
pub const NEW_MINER_EVENT: u8 = 0x02;

/// Discriminator byte for [`emit_claim`]. Written at offset 0 of every claim
/// event buffer.
pub const CLAIM_EVENT: u8 = 0x03;

/// Discriminator byte for [`emit_forfeiture`]. Written at offset 0 of every
/// forfeiture event buffer. A burst of these in the logs is an anomaly signal
/// indicating that claim bots may be offline.
pub const FORFEITURE_EVENT: u8 = 0x04;

/// Discriminator byte for [`emit_buffer_expanded`]. Written at offset 0 of
/// every buffer-expanded event buffer.
pub const BUFFER_EXPANDED_EVENT: u8 = 0x05;

// ── ResolutionEvent (0x01) — 112 bytes ──────────────────────────────────────
//
// offset  size  field            type
// 0       1     event_type       u8     (0x01)
// 1       7     _pad
// 8       8     slot             u64
// 16      32    winner_pubkey    [u8;32]
// 48      4     winner_index     u32    (the floor(N/2) index)
// 52      4     total_entries    u32    (N)
// 56      8     miner_reward     u64    (70% in raw units)
// 64      8     resolver_reward  u64    (30% in raw units)
// 72      32    resolver_pubkey  [u8;32]
// 104     1     era              u8
// 105     7     _pad2

/// Emit a **ResolutionEvent** (`0x01`) -- **112 bytes** payload.
///
/// Emitted by `resolve()` once per successful slot resolution, after the
/// winner has been determined and the `WinnerRecord` written.
///
/// # Fields
///
/// | Offset | Size | Field              | Description |
/// |--------|------|--------------------|-------------|
/// | 0      | 1    | `event_type`       | `0x01` ([`RESOLUTION_EVENT`]) |
/// | 1      | 7    | `_pad`             | Zero padding for alignment |
/// | 8      | 8    | `slot`             | The Solana slot that was resolved |
/// | 16     | 32   | `winner_pubkey`    | Public key of the winning miner |
/// | 48     | 4    | `winner_index`     | The `floor(N/2)` index into the entry buffer |
/// | 52     | 4    | `total_entries`    | Number of entries (`N`) in the resolved slot |
/// | 56     | 8    | `miner_reward`     | Winner's reward (70%) in raw token units |
/// | 64     | 8    | `resolver_reward`  | Resolver's reward (30%) in raw token units |
/// | 72     | 32   | `resolver_pubkey`  | Public key of the account that called `resolve()` |
/// | 104    | 1    | `era`              | Current emission era (0-indexed) |
/// | 105    | 7    | `_pad2`            | Zero padding to reach 112 bytes |
#[allow(clippy::too_many_arguments)]
pub fn emit_resolution(
    slot: u64,
    winner_pubkey: &[u8],
    winner_index: u32,
    total_entries: u32,
    miner_reward: u64,
    resolver_reward: u64,
    resolver_pubkey: &[u8],
    era: u8,
) {
    let mut buf = [0u8; 112];
    write_u8(&mut buf, 0, RESOLUTION_EVENT);
    write_u64(&mut buf, 8, slot);
    write_pubkey(&mut buf, 16, winner_pubkey);
    write_u32(&mut buf, 48, winner_index);
    write_u32(&mut buf, 52, total_entries);
    write_u64(&mut buf, 56, miner_reward);
    write_u64(&mut buf, 64, resolver_reward);
    write_pubkey(&mut buf, 72, resolver_pubkey);
    write_u8(&mut buf, 104, era);
    sol_log_data(&[&buf]);
}

// ── NewMinerEvent (0x02) — 48 bytes ─────────────────────────────────────────
//
// offset  size  field       type
// 0       1     event_type  u8     (0x02)
// 1       7     _pad
// 8       32    pubkey      [u8;32]
// 40      8     slot        u64

/// Emit a **NewMinerEvent** (`0x02`) -- **48 bytes** payload.
///
/// Emitted by `mine()` on the **first-ever** `mine()` call from a wallet,
/// when the `MinerAccountPDA` is created for the first time. Subsequent
/// `mine()` calls from the same wallet do not emit this event.
///
/// # Fields
///
/// | Offset | Size | Field        | Description |
/// |--------|------|--------------|-------------|
/// | 0      | 1    | `event_type` | `0x02` ([`NEW_MINER_EVENT`]) |
/// | 1      | 7    | `_pad`       | Zero padding for alignment |
/// | 8      | 32   | `pubkey`     | Public key of the new miner |
/// | 40     | 8    | `slot`       | Solana slot in which the first mine occurred |
pub fn emit_new_miner(
    pubkey: &[u8],
    slot: u64,
) {
    let mut buf = [0u8; 48];
    write_u8(&mut buf, 0, NEW_MINER_EVENT);
    write_pubkey(&mut buf, 8, pubkey);
    write_u64(&mut buf, 40, slot);
    sol_log_data(&[&buf]);
}

// ── ClaimEvent (0x03) — 56 bytes ────────────────────────────────────────────
//
// offset  size  field       type
// 0       1     event_type  u8     (0x03)
// 1       1     claim_type  u8     (0=self-claim, 1=claim_on_behalf)
// 2       6     _pad
// 8       32    winner      [u8;32] (winner's pubkey)
// 40      8     amount      u64    (amount winner received)
// 48      8     slot        u64
//
// NOT emitted for auto-claim (resolver==winner). In that case, the
// ResolutionEvent already contains all information — indexers detect
// auto-claim by checking resolver_pubkey == winner_pubkey.
// The bot/caller identity for claim_on_behalf is available in the
// transaction signer metadata (standard Solana pattern).

/// Emit a **ClaimEvent** (`0x03`) -- **56 bytes** payload.
///
/// Emitted by `claim()` and `claim_on_behalf()` only. NOT emitted for
/// auto-claim (resolver==winner) — the ResolutionEvent is sufficient.
///
/// # Fields
///
/// | Offset | Size | Field        | Description |
/// |--------|------|--------------|-------------|
/// | 0      | 1    | `event_type` | `0x03` ([`CLAIM_EVENT`]) |
/// | 1      | 1    | `claim_type` | `0` = self-claim via `claim()`, `1` = `claim_on_behalf()` |
/// | 2      | 6    | `_pad`       | Zero padding for alignment |
/// | 8      | 32   | `winner`     | Public key of the winner who received the reward |
/// | 40     | 8    | `amount`     | Amount the winner received (raw units). For `claim_on_behalf`, this is 95% (after bounty). |
/// | 48     | 8    | `slot`       | The resolved slot whose reward was claimed |
pub fn emit_claim(
    claim_type: u8,
    winner: &[u8],
    amount: u64,
    slot: u64,
) {
    let mut buf = [0u8; 56];
    write_u8(&mut buf, 0, CLAIM_EVENT);
    write_u8(&mut buf, 1, claim_type);
    write_pubkey(&mut buf, 8, winner);
    write_u64(&mut buf, 40, amount);
    write_u64(&mut buf, 48, slot);
    sol_log_data(&[&buf]);
}

// ── ForfeitureEvent (0x04) — 56 bytes ───────────────────────────────────────
//
// offset  size  field            type
// 0       1     event_type       u8     (0x04)
// 1       7     _pad
// 8       8     forfeited_slot   u64
// 16      8     amount           u64
// 24      32    resolver_pubkey  [u8;32] (who triggered the overwrite)
//
// Anomaly signal: burst of these = claim bots offline.
// Normal operation: should never appear.

/// Emit a **ForfeitureEvent** (`0x04`) -- **56 bytes** payload.
///
/// Emitted by `resolve()` when a new resolution **overwrites** an existing
/// `WinnerRecord` that was never claimed. This means the previous winner's
/// reward is permanently lost (burned).
///
/// In normal operation this event should **never** appear -- claim bots
/// should claim rewards well within the ring-buffer window. A burst of
/// forfeiture events is an **anomaly signal** indicating that claim
/// infrastructure may be offline.
///
/// # Fields
///
/// | Offset | Size | Field             | Description |
/// |--------|------|-------------------|-------------|
/// | 0      | 1    | `event_type`      | `0x04` ([`FORFEITURE_EVENT`]) |
/// | 1      | 7    | `_pad`            | Zero padding for alignment |
/// | 8      | 8    | `forfeited_slot`  | The slot whose reward was forfeited (the *old* record's slot) |
/// | 16     | 8    | `amount`          | The token amount that was forfeited (raw units) |
/// | 24     | 32   | `resolver_pubkey` | Public key of the resolver whose `resolve()` call triggered the overwrite |
pub fn emit_forfeiture(
    forfeited_slot: u64,
    amount: u64,
    resolver_pubkey: &[u8],
) {
    let mut buf = [0u8; 56];
    write_u8(&mut buf, 0, FORFEITURE_EVENT);
    write_u64(&mut buf, 8, forfeited_slot);
    write_u64(&mut buf, 16, amount);
    write_pubkey(&mut buf, 24, resolver_pubkey);
    sol_log_data(&[&buf]);
}

// ── BufferExpandedEvent (0x05) — 64 bytes ───────────────────────────────────
//
// offset  size  field             type
// 0       1     event_type        u8     (0x05)
// 1       7     _pad
// 8       8     slot              u64    — slot when expansion occurred
// 16      32    payer_pubkey      [u8;32]
// 48      4     old_max_entries   u32    — capacity before
// 52      4     new_max_entries   u32    — capacity after
// 56      8     rent_paid         u64    — lamports transferred

/// Emit a **BufferExpandedEvent** (`0x05`) -- **64 bytes** payload.
///
/// Emitted by `expand_buffer()` and `expand_winner_queue()` after a PDA
/// account has been successfully resized and the additional rent paid.
///
/// # Fields
///
/// | Offset | Size | Field             | Description |
/// |--------|------|-------------------|-------------|
/// | 0      | 1    | `event_type`      | `0x05` ([`BUFFER_EXPANDED_EVENT`]) |
/// | 1      | 7    | `_pad`            | Zero padding for alignment |
/// | 8      | 8    | `slot`            | Solana slot when the expansion occurred |
/// | 16     | 32   | `payer_pubkey`    | Public key of the account that funded the rent delta |
/// | 48     | 4    | `old_max_entries` | Buffer capacity (max entries) **before** expansion |
/// | 52     | 4    | `new_max_entries` | Buffer capacity (max entries) **after** expansion |
/// | 56     | 8    | `rent_paid`       | Lamports transferred from payer to cover the rent increase |
pub fn emit_buffer_expanded(
    slot: u64,
    payer_pubkey: &[u8],
    old_max_entries: u32,
    new_max_entries: u32,
    rent_paid: u64,
) {
    let mut buf = [0u8; 64];
    write_u8(&mut buf, 0, BUFFER_EXPANDED_EVENT);
    write_u64(&mut buf, 8, slot);
    write_pubkey(&mut buf, 16, payer_pubkey);
    write_u32(&mut buf, 48, old_max_entries);
    write_u32(&mut buf, 52, new_max_entries);
    write_u64(&mut buf, 56, rent_paid);
    sol_log_data(&[&buf]);
}
