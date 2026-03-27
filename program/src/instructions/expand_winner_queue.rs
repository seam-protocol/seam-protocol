//! ─────────────────────────────────────────────────────────────────────────────
//! SEAM Protocol — instructions/expand_winner_queue.rs
//! ─────────────────────────────────────────────────────────────────────────────
//! Permissionless WinnerQueuePDA buffer expansion.
//!
//! Anyone can call this to grow the WinnerQueuePDA ring buffer, up to
//! WINNER_QUEUE_MAX_CAPACITY (9,000 records = ~1 hour claim window).
//!
//! Instruction data:
//!   [0]  0x06              tag (EXPAND_WINNER_QUEUE_TAG)
//!
//! Accounts:
//!   [0]  payer             Signer, Writable (pays rent delta)
//!   [1]  winner_queue_pda  Writable (expanded here)
//!   [2]  system_program    Read-only (for Transfer CPI)
//!
//! Flow:
//!   1. Anti-CPI check
//!   2. Validate WinnerQueuePDA ownership + discriminator
//!   3. Read current capacity
//!   4. Check ceiling (new capacity <= WINNER_QUEUE_MAX_CAPACITY)
//!   5. Calculate new size and rent delta
//!   6. Transfer rent delta via System Program CPI
//!   7. Realloc
//!   8. Update capacity in header
//!   9. Emit BufferExpandedEvent (reused for WQ expansion)
//!
//! SECURITY:
//!   - CPI rejected (prevents wrapping in exploitable programs)
//!   - Expansion can happen anytime -- orphaned records are handled by
//!     the forfeiture check in resolve()
//!   - Ceiling is WINNER_QUEUE_MAX_CAPACITY (9,000), not MAX_PERMITTED_DATA_LENGTH
//!   - Rent calculated live from sysvar, never hardcoded
//!   - Lamport transfer via System Program CPI
//! ─────────────────────────────────────────────────────────────────────────────

use pinocchio::{
    sysvars::{clock::Clock, rent::Rent, Sysvar},
    AccountView, Address, ProgramResult,
};
use pinocchio_system::instructions::Transfer;

use crate::constants::*;
use crate::error::SeamError;
use crate::events;
use crate::state::winner_queue;

/// Permissionlessly expands the WinnerQueuePDA ring buffer.
///
/// Anyone can call this. The payer covers the rent delta via a System
/// Program Transfer CPI. Expansion is allowed at any time (unlike
/// `expand_buffer()` which requires IDLE state) because orphaned records
/// are handled by the forfeiture check in `resolve()`.
///
/// # Accounts (3)
///
/// See module-level documentation for the full account list.
///
/// # Instruction data
///
/// `[0x06]` -- one byte, no arguments.
pub fn process(
    program_id: &Address,
    accounts: &[AccountView],
    _instruction_data: &[u8],
) -> ProgramResult {
    // ── Parse accounts ──────────────────────────────────────────────────
    if accounts.len() < 3 {
        return Err(pinocchio::error::ProgramError::NotEnoughAccountKeys);
    }
    let payer = &accounts[0];
    let winner_queue_pda = &accounts[1];
    let _system_program = &accounts[2];

    // SECURITY: Validate payer is signer
    if !payer.is_signer() {
        return Err(SeamError::MissingSignature.into());
    }

    // SECURITY: Anti-CPI
    super::assert_not_cpi()?;

    // SECURITY: Validate WinnerQueuePDA
    if !winner_queue_pda.owned_by(program_id) {
        return Err(SeamError::InvalidAccount.into());
    }

    // Read discriminator and current capacity
    let old_capacity: u32;
    {
        // SAFETY: ownership validated above, not borrowed elsewhere.
        let data = unsafe { winner_queue_pda.borrow_unchecked() };
        if winner_queue::get_discriminator(data) != WINNER_QUEUE_DISC {
            return Err(SeamError::InvalidAccount.into());
        }
        old_capacity = winner_queue::get_capacity(data);
    }

    // SECURITY: Check ceiling
    if old_capacity >= WINNER_QUEUE_MAX_CAPACITY {
        return Err(SeamError::AtMaximumCapacity.into());
    }

    // Calculate new size: expand by up to MAX_PERMITTED_DATA_INCREASE bytes,
    // but cap at the ceiling.
    let current_size = winner_queue_pda.data_len();
    let max_size = WINNER_QUEUE_HEADER_SIZE
        + (WINNER_QUEUE_MAX_CAPACITY as usize * WINNER_RECORD_SIZE);
    let bytes_to_ceiling = max_size.saturating_sub(current_size);
    let expand_bytes = if bytes_to_ceiling < MAX_PERMITTED_DATA_INCREASE {
        bytes_to_ceiling
    } else {
        MAX_PERMITTED_DATA_INCREASE
    };

    let new_size = current_size
        .checked_add(expand_bytes)
        .ok_or(SeamError::ArithmeticOverflow)?;

    // Calculate new capacity from the new data size
    let new_capacity =
        ((new_size - WINNER_QUEUE_HEADER_SIZE) / WINNER_RECORD_SIZE) as u32;

    // ── Calculate rent delta from live Rent sysvar ──────────────────────
    let rent = Rent::get()?;
    let old_rent = rent.try_minimum_balance(current_size)?;
    let new_rent = rent.try_minimum_balance(new_size)?;
    let rent_delta = new_rent.saturating_sub(old_rent);

    // ── Transfer rent delta: payer → winner_queue_pda ───────────────────
    if rent_delta > 0 {
        Transfer {
            from: payer,
            to: winner_queue_pda,
            lamports: rent_delta,
        }
        .invoke()?;
    }

    // ── Realloc ─────────────────────────────────────────────────────────
    winner_queue_pda.resize(new_size)?;

    // ── Update capacity in header ────────────────────────────────────────
    {
        // SAFETY: after CPI, no concurrent borrows.
        let data = unsafe { winner_queue_pda.borrow_unchecked_mut() };
        winner_queue::set_capacity(data, new_capacity);
    }

    // ── Emit BufferExpandedEvent (reused for WQ expansion) ──────────────
    let clock = Clock::get()?;
    events::emit_buffer_expanded(
        clock.slot,
        payer.address().as_ref(),
        old_capacity,
        new_capacity,
        rent_delta,
    );

    Ok(())
}
