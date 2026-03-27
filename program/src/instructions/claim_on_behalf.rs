//! ─────────────────────────────────────────────────────────────────────────────
//! SEAM Protocol — instructions/claim_on_behalf.rs
//! ─────────────────────────────────────────────────────────────────────────────
//! Third-party claim with 5% bounty. Allows bots to claim on behalf of
//! winners who haven't claimed yet.
//!
//! Instruction data:
//!   [0]     0x03              tag (CLAIM_ON_BEHALF_TAG)
//!   [1..9]  slot              u64 LE — the slot the winner won
//!
//! Bumps read from on-chain accounts (not instruction data):
//!   mint_authority_bump  → GlobalStatsPDA offset 2
//!   winner_miner_bump    → winner's MinerAccountPDA offset 1
//!
//! Accounts:
//!   [0]  caller              Signer (the claim bot)
//!   [1]  winner_miner_pda    Writable (update winner's stats)
//!   [2]  winner_ata          Writable (receives 95% of winner share)
//!   [3]  caller_ata          Writable (receives 5% bounty)
//!   [4]  winner_queue_pda    Writable (mark as claimed)
//!   [5]  mint                Writable
//!   [6]  mint_authority_pda  Read-only
//!   [7]  token_program       Read-only
//!   [8]  global_stats_pda    Writable (update total_minted)
//!
//! Flow:
//!   1. Read WinnerRecord at ring_index = slot % capacity
//!   2. Verify record.slot == slot (ring wrap guard)
//!   3. If already claimed → return Ok (idempotent no-op for batching)
//!   4. Extract winner_pubkey from record
//!   5. Validate winner_miner_pda matches the winner
//!   6. Validate winner_ata (owner, mint, frozen — NO canonical ATA enforcement)
//!   7. bounty = amount * 5 / 100 (winner gets rounding benefit)
//!   8. MintTo winner_ata: amount - bounty (95%)
//!   9. MintTo caller_ata: bounty (5%)
//!   10. Set claimed = 1
//!   11. Update winner's MinerAccountPDA stats
//!   12. Emit ClaimEvent (claim_type=1)
//!
//! CU: ~7,653 (devnet-measured, with events)
//!
//! SECURITY NOTES (whitepaper §3.6):
//!   - Do NOT enforce canonical ATA. The 3 ownership checks (token program
//!     owner, SEAM mint, winner pubkey) are sufficient. Enforcing canonical
//!     ATA would lock out Squads multisigs, program wallets, and institutional
//!     custody solutions.
//!   - Frozen account check at offset 108 (SPL Token Account state byte).
//!   - winner_pubkey comes from the WinnerRecord, not from instruction data.
//!     This prevents impersonation.
//!
//! DESIGN NOTE:
//!   - If bounty calculates to 0 (e.g., amount = 1 grain, 1 * 5 / 100 = 0),
//!     the caller still pays the tx fee but earns no bounty. The full amount
//!     goes to the winner. This is correct: the bot chose to claim a tiny
//!     reward and accepted the risk.
//! ─────────────────────────────────────────────────────────────────────────────

use pinocchio::{
    cpi::{Seed, Signer},
    AccountView, Address, ProgramResult,
};
use crate::constants::*;
use crate::error::SeamError;
use crate::events;
use crate::state::{global_stats, miner_account, winner_queue};

