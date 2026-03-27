//! ─────────────────────────────────────────────────────────────────────────────
//! SEAM Protocol — instructions/mine_fast.rs
//! ─────────────────────────────────────────────────────────────────────────────
//! Optimistic same-slot mine with minimal accounts. ~557 CU.
//!
//! Same as mine() but ONLY works when the slot hasn't changed (no resolution).
//! Fails hard if the slot changed — the miner must retry with full mine().
//!
//! Instruction data:
//!   [0]  0x05              tag (MINE_FAST_TAG)
//!
//! Accounts (3):
//!   [0]  caller              Signer
//!   [1]  mining_slot_pda     Writable
//!   [2]  instructions_sysvar Read-only (anti-exploit)
//!
//! Flow:
//!   1. Anti-exploit: CPI check + multi-mine check
//!   2. Validate mining_slot_pda ownership + discriminator
//!   3. IF slot_number != current_slot → FAIL (use full mine() instead)
//!   4. Write entry + increment counter
//!
//! WHY: Entrypoint parses 3 accounts (~100 CU) instead of 12 (~400 CU).
//! For the 2nd+ miner in a slot, this saves ~300 CU per transaction.
//! At millions of daily calls, CU savings compound into lower priority fees.
//!
//! LIMITATIONS:
//!   - First-time miners MUST use full mine() (creates MinerAccountPDA).
//!   - Cannot trigger resolution — fails if slot changed.
//!   - No miner account validation (not needed — only writes to mining_slot).
//!
//! SECURITY: Same checks as mine() fast path — CPI guard, multi-mine guard
//! (detects both MINE_TAG and MINE_FAST_TAG), ownership, discriminator.
//! No state writes on failure.
//! ─────────────────────────────────────────────────────────────────────────────

use pinocchio::{
    sysvars::{clock::Clock, Sysvar},
    AccountView, Address, ProgramResult,
};

use crate::constants::*;
use crate::error::SeamError;
use crate::state::mining_slot;

/// Records a mining entry using the minimal 3-account path.
///
/// Fails with `SlotMismatch` if the slot has changed since the last entry.
/// The caller must retry with full `mine()` which handles resolution.
///
/// # Accounts (3)
///
/// See module-level documentation for the full account list.
///
/// # Instruction data
///
/// `[0x05]` — one byte, no arguments.
pub fn process(
    program_id: &Address,
    accounts: &[AccountView],
    instruction_data: &[u8],
) -> ProgramResult {
    if instruction_data.is_empty() {
        return Err(pinocchio::error::ProgramError::InvalidInstructionData);
    }

    if accounts.len() < 3 {
        return Err(pinocchio::error::ProgramError::NotEnoughAccountKeys);
    }
    let caller = &accounts[0];
    let mining_slot_pda = &accounts[1];
    let instructions_sysvar = &accounts[2];

    // SECURITY: Validate caller is signer
    if !caller.is_signer() {
        return Err(SeamError::MissingSignature.into());
    }

    // SECURITY: Anti-exploit checks
    super::assert_not_cpi()?;
    super::assert_single_mine(instructions_sysvar, program_id)?;

    // SECURITY: Validate mining_slot_pda ownership
    if !mining_slot_pda.owned_by(program_id) {
        return Err(SeamError::InvalidAccount.into());
    }

    let clock = Clock::get()?;
    let current_slot = clock.slot;

    // SAFETY: mining_slot_pda ownership validated, not borrowed elsewhere.
    let ms_data = unsafe { mining_slot_pda.borrow_unchecked_mut() };
    if mining_slot::get_discriminator(ms_data) != MINING_SLOT_DISC {
        return Err(SeamError::InvalidAccount.into());
    }
    let stored_slot = mining_slot::get_slot_number(ms_data);

    // HARD FAIL if slot changed — caller must use full mine() for resolution.
    if stored_slot != current_slot {
        return Err(SeamError::SlotMismatch.into());
    }

    let entry_count = mining_slot::get_entry_count(ms_data);
    let max_entries = mining_slot::get_max_entries(ms_data);
    if mining_slot::is_full(entry_count, max_entries) {
        return Err(SeamError::SlotFull.into());
    }

    let caller_key_bytes: &[u8] = caller.address().as_ref();
    mining_slot::write_entry(ms_data, entry_count, caller_key_bytes);
    mining_slot::set_entry_count(
        ms_data,
        entry_count
            .checked_add(1)
            .ok_or(SeamError::ArithmeticOverflow)?,
    );

    Ok(())
}
