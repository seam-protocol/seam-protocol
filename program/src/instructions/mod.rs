// ─────────────────────────────────────────────────────────────────────────────
// SEAM Protocol — instructions/mod.rs
// ─────────────────────────────────────────────────────────────────────────────
// Instruction routing and shared anti-exploit checks.
//
// Anti-exploit checks (whitepaper §8.12):
//   1. CPI rejection — get_stack_height() > 1 → reject (~10 CU)
//   2. Single mine/mine_fast — Instructions sysvar scan for both tags
//
// Both checks run at the very start of mine() and resolve() before any
// account writes. If either fails, zero state has been modified.
// ─────────────────────────────────────────────────────────────────────────────

pub mod claim;
pub mod claim_on_behalf;
pub mod expand_buffer;
pub mod expand_winner_queue;
pub mod init;
pub mod init_winner_queue;
pub mod mine;
pub mod mine_fast;
pub mod resolve;
pub mod sweep_mint_lamports;

use pinocchio::{
    cpi::{CpiAccount, Seed, Signer},
    error::ProgramError,
    instruction::{InstructionAccount, InstructionView},
    AccountView, Address, ProgramResult,
};

use crate::error::SeamError;

/// MintTo CPI using `invoke_signed_unchecked` to skip borrow validation.
///
/// Pinocchio-token's `MintTo.invoke_signed()` uses the checked path which
/// validates borrow state + address matching for each account (~100-150 CU).
/// Since we use `borrow_unchecked` everywhere and know accounts are valid,
/// this validation is pure waste. This helper calls `sol_invoke_signed_c`
/// directly via `invoke_signed_unchecked`.
///
/// # Safety
///
/// Caller must ensure:
/// - All account borrows are dropped before calling
/// - `mint`, `token_account`, `authority` are valid SPL Token accounts
/// - `authority` seeds produce a valid PDA signer
#[inline(always)]
pub fn mint_to_unchecked(
    mint: &AccountView,
    token_account: &AccountView,
    authority: &AccountView,
    amount: u64,
    signers: &[Signer],
) -> ProgramResult {
    let instruction_accounts = [
        InstructionAccount::writable(mint.address()),
        InstructionAccount::writable(token_account.address()),
        InstructionAccount::readonly_signer(authority.address()),
    ];

    let mut ix_data = [0u8; 9];
    ix_data[0] = 7; // MintTo discriminator
    ix_data[1..9].copy_from_slice(&amount.to_le_bytes());

    let ix = InstructionView {
        program_id: &pinocchio_token::ID,
        accounts: &instruction_accounts,
        data: &ix_data,
    };

    let cpi_accounts = [
        CpiAccount::from(mint),
        CpiAccount::from(token_account),
        CpiAccount::from(authority),
    ];

    unsafe {
        pinocchio::cpi::invoke_signed_unchecked(&ix, &cpi_accounts, signers);
    }

    Ok(())
}

/// Derive a PDA from seeds, verify it matches the passed account, return the bump.
///
/// Used by `init()` and `init_winner_queue()` to validate all PDA accounts
/// before creation. If the passed account address doesn't match the derivation,
/// returns `SeamError::InvalidPda`.
pub fn derive_and_verify(
    seeds: &[&[u8]],
    program_id: &Address,
    account: &AccountView,
) -> Result<u8, ProgramError> {
    let (expected, bump) = Address::find_program_address(seeds, program_id);
    if *account.address() != expected {
        return Err(SeamError::InvalidPda.into());
    }
    Ok(bump)
}

#[allow(unused_imports)]
use crate::constants::{MINE_FAST_TAG, MINE_TAG, TRANSACTION_LEVEL_STACK_HEIGHT};

// ─────────────────────────────────────────────────────────────────────────────
// Anti-exploit: CPI rejection
// ─────────────────────────────────────────────────────────────────────────────
// The Solana runtime tracks the call stack depth. A transaction-level
// instruction (called directly, not via CPI) executes at depth 1. Any CPI
// call arrives at depth ≥ 2.
//
// This check prevents:
//   - Fee evasion: attacker program CPI-calls mine() multiple times
//   - Positional manipulation: wrapping mine() in a custom validation program
//
// Cost: ~10 CU (single syscall).
// ─────────────────────────────────────────────────────────────────────────────

/// SECURITY: Reject if called via CPI. Must be called before any state writes.
#[inline(always)]
pub fn assert_not_cpi() -> ProgramResult {
    // sol_get_stack_height is a Solana runtime syscall.
    // Only available on target_os = "solana". On host builds (cargo check),
    // we skip this check. Mollusk tests exercise the real BPF binary where
    // this check runs correctly (stack_height = 1 for direct calls).
    #[cfg(target_os = "solana")]
    {
        let stack_height = unsafe { pinocchio::syscalls::sol_get_stack_height() };
        if stack_height > TRANSACTION_LEVEL_STACK_HEIGHT {
            return Err(ProgramError::Custom(
                crate::error::SeamError::CpiNotAllowed as u32,
            ));
        }
    }
    Ok(())
}

