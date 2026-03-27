//! ─────────────────────────────────────────────────────────────────────────────
//! SEAM Protocol — instructions/claim.rs
//! ─────────────────────────────────────────────────────────────────────────────
//! Winner self-claim. O(1) lookup via ring buffer index.
//!
//! Instruction data:
//!   [0]     0x02              tag (CLAIM_TAG)
//!   [1..9]  slot              u64 LE — the slot the caller won
//!
//! Bumps read from on-chain accounts (not instruction data):
//!   mint_authority_bump → GlobalStatsPDA offset 2
//!   miner_pda_bump      → MinerAccountPDA offset 1
//!
//! Accounts:
//!   [0]  caller              Signer
//!   [1]  caller_miner_pda    Writable (update stats)
//!   [2]  caller_ata          Writable (receives 100% of winner share)
//!   [3]  winner_queue_pda    Writable (mark as claimed)
//!   [4]  mint                Writable (for MintTo)
//!   [5]  mint_authority_pda  Read-only (signer via invoke_signed)
//!   [6]  token_program       Read-only
//!   [7]  global_stats_pda    Writable (update total_minted)
//!
//! Flow:
//!   1. ring_index = slot % capacity
//!   2. Verify record.slot == slot (ring wrap collision guard)
//!   3. Verify record.pubkey == caller
//!   4. If already claimed → return Ok (idempotent no-op for batching)
//!   5. MintTo caller_ata: record.amount (100% — no bounty)
//!   6. Set claimed = 1
//!   7. Update MinerAccountPDA stats
//!   8. Emit ClaimEvent
//!
//! CU: ~6,009 (devnet-measured, with events)
//!
//! SECURITY NOTES:
//!   - claim() is NOT subject to the CPI or multi-instruction checks.
//!     Multiple claims in one transaction are legitimate (winner claiming
//!     several slots). Devlog Multi-Instruction Rule Table.
//!   - The slot verification (step 4) guards against ring wrap collision:
//!     slot X and slot X+capacity map to the same ring_index. Without this
//!     check, a malicious caller could claim someone else's reward.
//! ─────────────────────────────────────────────────────────────────────────────

use pinocchio::{
    cpi::{Seed, Signer},
    AccountView, Address, ProgramResult,
};

use crate::constants::*;
use crate::error::SeamError;
use crate::events;
use crate::state::{global_stats, miner_account, winner_queue};