/// Claims a slot reward on behalf of a winner, earning a 5% bounty.
///
/// The winner receives 95% of their reward; the caller (bot) receives 5%.
/// Validates the winner ATA for ownership, mint, and frozen status without
/// enforcing canonical ATA derivation.
///
/// # Accounts (9)
///
/// See module-level documentation for the full account list.
///
/// # Instruction data
///
/// `[0x03, slot: u64 LE]` — 9 bytes.
pub fn process(
    program_id: &Address,
    accounts: &[AccountView],
    instruction_data: &[u8],
) -> ProgramResult {
    // ── Parse instruction data ──────────────────────────────────────────
    // Only the slot is passed. Bumps are read from on-chain accounts:
    //   mint_authority_bump  → GlobalStatsPDA offset 2
    //   winner_miner_bump    → winner's MinerAccountPDA offset 1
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
    if accounts.len() < 9 {
        return Err(pinocchio::error::ProgramError::NotEnoughAccountKeys);
    }
    let caller = &accounts[0];
    let winner_miner_pda = &accounts[1];
    let winner_ata = &accounts[2];
    let caller_ata = &accounts[3];
    let winner_queue_pda = &accounts[4];
    let mint = &accounts[5];
    let mint_authority_pda = &accounts[6];
    let token_program = &accounts[7];
    let global_stats_pda = &accounts[8];

    // SECURITY: Validate caller is signer ───────────────────────────────────────
    if !caller.is_signer() {
        return Err(SeamError::MissingSignature.into());
    }

    // SECURITY: Validate program-owned accounts ─────────────────────────────────
    if !winner_queue_pda.owned_by(program_id) {
        return Err(SeamError::InvalidAccount.into());
    }
    if !winner_miner_pda.owned_by(program_id) {
        return Err(SeamError::InvalidAccount.into());
    }
    if !global_stats_pda.owned_by(program_id) {
        return Err(SeamError::InvalidAccount.into());
    }

    // Read mint_authority_bump from GlobalStatsPDA. mint_authority_pda is
    // validated implicitly by invoke_signed during MintTo CPI.
    let mint_auth_bump;
    {
        // SAFETY: global_stats_pda ownership validated above, not borrowed elsewhere.
        // Scoped — dropped before CPI.
        let gs_data = unsafe { global_stats_pda.borrow_unchecked() };
        if global_stats::get_discriminator(gs_data) != GLOBAL_STATS_DISC {
            return Err(SeamError::InvalidAccount.into());
        }
        mint_auth_bump = global_stats::get_mint_authority_bump(gs_data);
    }
    // NOTE: mint_authority_pda validated implicitly by invoke_signed (~50 CU saved).

    // ── O(1) ring buffer lookup ─────────────────────────────────────────
    let ring_pos;
    let (rec_slot, winner_pubkey, rec_amount, rec_claimed);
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
        winner_pubkey = {
            let pk = winner_queue::get_rec_pubkey(data, ring_pos);
            let mut buf = [0u8; 32];
            buf.copy_from_slice(pk);
            buf
        };
        rec_amount = winner_queue::get_rec_amount(data, ring_pos);
        rec_claimed = winner_queue::get_rec_claimed(data, ring_pos);
    }

    // SECURITY: Verify claim validity ───────────────────────────────────────────

    // 1. Slot must match exactly
    if rec_slot != slot {
        return Err(SeamError::SlotMismatch.into());
    }

    // 2. Already claimed — idempotent no-op (allows batching multiple
    //    claim_on_behalf calls without one failure killing the rest)
    if rec_claimed != 0 {
        return Ok(());
    }

    // 3. Validate winner's MinerAccountPDA — read bump from stored data
    let winner_miner_bump;
    {
        // SAFETY: winner_miner_pda ownership validated above, not borrowed elsewhere.
        // Scoped — dropped before CPI.
        let data = unsafe { winner_miner_pda.borrow_unchecked() };
        if miner_account::get_discriminator(data) != MINER_ACCOUNT_DISC {
            return Err(SeamError::InvalidAccount.into());
        }
        if miner_account::get_owner(data) != &winner_pubkey[..] {
            return Err(SeamError::InvalidAccount.into());
        }
        winner_miner_bump = miner_account::get_bump(data);
    }

    // Validate winner_miner_pda derivation using stored bump
    let expected_winner_pda = Address::create_program_address(
        &[MINER_SEED, &winner_pubkey, &[winner_miner_bump]],
        program_id,
    )?;
    if *winner_miner_pda.address() != expected_winner_pda {
        return Err(SeamError::InvalidPda.into());
    }

    // SECURITY: Validate winner_ata ─────────────────────────────────────────────
    // Three checks per whitepaper §3.6:
    //   1. Owned by token program
    //   2. Mint == SEAM mint
    //   3. Owner == winner pubkey
    //   4. Not frozen
    // Do NOT enforce canonical ATA derivation.
    validate_winner_ata(winner_ata, &winner_pubkey, mint, token_program)?;

    // ── Calculate bounty ────────────────────────────────────────────────
    // bounty = amount * 5 / 100 (integer division — winner gets rounding benefit)
    // winner_net = amount - bounty
    let bounty = rec_amount
        .checked_mul(CLAIM_BOUNTY_NUM)
        .and_then(|v| v.checked_div(CLAIM_BOUNTY_DEN))
        .ok_or(SeamError::ArithmeticOverflow)?;
    let winner_net = rec_amount
        .checked_sub(bounty)
        .ok_or(SeamError::ArithmeticOverflow)?;

    // ── MintTo: 95% to winner ───────────────────────────────────────────
    let bump_bytes = [mint_auth_bump];
    let signer_seeds = [Seed::from(MINT_AUTHORITY_SEED), Seed::from(&bump_bytes)];
    let signer = Signer::from(&signer_seeds);
    if winner_net > 0 {
        super::mint_to_unchecked(mint, winner_ata, mint_authority_pda, winner_net, &[signer])?;
    }

    // ── MintTo: 5% bounty to caller ────────────────────────────────────
    if bounty > 0 {
        let signer2 = Signer::from(&signer_seeds);
        super::mint_to_unchecked(mint, caller_ata, mint_authority_pda, bounty, &[signer2])?;
    }

    // ── Mark as claimed ─────────────────────────────────────────────────
    {
        // SAFETY: winner_queue_pda ownership validated above, no concurrent borrows.
        // After both CPIs — safe to borrow mutably.
        let data = unsafe { winner_queue_pda.borrow_unchecked_mut() };
        winner_queue::set_rec_claimed(data, ring_pos, 1);
    }

    // ── Update winner's MinerAccountPDA stats ───────────────────────────
    {
        // SAFETY: winner_miner_pda ownership validated above, no concurrent borrows.
        // After both CPIs — safe to borrow mutably.
        let data = unsafe { winner_miner_pda.borrow_unchecked_mut() };
        let total_earned = miner_account::get_total_earned(data);
        // total_earned tracks what the winner earned (before bounty deduction)
        miner_account::set_total_earned(
            data,
            total_earned
                .checked_add(rec_amount)
                .ok_or(SeamError::ArithmeticOverflow)?,
        );
        let total_claimed = miner_account::get_total_claimed(data);
        // total_claimed tracks what the winner actually received
        miner_account::set_total_claimed(
            data,
            total_claimed
                .checked_add(winner_net)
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
    // Both winner_net and bounty were minted — track the full amount.
    let total_just_minted = winner_net
        .checked_add(bounty)
        .ok_or(SeamError::ArithmeticOverflow)?;
    if total_just_minted > 0 {
        // SAFETY: global_stats_pda ownership validated above, no concurrent borrows.
        // After both CPIs — safe to borrow mutably.
        let gs_data = unsafe { global_stats_pda.borrow_unchecked_mut() };
        let total_minted = global_stats::get_total_minted(gs_data);
        global_stats::set_total_minted(
            gs_data,
            total_minted
                .checked_add(total_just_minted)
                .ok_or(SeamError::ArithmeticOverflow)?,
        );
    }

    // ── Emit ClaimEvent (claim_type = 1: on_behalf) ─────────────────────
    events::emit_claim(1, &winner_pubkey, winner_net, slot);

    Ok(())
}

// ─────────────────────────────────────────────────────────────────────────────
// winner_ata validation
// ─────────────────────────────────────────────────────────────────────────────
// Validates that the passed token account:
//   1. Is owned by the token program
//   2. Has the SEAM mint
//   3. Has the winner as owner
//   4. Is not frozen
//
// Does NOT enforce canonical ATA derivation. This allows multisigs, program
// wallets, and institutional custody solutions.
//
// Token account layout (SPL Token):
//   [0..32]   mint         Address
//   [32..64]  owner        Address
//   [64..72]  amount       u64
//   [72..73]  delegate     Option<Address> discriminator
//   ...
//   [108]     state        u8 (0=uninitialized, 1=initialized, 2=frozen)
// ─────────────────────────────────────────────────────────────────────────────

fn validate_winner_ata(
    winner_ata: &AccountView,
    winner_pubkey: &[u8; 32],
    mint: &AccountView,
    token_program: &AccountView,
) -> ProgramResult {
    // 1. Account must be owned by the token program
    if !winner_ata.owned_by(token_program.address()) {
        return Err(SeamError::InvalidTokenAccount.into());
    }

    // SAFETY: winner_ata ownership validated above (owned by token program).
    // No concurrent borrows — read-only access for field validation.
    let data = unsafe { winner_ata.borrow_unchecked() };
    // 2. Minimum data length for a token account
    if data.len() < 72 {
        return Err(SeamError::InvalidTokenAccount.into());
    }

    // 3. Mint must be SEAM mint (bytes 0..32)
    if &data[0..32] != mint.address().as_ref() {
        return Err(SeamError::WrongMint.into());
    }

    // 4. Owner must be winner pubkey (bytes 32..64)
    if &data[32..64] != &winner_pubkey[..] {
        return Err(SeamError::WrongOwner.into());
    }

    // 5. Account must not be frozen (state byte at offset 108)
    // State: 0=uninitialized, 1=initialized, 2=frozen
    // Note: With freeze_authority = None on our mint, freezing SEAM accounts
    // is impossible. But we check defensively in case the token program
    // implementation allows freeze via other means.
    if data.len() > 108 && data[108] == 2 {
        return Err(SeamError::FrozenAccount.into());
    }

    Ok(())
}
