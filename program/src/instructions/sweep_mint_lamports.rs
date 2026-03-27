//! ─────────────────────────────────────────────────────────────────────────────
//! SEAM Protocol — instructions/sweep_mint_lamports.rs
//! ─────────────────────────────────────────────────────────────────────────────
//! Permissionless recovery of excess lamports accidentally sent to the SEAM
//! mint account. Calls P-Token's WithdrawExcessLamports (discriminator 38),
//! signed by the mint_authority_pda via invoke_signed.
//!
//! Anyone can call this. The caller receives the excess lamports. This turns
//! accidental SOL loss into a permissionless incentive — bots will monitor
//! the mint and sweep as soon as excess appears.
//!
//! Instruction data:
//!   [0]  0x07              tag (SWEEP_MINT_LAMPORTS_TAG)
//!
//! Accounts:
//!   [0]  caller             Signer (pays tx fee)
//!   [1]  mint               SEAM mint PDA (writable — lamports debited)
//!   [2]  destination        Writable — receives excess lamports
//!   [3]  mint_authority_pda Read-only (signer via invoke_signed)
//!   [4]  global_stats_pda   Read-only (provides mint_authority_bump)
//!   [5]  token_program      SPL Token / P-Token
//! ─────────────────────────────────────────────────────────────────────────────

use pinocchio::{
    cpi::{Seed, Signer},
    instruction::{InstructionAccount, InstructionView},
    AccountView, Address, ProgramResult,
};

use crate::constants::*;
use crate::error::SeamError;
use crate::state::global_stats;

/// P-Token WithdrawExcessLamports instruction discriminator.
const WITHDRAW_EXCESS_LAMPORTS_DISC: u8 = 38;

/// Sweep excess lamports from the SEAM mint to the destination account.
///
/// Permissionless — anyone can call. The P-Token program computes the
/// rent-exempt minimum and transfers only the excess. If no excess
/// exists, the CPI will return an error (no silent no-op).
///
/// # Accounts (6)
///
/// See module-level documentation for the full account list.
///
/// # Instruction data
///
/// `[0x07]` — one byte.
pub fn process(
    program_id: &Address,
    accounts: &[AccountView],
    _instruction_data: &[u8],
) -> ProgramResult {
    if accounts.len() < 6 {
        return Err(pinocchio::error::ProgramError::NotEnoughAccountKeys);
    }

    let caller = &accounts[0];
    let mint = &accounts[1];
    let destination = &accounts[2];
    let mint_authority_pda = &accounts[3];
    let global_stats_pda = &accounts[4];
    let _token_program = &accounts[5];

    if !caller.is_signer() {
        return Err(SeamError::MissingSignature.into());
    }

    // GlobalStatsPDA must exist and be program-owned
    if !global_stats_pda.owned_by(program_id) {
        return Err(SeamError::InvalidAccount.into());
    }

    let mint_auth_bump: u8;
    {
        let gs_data: &[u8] = unsafe { global_stats_pda.borrow_unchecked() };
        if global_stats::get_discriminator(gs_data) != GLOBAL_STATS_DISC {
            return Err(SeamError::InvalidAccount.into());
        }
        mint_auth_bump = global_stats::get_mint_authority_bump(gs_data);
    }

    // Verify mint is the actual SEAM mint PDA — prevents sweeping arbitrary mints.
    let (expected_mint, _) = Address::find_program_address(&[VANITY_SEED], program_id);
    if *mint.address() != expected_mint {
        return Err(SeamError::InvalidAccount.into());
    }

    // P-Token WithdrawExcessLamports (discriminator 38)
    // Accounts: [0] source (mint, writable), [1] destination (writable), [2] authority (signer)
    let instruction_accounts = [
        InstructionAccount::writable(mint.address()),
        InstructionAccount::writable(destination.address()),
        InstructionAccount::readonly_signer(mint_authority_pda.address()),
    ];

    let ix_data = [WITHDRAW_EXCESS_LAMPORTS_DISC];

    let ix = InstructionView {
        program_id: &pinocchio_token::ID,
        accounts: &instruction_accounts,
        data: &ix_data,
    };

    let bump_bytes = [mint_auth_bump];
    let signer_seeds = [Seed::from(MINT_AUTHORITY_SEED), Seed::from(&bump_bytes)];
    let signer = Signer::from(&signer_seeds);

    let cpi_accounts = [mint, destination, mint_authority_pda];

    // invoke_signed (checked) — propagates CPI errors correctly.
    // Unlike mint_to_unchecked in the hot path, this instruction is called
    // rarely and correctness matters more than saving ~100 CU.
    pinocchio::cpi::invoke_signed(&ix, &cpi_accounts, &[signer])?;

    Ok(())
}