/// Claims a slot reward as the winning miner.
///
/// O(1) ring buffer lookup at `slot % capacity`. Verifies the caller is the
/// recorded winner, mints 100% of the winner share to their ATA, and
/// updates their MinerAccountPDA lifetime stats.
///
/// # Accounts (8)
///
/// See module-level documentation for the full account list.
///
/// # Instruction data
///
/// `[0x02, slot: u64 LE]` — 9 bytes.
pub fn process(
    program_id: &Address,
    accounts: &[AccountView],
    instruction_data: &[u8],
) -> ProgramResult {
    // ── Parse instruction data ──────────────────────────────────────────
    // Only the slot is passed. Bumps are read from on-chain accounts:
    //   mint_authority_bump → GlobalStatsPDA offset 2
    //   miner_pda_bump      → MinerAccountPDA offset 1
    if instruction_data.len() < 9 {
        return Err(pinocchio::error::ProgramError::InvalidInstructionData);
    }
    let slot = u64::from_le_bytes([
        instruction_data[1],
        instruction_data[2],
        instruction_data[3],
        instruction_data[4],
        instruction_data[5],
        instruction_data[6],
        instruction_data[7],
        instruction_data[8],
    ]);

    // ── Parse accounts ──────────────────────────────────────────────────
    if accounts.len() < 8 {
        return Err(pinocchio::error::ProgramError::NotEnoughAccountKeys);
    }
    let caller = &accounts[0];
    let caller_miner_pda = &accounts[1];
    let caller_ata = &accounts[2];
    let winner_queue_pda = &accounts[3];
    let mint = &accounts[4];
    let mint_authority_pda = &accounts[5];
    let _token_program = &accounts[6];
    let global_stats_pda = &accounts[7];

    // SECURITY: Validate caller is signer ───────────────────────────────────────
    if !caller.is_signer() {
        return Err(SeamError::MissingSignature.into());
    }

    // SECURITY: Validate program-owned accounts ─────────────────────────────────
    if !winner_queue_pda.owned_by(program_id) {
        return Err(SeamError::InvalidAccount.into());
    }
    if !caller_miner_pda.owned_by(program_id) {
        return Err(SeamError::InvalidAccount.into());
    }
    if !global_stats_pda.owned_by(program_id) {
        return Err(SeamError::InvalidAccount.into());
    }

    // Read bumps from on-chain accounts. MinerAccountPDA derivation is
    // validated explicitly (create_program_address). mint_authority_pda
    // is validated implicitly by invoke_signed during MintTo CPI.
    let mint_auth_bump;
    let miner_pda_bump;
    {
        // SAFETY: global_stats_pda ownership validated above, not borrowed elsewhere.
        // Scoped — dropped before CPI.
        let gs_data = unsafe { global_stats_pda.borrow_unchecked() };
        if global_stats::get_discriminator(gs_data) != GLOBAL_STATS_DISC {
            return Err(SeamError::InvalidAccount.into());
        }
        mint_auth_bump = global_stats::get_mint_authority_bump(gs_data);
    }
    {
        // SAFETY: caller_miner_pda ownership validated above, not borrowed elsewhere.
        // Scoped — dropped before CPI.
        let data = unsafe { caller_miner_pda.borrow_unchecked() };
        if miner_account::get_discriminator(data) != MINER_ACCOUNT_DISC {
            return Err(SeamError::InvalidAccount.into());
        }
        if miner_account::get_owner(data) != caller.address().as_ref() {
            return Err(SeamError::InvalidAccount.into());
        }
        miner_pda_bump = miner_account::get_bump(data);
    }

    // Validate MinerAccountPDA derivation using stored bump
    let caller_key_bytes: &[u8] = caller.address().as_ref();
    let expected_miner_pda = Address::create_program_address(
        &[MINER_SEED, caller_key_bytes, &[miner_pda_bump]],
        program_id,
    )?;
    if *caller_miner_pda.address() != expected_miner_pda {
        return Err(SeamError::InvalidPda.into());
    }

    // NOTE: mint_authority_pda validated implicitly by invoke_signed (~50 CU saved).

    // ── O(1) ring buffer lookup ─────────────────────────────────────────
    let ring_pos;
    let (rec_slot, rec_pubkey, rec_amount, rec_claimed);
    {
        // SAFETY: winner_queue_pda ownership validated above, not borrowed elsewhere.
        // Scoped — dropped before CPI.
        let data = unsafe { winner_queue_pda.borrow_unchecked() };
        if winner_queue::get_discriminator(data) != WINNER_QUEUE_DISC {
            return Err(SeamError::InvalidAccount.into());
        }
        let wq_capacity = winner_queue::get_capacity(data);
        ring_pos = winner_queue::ring_index(slot, wq_capacity);
        rec_slot = winner_queue::get_rec_slot(data, ring_pos);
        rec_pubkey = {
            let pk = winner_queue::get_rec_pubkey(data, ring_pos);
            let mut buf = [0u8; 32];
            buf.copy_from_slice(pk);
            buf
        };
        rec_amount = winner_queue::get_rec_amount(data, ring_pos);
        rec_claimed = winner_queue::get_rec_claimed(data, ring_pos);
    }

    // SECURITY: Verify claim validity ───────────────────────────────────────────

    // 1. Slot must match exactly (ring wrap collision guard)
    if rec_slot != slot {
        return Err(SeamError::SlotMismatch.into());
    }

    // 2. Caller must be the winner
    if rec_pubkey != caller_key_bytes[..32] {
        return Err(SeamError::NotWinner.into());
    }

    // 3. Already claimed — idempotent no-op (allows batching multiple
    //    claims in one transaction without one failure killing the rest)
    if rec_claimed != 0 {
        return Ok(());
    }

    // ── MintTo: 100% of winner share ────────────────────────────────────
    if rec_amount > 0 {
        let bump_bytes = [mint_auth_bump];
        let signer_seeds = [Seed::from(MINT_AUTHORITY_SEED), Seed::from(&bump_bytes)];
        let signer = Signer::from(&signer_seeds);
        super::mint_to_unchecked(mint, caller_ata, mint_authority_pda, rec_amount, &[signer])?;
    }

    // ── Mark as claimed ─────────────────────────────────────────────────
    {
        // SAFETY: winner_queue_pda ownership validated above, no concurrent borrows.
        // After CPI — safe to borrow mutably.
        let data = unsafe { winner_queue_pda.borrow_unchecked_mut() };
        winner_queue::set_rec_claimed(data, ring_pos, 1);
    }

    // ── Update MinerAccountPDA stats ────────────────────────────────────
    {
        // SAFETY: caller_miner_pda ownership validated above, no concurrent borrows.
        // After CPI — safe to borrow mutably.
        let data = unsafe { caller_miner_pda.borrow_unchecked_mut() };
        let total_earned = miner_account::get_total_earned(data);
        miner_account::set_total_earned(
            data,
            total_earned
                .checked_add(rec_amount)
                .ok_or(SeamError::ArithmeticOverflow)?,
        );
        let total_claimed = miner_account::get_total_claimed(data);
        miner_account::set_total_claimed(
            data,
            total_claimed
                .checked_add(rec_amount)
                .ok_or(SeamError::ArithmeticOverflow)?,
        );
        miner_account::set_last_win_slot(data, slot);
        let wins = miner_account::get_wins(data);
        miner_account::set_wins(
            data,
            wins.checked_add(1).ok_or(SeamError::ArithmeticOverflow)?,
        );
    }

    // ── Update GlobalStatsPDA total_minted ────────────────────────────
    if rec_amount > 0 {
        // SAFETY: global_stats_pda ownership validated above, no concurrent borrows.
        // After CPI — safe to borrow mutably.
        let gs_data = unsafe { global_stats_pda.borrow_unchecked_mut() };
        let total_minted = global_stats::get_total_minted(gs_data);
        global_stats::set_total_minted(
            gs_data,
            total_minted
                .checked_add(rec_amount)
                .ok_or(SeamError::ArithmeticOverflow)?,
        );
    }

    // ── Emit ClaimEvent ─────────────────────────────────────────────────
    events::emit_claim(0, caller_key_bytes, rec_amount, slot);

    Ok(())
}
