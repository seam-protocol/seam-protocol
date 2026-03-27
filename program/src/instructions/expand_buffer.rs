//! ─────────────────────────────────────────────────────────────────────────────
//! SEAM Protocol — instructions/expand_buffer.rs
//! ─────────────────────────────────────────────────────────────────────────────
//! Permissionless MiningSlotPDA buffer expansion.
//!
//! Anyone can call this to grow the MiningSlotPDA by 320 entries (10,240 bytes)
//! per call, up to the Solana 10 MiB account limit (327,679 entries).
//!
//! Instruction data:
//!   [0]  0x04              tag (EXPAND_BUFFER_TAG)
//!
//! Accounts:
//!   [0]  payer             Signer, Writable (pays rent delta)
//!   [1]  mining_slot_pda   Writable (expanded here)
//!   [2]  system_program    Read-only (for Transfer CPI)
//!
//! Flow:
//!   1. Anti-CPI check
//!   2. Validate IDLE state (entry_count == 0 AND is_resolving == 0)
//!   3. Check ceiling (new_size <= MAX_PERMITTED_DATA_LENGTH)
//!   4. Calculate rent delta from live Rent sysvar
//!   5. Transfer rent delta from payer to account via System Program CPI
//!   6. Realloc by MAX_PERMITTED_DATA_INCREASE bytes
//!   7. Update max_entries in header
//!   8. Emit BufferExpandedEvent
//!
//! SECURITY:
//!   - CPI rejected (prevents wrapping in exploitable programs)
//!   - Only expands in IDLE state -- no live entries, no active resolution
//!   - Rent calculated live from sysvar, never hardcoded
//!   - Exact MAX_PERMITTED_DATA_INCREASE per call (Solana runtime limit)
//!   - Lamport transfer via System Program CPI (payer is system-owned,
//!     only the system program can debit it)
//!
//! See whitepaper §5.3.1 for buffer expansion specification.
//! ─────────────────────────────────────────────────────────────────────────────

use pinocchio::{
    sysvars::{clock::Clock, rent::Rent, Sysvar},
    AccountView, Address, ProgramResult,
};
use pinocchio_system::instructions::Transfer;

use crate::constants::*;
use crate::error::SeamError;
use crate::events;
use crate::state::mining_slot;

/// Permissionlessly expands the MiningSlotPDA buffer by 320 entries.
///
/// Anyone can call this. The payer covers the rent delta via a System
/// Program Transfer CPI. Only succeeds when the buffer is in IDLE state
/// (entry_count = 0, is_resolving = 0).
///
/// # Accounts (3)
///
/// See module-level documentation for the full account list.
///
/// # Instruction data
///
/// `[0x04]` — one byte, no arguments.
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
    let mining_slot_pda = &accounts[1];
    let _system_program = &accounts[2];

    // SECURITY: Validate payer is signer ────────────────────────────────────────
    if !payer.is_signer() {
        return Err(SeamError::MissingSignature.into());
    }

    // SECURITY: Anti-CPI ────────────────────────────────────────────────────────
    super::assert_not_cpi()?;

    // SECURITY: Validate MiningSlotPDA ──────────────────────────────────────────
    if !mining_slot_pda.owned_by(program_id) {
        return Err(SeamError::InvalidAccount.into());
    }

    // SECURITY: Check IDLE state ────────────────────────────────────────────────
    // MiningSlotPDA state machine (whitepaper §5.3.1):
    //   IDLE:      entry_count = 0, is_resolving = 0 → safe to expand
    //   ACTIVE:    entry_count > 0                   → NOT safe
    //   RESOLVING: is_resolving = 1                  → NOT safe
    let old_max_entries;
    {
        // SAFETY: ownership validated above, no concurrent borrows at this point.
        let data = unsafe { mining_slot_pda.borrow_unchecked() };
        if mining_slot::get_discriminator(data) != MINING_SLOT_DISC {
            return Err(SeamError::InvalidAccount.into());
        }
        if mining_slot::get_is_resolving(data) != 0 {
            return Err(SeamError::ResolutionInProgress.into());
        }
        if mining_slot::get_entry_count(data) > 0 {
            return Err(SeamError::SlotHasEntries.into());
        }
        old_max_entries = mining_slot::get_max_entries(data);
    }

    // SECURITY: Check ceiling ───────────────────────────────────────────────────
    let current_size = mining_slot_pda.data_len();
    let new_size = current_size
        .checked_add(MAX_PERMITTED_DATA_INCREASE)
        .ok_or(SeamError::ArithmeticOverflow)?;
    if new_size > MAX_PERMITTED_DATA_LENGTH {
        return Err(SeamError::AtMaximumCapacity.into());
    }

    // ── Calculate rent delta from live Rent sysvar ──────────────────────
    let rent = Rent::get()?;
    let old_rent = rent.try_minimum_balance(current_size)?;
    let new_rent = rent.try_minimum_balance(new_size)?;
    let rent_delta = new_rent.saturating_sub(old_rent);

    // ── Transfer rent delta: payer → mining_slot_pda ────────────────────
    // Payer is system-owned — only the system program can debit it.
    // We use a Transfer CPI. The payer must be a signer.
    if rent_delta > 0 {
        Transfer {
            from: payer,
            to: mining_slot_pda,
            lamports: rent_delta,
        }
        .invoke()?;
    }

    // ── Realloc ─────────────────────────────────────────────────────────
    // Expand by exactly MAX_PERMITTED_DATA_INCREASE (10,240 bytes = 320 entries).
    // New bytes are logically invisible until mine() writes to them.
    mining_slot_pda.resize(new_size)?;

    // ── Update max_entries in header ────────────────────────────────────
    let new_max_entries = ((new_size - MINING_SLOT_HEADER_SIZE) / ENTRY_SIZE) as u32;
    {
        // SAFETY: after CPI completes, no concurrent borrows. Account is
        // program-owned (validated above) and freshly resized.
        let data = unsafe { mining_slot_pda.borrow_unchecked_mut() };
        mining_slot::set_max_entries(data, new_max_entries);
    }

    // ── Emit BufferExpandedEvent ────────────────────────────────────────
    let clock = Clock::get()?;
    events::emit_buffer_expanded(
        clock.slot,
        payer.address().as_ref(),
        old_max_entries,
        new_max_entries,
        rent_delta,
    );

    Ok(())
}
