//! ─────────────────────────────────────────────────────────────────────────────
//! SEAM Protocol — instructions/init_winner_queue.rs
//! ─────────────────────────────────────────────────────────────────────────────
//! Creates the WinnerQueuePDA. Separate from init() due to the 10KB CPI
//! CreateAccount limit — each instruction gets its own 10KB allocation budget.
//!
//! Must be called AFTER init() and BEFORE the first mine().
//!
//! Instruction data:
//!   [0]  0xFE              tag (INIT_WINNER_QUEUE_TAG)
//!
//! Accounts:
//!   [0]  payer              Signer, Writable
//!   [1]  winner_queue_pda   Writable (created here)
//!   [2]  system_program     Read-only
//!   [3]  global_stats_pda   Read-only (must exist — proves init() was called)
//! ─────────────────────────────────────────────────────────────────────────────

use pinocchio::{
    cpi::{Seed, Signer},
    sysvars::{rent::Rent, Sysvar},
    AccountView, Address, ProgramResult,
};
use pinocchio_system::instructions::CreateAccount;

use crate::constants::*;
use crate::error::SeamError;
use crate::state::winner_queue;

/// Creates the WinnerQueuePDA.
///
/// Separated from `init()` because the Solana runtime limits CPI
/// CreateAccount to 10KB accumulated per instruction. This instruction
/// uses its own 10KB budget for the WinnerQueuePDA (~10KB).
///
/// # Accounts (4)
///
/// See module-level documentation for the full account list.
///
/// # Instruction data
///
/// `[0xFE]` — one byte.
pub fn process(
    program_id: &Address,
    accounts: &[AccountView],
    _instruction_data: &[u8],
) -> ProgramResult {
    if accounts.len() < 4 {
        return Err(pinocchio::error::ProgramError::NotEnoughAccountKeys);
    }
    let payer = &accounts[0];
    let winner_queue_pda = &accounts[1];
    let _system_program = &accounts[2];
    let global_stats_pda = &accounts[3];

    if !payer.is_signer() {
        return Err(SeamError::MissingSignature.into());
    }

    super::assert_not_cpi()?;

    // Guard: init() must have been called first — GlobalStatsPDA must exist
    if !global_stats_pda.owned_by(program_id) {
        return Err(SeamError::InvalidAccount.into());
    }

    // Guard: WinnerQueuePDA must not already exist
    if winner_queue_pda.owned_by(program_id) {
        return Err(SeamError::AlreadyInitialized.into());
    }

    let winner_queue_bump =
        super::derive_and_verify(&[WINNER_QUEUE_SEED], program_id, winner_queue_pda)?;

    let rent = Rent::get()?;

    let wq_bump_bytes = [winner_queue_bump];
    let wq_seeds = [Seed::from(WINNER_QUEUE_SEED), Seed::from(&wq_bump_bytes)];
    let wq_signer = Signer::from(&wq_seeds);
    CreateAccount {
        from: payer,
        to: winner_queue_pda,
        lamports: rent.try_minimum_balance(WINNER_QUEUE_SIZE_BYTES)?,
        space: WINNER_QUEUE_SIZE_BYTES as u64,
        owner: program_id,
    }
    .invoke_signed(&[wq_signer])?;

    {
        let mut data = winner_queue_pda.try_borrow_mut()?;
        winner_queue::set_discriminator(&mut data);
        winner_queue::set_head(&mut data, 0);
        winner_queue::set_capacity(&mut data, WINNER_QUEUE_SIZE);
        winner_queue::set_total_wins(&mut data, 0);
    }

    Ok(())
}