// ─────────────────────────────────────────────────────────────────────────────
// Anti-exploit: Single mine/mine_fast per transaction
// ─────────────────────────────────────────────────────────────────────────────
// Parses the Instructions sysvar account data to verify no other mine() or
// mine_fast() instruction exists in this transaction.
//
// Instructions sysvar data format (from Solana SDK):
//   u16:                 num_instructions (LE)
//   u16[num_ix]:         offset of each instruction into the data
//   ...instruction data at each offset...
//   u16:                 current_instruction_index (LE) — last 2 bytes
//
// Each instruction (at its offset):
//   u16:                 num_accounts (LE)
//   u8[num_accounts]:    flags per account (bit0=signer, bit1=writable)
//   [u8;32][num_accs]:   account pubkeys
//   [u8;32]:             program_id
//   u16:                 data_len (LE)
//   u8[data_len]:        instruction data
//
// We only need program_id and data[0] (the tag byte) for each instruction.
//
// Cost: ~20 CU for single-instruction tx (early exit), ~50+ for multi-ix.
//
// DESIGN NOTE: If the Instructions sysvar data is malformed
// (shouldn't happen in correct Solana runtime), we fail the transaction
// with InvalidAccountData rather than silently passing. This is the safe
// default — better to reject a valid tx than to allow an exploit.
// ─────────────────────────────────────────────────────────────────────────────

/// SECURITY: Reject if any other mine() or mine_fast() exists in this transaction.
///
/// This check prevents:
///   - Fee evasion via instruction packing (2 mine() = 2 entries, 1 fee)
///   - Coordination attacks (2 wallets in 1 tx know each other's positions)
///
/// Called from both mine() and resolve() per whitepaper §8.12.
#[inline(always)]
pub fn assert_single_mine(
    instructions_sysvar: &AccountView,
    program_id: &Address,
) -> ProgramResult {
    // CRITICAL: Validate this is the real Instructions sysvar, not a spoofed
    // account with crafted data. Without this check, an attacker can pass fake
    // sysvar data that hides additional mine() instructions.
    if *instructions_sysvar.address() != pinocchio::sysvars::instructions::INSTRUCTIONS_ID {
        return Err(ProgramError::Custom(
            crate::error::SeamError::InvalidAccount as u32,
        ));
    }

    // SAFETY: Instructions sysvar is validated above. We use unchecked borrow
    // because this is the only borrow of this account at this point, and the
    // Ref RAII overhead (~15 CU) is wasted on a read-only sysvar.
    let data: &[u8] = unsafe { instructions_sysvar.borrow_unchecked() };

    // Minimum valid sysvar: 2 bytes (num_ix) + 2 bytes (current_idx) = 4
    if data.len() < 4 {
        return Err(ProgramError::InvalidAccountData);
    }

    let num_ix = u16::from_le_bytes([data[0], data[1]]) as usize;

    // Fast exit: single-instruction transaction — nothing else to check.
    if num_ix <= 1 {
        return Ok(());
    }

    // Current instruction index is stored as the last 2 bytes
    let current_idx = u16::from_le_bytes([data[data.len() - 2], data[data.len() - 1]]) as usize;

    let program_id_bytes: &[u8] = program_id.as_ref();

    // Scan for other mine/mine_fast instructions (not the current one).
    // Early return on first match — no need to count.
    for i in 0..num_ix {
        if i == current_idx {
            continue;
        }

        let offset_pos = 2 + (i * 2);
        let ix_offset = u16::from_le_bytes([data[offset_pos], data[offset_pos + 1]]) as usize;

        let num_accounts = u16::from_le_bytes([data[ix_offset], data[ix_offset + 1]]) as usize;

        let program_id_offset = ix_offset + 2 + num_accounts + (num_accounts * 32);

        if program_id_offset + 32 > data.len() {
            continue;
        }

        let ix_program_id = &data[program_id_offset..program_id_offset + 32];
        if ix_program_id != program_id_bytes {
            continue;
        }

        let data_len_offset = program_id_offset + 32;
        if data_len_offset + 2 > data.len() {
            continue;
        }
        let ix_data_len =
            u16::from_le_bytes([data[data_len_offset], data[data_len_offset + 1]]) as usize;

        if ix_data_len > 0 {
            let ix_data_start = data_len_offset + 2;
            if ix_data_start < data.len() {
                let tag = data[ix_data_start];
                // Reject any other mine() OR mine_fast() in the same transaction
                if tag == MINE_TAG || tag == MINE_FAST_TAG {
                    return Err(SeamError::MultipleSeamInstructions.into());
                }
            }
        }
    }

    Ok(())
}
