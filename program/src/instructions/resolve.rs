//! ─────────────────────────────────────────────────────────────────────────────
//! SEAM Protocol — instructions/resolve.rs
//! ─────────────────────────────────────────────────────────────────────────────
//! Contains:
//!   1. Shared resolution logic (execute_resolution) — used by both mine() and
//!      the standalone resolve() instruction.
//!   2. Standalone resolve() instruction entry point.
//!
//! Resolution branch (whitepaper §3.4):
//!   1. Set is_resolving reentrancy guard
//!   2. Read entry_count N
//!   3. If N == 0: credit full reward to BurnTracker
//!   4. Else:
//!      a. Forfeiture check at ring_index(resolved_slot)
//!      b. Select winner at floor(N/2)
//!      c. If resolver == winner (auto-claim):
//!         - Single MintTo for 100% to caller's ATA
//!         - WinnerRecord written as claimed=1
//!         - MinerAccountPDA stats updated
//!         - Emit ResolutionEvent (indexers detect auto-claim via resolver==winner)
//!      d. Else (normal):
//!         - Write WinnerRecord to ring buffer (unclaimed)
//!         - MintTo 30% resolver reward to caller's ATA
//!         - Emit ResolutionEvent
//!   5. Handle skipped slots (bounded loop through era boundaries)
//!   6. Check/apply era boundary halvings
//!   7. Reset MiningSlotPDA header (clears is_resolving + entry_count)
//!   8. Update GlobalStatsPDA
//!
//! Standalone resolve() instruction data:
//!   [0]  0x01              tag (no bumps — read from GlobalStatsPDA)
//!
//! Standalone resolve() accounts:
//!   [0]  caller              Signer, Writable
//!   [1]  caller_ata          Writable (resolver reward)
//!   [2]  mining_slot_pda     Writable
//!   [3]  winner_queue_pda    Writable
//!   [4]  global_stats_pda    Writable
//!   [5]  burn_tracker_pda    Writable
//!   [6]  mint                Writable
//!   [7]  mint_authority_pda  Read-only
//!   [8]  token_program       Read-only
//!   [9]  instructions_sysvar Read-only
//!
//! RESOLUTION FAILURE PHILOSOPHY (whitepaper §3.4):
//! Resolution fails the entire transaction if it encounters an error. Errors
//! are NEVER swallowed. This is critical for Jito bundle economics: resolver
//! bots use bundles that revert on failure (zero tips paid). If resolution
//! swallowed errors, bots would pay tips on failed attempts.
//!
//! DESIGN NOTES:
//!   - If current_reward is 0 (post era ~27), resolution still runs but mints
//!     0 tokens. The protocol continues functioning; it just doesn't pay.
//!   - If skipped slots cross multiple era boundaries (e.g., multi-year outage),
//!     the burn loop handles it correctly with O(era_count) iterations (max ~30).
//!   - Forfeiture check: the amount > 0 guard prevents no-op writes on the
//!     first ring wrap when positions have never been written (whitepaper §8.6).
//! ─────────────────────────────────────────────────────────────────────────────

use pinocchio::{
    cpi::{Seed, Signer},
    sysvars::{clock::Clock, Sysvar},
    AccountView, Address, ProgramResult,
};

use crate::constants::*;
use crate::error::SeamError;
use crate::events;
use crate::state::{burn_tracker, global_stats, miner_account, mining_slot, winner_queue};

// ─────────────────────────────────────────────────────────────────────────────
// Shared resolution logic
// ─────────────────────────────────────────────────────────────────────────────

/// Execute the full resolution sequence for the previous slot.
///
/// This function is called by both mine() and the standalone resolve()
/// instruction. It handles everything: winner selection, reward minting,
/// forfeiture, skipped slots, era transitions, and header reset.
///
/// # Auto-claim optimization
///
/// When `caller_miner_pda` is `Some` and the resolver is also the winner
/// (resolver_pubkey == winner at floor(N/2)), a single MintTo for 100%
/// of the slot reward is issued instead of the normal 30% resolver share.
/// The WinnerRecord is written as already claimed, and the MinerAccountPDA
/// stats are updated immediately — eliminating the need for a separate
/// claim() transaction.
///
/// # Arguments
/// - `program_id`: The SEAM program ID
/// - `resolver_pubkey`: The caller who triggered resolution (earns 30%)
/// - `caller_ata`: Resolver's token ATA (receives reward)
/// - `mining_slot_pda`: MiningSlotPDA account
/// - `winner_queue_pda`: WinnerQueuePDA account
/// - `global_stats_pda`: GlobalStatsPDA account
/// - `burn_tracker_pda`: BurnTrackerPDA account
/// - `mint`: SEAM mint account
/// - `mint_authority_pda`: Mint authority PDA (signs MintTo)
/// - `token_program`: SPL Token / P-Token program
/// - `current_slot`: The current Solana slot (new slot being mined)
/// - `caller_miner_pda`: If Some, enables auto-claim when resolver == winner
#[allow(clippy::too_many_arguments)]
pub fn execute_resolution(
    program_id: &Address,
    resolver_pubkey: &[u8],
    caller_ata: &AccountView,
    mining_slot_pda: &AccountView,
    winner_queue_pda: &AccountView,
    global_stats_pda: &AccountView,
    burn_tracker_pda: &AccountView,
    mint: &AccountView,
    mint_authority_pda: &AccountView,
    _token_program: &AccountView,
    current_slot: u64,
    caller_miner_pda: Option<&AccountView>,
) -> ProgramResult {
    // ── Read all state in combined borrows (CU optimization) ─────────
    // Combine reads + reentrancy guard + winner selection into minimal
    // borrows. All borrows released before any CPI.
    let (entry_count, resolved_slot);
    let (genesis_slot, mut current_era, mut current_reward, last_resolved_slot, total_minted);
    let mint_auth_bump: u8;
    let mut winner_pubkey = [0u8; 32];
    let winning_index: u32;

    // ── Combined mining_slot borrow: read state + reentrancy + winner ──
    {
        // SAFETY: mining_slot_pda ownership+disc validated by caller (mine/resolve).
        // Not borrowed elsewhere. Scoped — dropped before any CPI.
        let ms_data = unsafe { mining_slot_pda.borrow_unchecked_mut() };
        entry_count = mining_slot::get_entry_count(ms_data);
        resolved_slot = mining_slot::get_slot_number(ms_data);

        // SECURITY: Reentrancy guard
        if mining_slot::get_is_resolving(ms_data) != 0 {
            return Err(SeamError::Reentrancy.into());
        }
        mining_slot::set_is_resolving(ms_data, 1);

        // Read winner entry (if any) while we have the borrow
        if entry_count > 0 {
            winning_index = entry_count / 2;
            let pk_slice = mining_slot::get_entry_pubkey(ms_data, winning_index);
            winner_pubkey.copy_from_slice(pk_slice);
        } else {
            winning_index = 0;
        }
    }

    // ── Combined global_stats read: discriminator + all fields ──────
    {
        // SAFETY: global_stats_pda ownership validated by caller. Not borrowed elsewhere.
        let gs_data = unsafe { global_stats_pda.borrow_unchecked() };
        if global_stats::get_discriminator(gs_data) != GLOBAL_STATS_DISC {
            return Err(SeamError::InvalidAccount.into());
        }
        genesis_slot = global_stats::get_genesis_slot(gs_data);
        current_era = global_stats::get_current_era(gs_data);
        current_reward = global_stats::get_current_reward(gs_data);
        last_resolved_slot = global_stats::get_last_resolved_slot(gs_data);
        total_minted = global_stats::get_total_minted(gs_data);
        mint_auth_bump = global_stats::get_mint_authority_bump(gs_data);
    }

    // NOTE: mint_authority_pda is validated implicitly by invoke_signed —
    // the runtime recomputes the PDA from our signer seeds and verifies the
    // address matches. Explicit create_program_address would be redundant (~50 CU).

    // ── Discriminator + capacity checks for WQ, discriminator for BT ──
    let wq_capacity: u32;
    {
        // SAFETY: ownership validated by caller, no concurrent borrows.
        let wq_data = unsafe { winner_queue_pda.borrow_unchecked() };
        if winner_queue::get_discriminator(wq_data) != WINNER_QUEUE_DISC {
            return Err(SeamError::InvalidAccount.into());
        }
        wq_capacity = winner_queue::get_capacity(wq_data);
    }
    {
        let bt_data = unsafe { burn_tracker_pda.borrow_unchecked() };
        if burn_tracker::get_discriminator(bt_data) != BURN_TRACKER_DISC {
            return Err(SeamError::InvalidAccount.into());
        }
    }

    // ── Reward calculation ──────────────────────────────────────────────
    let resolver_reward = current_reward
        .checked_mul(RESOLVER_SHARE_NUM)
        .and_then(|v| v.checked_div(RESOLVER_SHARE_DEN))
        .ok_or(SeamError::ArithmeticOverflow)?;
    let winner_reward = current_reward
        .checked_sub(resolver_reward)
        .ok_or(SeamError::ArithmeticOverflow)?;

    let mut minted_this_resolution: u64 = 0;

    // ── Process previous slot ───────────────────────────────────────────
    if entry_count == 0 {
        // No mining activity — full reward to BurnTracker.
        let bt_data = unsafe { burn_tracker_pda.borrow_unchecked_mut() };
        let burned = burn_tracker::get_total_burned(bt_data);
        burn_tracker::set_total_burned(
            bt_data,
            burned
                .checked_add(current_reward)
                .ok_or(SeamError::ArithmeticOverflow)?,
        );
    } else {
        let write_pos = winner_queue::ring_index(resolved_slot, wq_capacity);

        // ── Forfeiture check at write position ──────────────────────
        // Short-circuit: read claimed first, skip other reads if already claimed
        // (common case after ring wraps — saves ~6 CU per resolution).
        {
            let wq_data = unsafe { winner_queue_pda.borrow_unchecked() };
            let existing_claimed = winner_queue::get_rec_claimed(wq_data, write_pos);
            if existing_claimed == 0 {
                let existing_amount = winner_queue::get_rec_amount(wq_data, write_pos);
                if existing_amount > 0 {
                    let existing_slot = winner_queue::get_rec_slot(wq_data, write_pos);
                    let bt_data = unsafe { burn_tracker_pda.borrow_unchecked_mut() };
                    let burned = burn_tracker::get_total_burned(bt_data);
                    burn_tracker::set_total_burned(
                        bt_data,
                        burned
                            .checked_add(existing_amount)
                            .ok_or(SeamError::ArithmeticOverflow)?,
                    );
                    events::emit_forfeiture(existing_slot, existing_amount, resolver_pubkey);
                }
            }
        }

        // winner_pubkey and winning_index already read above

        // ── Auto-claim check: is resolver also the winner? ──────────
        let is_auto_claim =
            caller_miner_pda.is_some() && winner_pubkey[..] == resolver_pubkey[..];

        if is_auto_claim {
            // ── AUTO-CLAIM: resolver IS the winner ──────────────────
            // Single MintTo for 100% of the slot reward (saves one CPI).
            // WinnerRecord written as already claimed (preserves analytics).

            // Write WinnerRecord with claimed=1 (pre-claimed)
            {
                // SAFETY: scoped, dropped before MintTo CPI below.
                let wq_data = unsafe { winner_queue_pda.borrow_unchecked_mut() };
                winner_queue::write_record(wq_data, write_pos, resolved_slot, &winner_pubkey, winner_reward);
                winner_queue::set_rec_claimed(wq_data, write_pos, 1);
                let new_head = write_pos.wrapping_add(1) % wq_capacity;
                winner_queue::set_head(wq_data, new_head);
                let total = winner_queue::get_total_wins(wq_data);
                winner_queue::set_total_wins(wq_data, total.checked_add(1).ok_or(SeamError::ArithmeticOverflow)?);
            }

            // Single MintTo: 100% of current_reward to caller's ATA
            if current_reward > 0 {
                let bump_bytes = [mint_auth_bump];
                let signer_seeds =
                    [Seed::from(MINT_AUTHORITY_SEED), Seed::from(&bump_bytes)];
                let signer = Signer::from(&signer_seeds);
                super::mint_to_unchecked(
                    mint, caller_ata, mint_authority_pda, current_reward, &[signer],
                )?;

                minted_this_resolution = current_reward;
            }

            // Update MinerAccountPDA stats (same writes as claim())
            let miner_pda = caller_miner_pda.unwrap();
            {
                // SAFETY: miner_pda validated in mine.rs, after MintTo CPI.
                let data = unsafe { miner_pda.borrow_unchecked_mut() };
                let total_earned = miner_account::get_total_earned(data);
                miner_account::set_total_earned(
                    data,
                    total_earned
                        .checked_add(winner_reward)
                        .ok_or(SeamError::ArithmeticOverflow)?,
                );
                let total_claimed = miner_account::get_total_claimed(data);
                miner_account::set_total_claimed(
                    data,
                    total_claimed
                        .checked_add(winner_reward)
                        .ok_or(SeamError::ArithmeticOverflow)?,
                );
                miner_account::set_last_win_slot(data, resolved_slot);
                let wins = miner_account::get_wins(data);
                miner_account::set_wins(data, wins.checked_add(1).ok_or(SeamError::ArithmeticOverflow)?);
            }

            // Emit ResolutionEvent only (no ClaimEvent for auto-claim)
            events::emit_resolution(
                resolved_slot,
                &winner_pubkey,
                winning_index,
                entry_count,
                winner_reward,
                resolver_reward,
                resolver_pubkey,
                current_era,
            );
            // No ClaimEvent emitted for auto-claim — the ResolutionEvent
            // already contains winner, resolver, and amounts. Indexers detect
            // auto-claim by checking resolver_pubkey == winner_pubkey.
        } else {
            // ── Normal resolution: separate resolver and winner ──────
            // Write WinnerRecord as unclaimed for later claim().

            {
                // SAFETY: scoped, dropped before MintTo CPI below.
                let wq_data = unsafe { winner_queue_pda.borrow_unchecked_mut() };
                winner_queue::write_record(wq_data, write_pos, resolved_slot, &winner_pubkey, winner_reward);
                let new_head = write_pos.wrapping_add(1) % wq_capacity;
                winner_queue::set_head(wq_data, new_head);
                let total = winner_queue::get_total_wins(wq_data);
                winner_queue::set_total_wins(wq_data, total.checked_add(1).ok_or(SeamError::ArithmeticOverflow)?);
            }

            // MintTo: 30% resolver reward to caller's ATA
            if resolver_reward > 0 {
                let bump_bytes = [mint_auth_bump];
                let signer_seeds =
                    [Seed::from(MINT_AUTHORITY_SEED), Seed::from(&bump_bytes)];
                let signer = Signer::from(&signer_seeds);
                super::mint_to_unchecked(
                    mint, caller_ata, mint_authority_pda, resolver_reward, &[signer],
                )?;

                minted_this_resolution = resolver_reward;
            }

            // Emit ResolutionEvent
            events::emit_resolution(
                resolved_slot,
                &winner_pubkey,
                winning_index,
                entry_count,
                winner_reward,
                resolver_reward,
                resolver_pubkey,
                current_era,
            );
        }
    }

    // ── Handle skipped slots ────────────────────────────────────────────
    // Slots between (last_resolved_slot + 1) and (resolved_slot - 1) were
    // skipped. Their rewards go to BurnTracker. If the range spans era
    // boundaries, we split the burn across eras.
    //
    // Note: resolved_slot is the slot we just resolved. last_resolved_slot
    // is the slot that was resolved BEFORE this one (stored in GlobalStats).
    // Skipped slots are between them.
    //
    // ALSO: slots between (resolved_slot + 1) and (current_slot - 1) are
    // also skipped — these are slots after the resolved one but before the
    // current new slot.
    //
    // Combined: all slots from (last_resolved_slot + 1) to (current_slot - 1)
    // that are NOT the resolved_slot itself are "unaccounted". The resolved_slot
    // was handled above (either winner or empty-slot burn). So we need to burn
    // rewards for slots from (last_resolved_slot + 1) to (current_slot - 1),
    // EXCLUDING resolved_slot.
    //
    // Simplification: resolved_slot == the slot stored in MiningSlotPDA.
    // last_resolved_slot == GlobalStats.last_resolved_slot.
    // If last_resolved_slot < resolved_slot, there are gaps between them.
    // After resolving, we also need to account for gaps between resolved_slot
    // and current_slot.
    //
    // Skipped slots split into two ranges:
    //   Range 1: (last_resolved_slot + 1) to (resolved_slot - 1)  — gaps before
    //   Range 2: (resolved_slot + 1) to (current_slot - 1)        — gaps after
    //
    // The resolved_slot itself was handled above (winner or empty-slot burn).
    // All skipped slots' rewards go to BurnTracker.
    // Fast path: consecutive slots (resolved == last_resolved, current == resolved+1)
    // means zero skipped slots. Skip the full calculation.
    let (burn_amount, new_era, new_reward) =
        if current_slot == last_resolved_slot.wrapping_add(1) {
            // Common case: no gaps. Check era boundary with a single compare.
            let era_end = genesis_slot.wrapping_add(
                SLOTS_PER_ERA.wrapping_mul(current_era as u64 + 1),
            );
            if current_slot < era_end {
                (0u64, current_era, current_reward)
            } else {
                // At era boundary — fall through to full calculation
                handle_skipped_and_era(
                    genesis_slot, current_era, current_reward,
                    last_resolved_slot, resolved_slot, current_slot,
                )?
            }
        } else {
            handle_skipped_and_era(
                genesis_slot, current_era, current_reward,
                last_resolved_slot, resolved_slot, current_slot,
            )?
        };

    if burn_amount > 0 {
        // SAFETY: after all CPIs, no concurrent borrows.
        let bt_data = unsafe { burn_tracker_pda.borrow_unchecked_mut() };
        let burned = burn_tracker::get_total_burned(bt_data);
        burn_tracker::set_total_burned(
            bt_data,
            burned
                .checked_add(burn_amount)
                .ok_or(SeamError::ArithmeticOverflow)?,
        );
    }

    current_era = new_era;
    current_reward = new_reward;

    // ── Reset MiningSlotPDA header for new slot ─────────────────────────
    {
        // SAFETY: after all CPIs, no concurrent borrows.
        let ms_data = unsafe { mining_slot_pda.borrow_unchecked_mut() };
        mining_slot::reset_header(ms_data, current_slot);
    }

    // ── Update GlobalStatsPDA ───────────────────────────────────────────
    {
        // SAFETY: after all CPIs, no concurrent borrows.
        let gs_data = unsafe { global_stats_pda.borrow_unchecked_mut() };
        global_stats::set_last_resolved_slot(gs_data, current_slot);
        global_stats::set_current_era(gs_data, current_era);
        global_stats::set_current_reward(gs_data, current_reward);

        // Update era_start if era boundary was crossed
        let stored_era_start = global_stats::get_current_era_start(gs_data);
        let era_boundary = genesis_slot
            .checked_add(
                SLOTS_PER_ERA
                    .checked_mul(current_era as u64)
                    .ok_or(SeamError::ArithmeticOverflow)?,
            )
            .ok_or(SeamError::ArithmeticOverflow)?;
        if current_slot >= era_boundary && stored_era_start < era_boundary {
            global_stats::set_current_era_start(gs_data, era_boundary);
        }

        // Update total_minted
        let new_total = total_minted
            .checked_add(minted_this_resolution)
            .ok_or(SeamError::ArithmeticOverflow)?;
        global_stats::set_total_minted(gs_data, new_total);
    }

    Ok(())
}

// ─────────────────────────────────────────────────────────────────────────────
// Skipped slot burn calculation with multi-era boundary support
// ─────────────────────────────────────────────────────────────────────────────
// Handles the case where skipped slots span one or more era boundaries.
// Each era has a different reward rate (halved). The burn for each era's
// portion is calculated separately.
//
// Returns: (total_burn_amount, new_era, new_reward_for_current_slot)
//
// Complexity: O(number_of_eras_crossed), bounded by MAX_ERA (~30).
//
// DESIGN NOTE: If a multi-year outage causes slots to be skipped
// across many eras, this loop handles it correctly. The reward halves at each
// era boundary until it reaches 0 (at ~era 27). After that, burn amounts
// are 0 but the loop still advances eras correctly.
// ─────────────────────────────────────────────────────────────────────────────

fn handle_skipped_and_era(
    genesis_slot: u64,
    mut era: u8,
    mut reward: u64,
    last_resolved_slot: u64,
    resolved_slot: u64,
    current_slot: u64,
) -> Result<(u64, u8, u64), pinocchio::error::ProgramError> {
    let mut burn: u64 = 0;

    // Skipped slots before the resolved slot (between last_resolved and resolved)
    // These are slots that were never mined in AND never had their empty-slot
    // burn accounted for.
    //
    // After the resolved slot, there may also be skipped slots before current_slot.
    //
    // We process all skipped slots in order, advancing through era boundaries.
    // The resolved_slot itself is NOT counted here — it was handled by the
    // caller (either winner selection or empty-slot burn).

    // First range: (last_resolved_slot + 1) to (resolved_slot - 1)
    // Second range: (resolved_slot + 1) to (current_slot - 1)
    //
    // Process both ranges. The reward rate may change between them if an era
    // boundary falls within.

    // Helper: burn a range of slots [start, end) accounting for era boundaries
    let burn_range = |start: u64,
                      end: u64,
                      era: &mut u8,
                      reward: &mut u64,
                      burn: &mut u64|
     -> Result<(), pinocchio::error::ProgramError> {
        if start >= end {
            return Ok(());
        }
        let mut cursor = start;
        let mut safety = 0u8;

        loop {
            if safety > MAX_ERA {
                break; // Safety: prevent infinite loop
            }
            safety += 1;

            let era_end = genesis_slot
                .checked_add(
                    SLOTS_PER_ERA
                        .checked_mul(
                            (*era as u64)
                                .checked_add(1)
                                .ok_or(SeamError::ArithmeticOverflow)?,
                        )
                        .ok_or(SeamError::ArithmeticOverflow)?,
                )
                .unwrap_or(u64::MAX); // Overflow → effectively infinite era

            if end <= era_end {
                // All remaining skipped slots are within this era
                let count = end
                    .checked_sub(cursor)
                    .ok_or(SeamError::ArithmeticOverflow)?;
                *burn = burn
                    .checked_add(
                        count
                            .checked_mul(*reward)
                            .ok_or(SeamError::ArithmeticOverflow)?,
                    )
                    .ok_or(SeamError::ArithmeticOverflow)?;
                break;
            } else {
                // Skipped slots span era boundary
                if cursor < era_end {
                    let count = era_end
                        .checked_sub(cursor)
                        .ok_or(SeamError::ArithmeticOverflow)?;
                    *burn = burn
                        .checked_add(
                            count
                                .checked_mul(*reward)
                                .ok_or(SeamError::ArithmeticOverflow)?,
                        )
                        .ok_or(SeamError::ArithmeticOverflow)?;
                    cursor = era_end;
                }
                // Advance era
                *era = era.checked_add(1).ok_or(SeamError::ArithmeticOverflow)?;
                *reward /= 2;
            }
        }
        Ok(())
    };

    // Range 1: skipped slots BEFORE the resolved slot
    if resolved_slot > last_resolved_slot.saturating_add(1) {
        let range_start = last_resolved_slot.saturating_add(1);
        let range_end = resolved_slot; // exclusive (resolved_slot handled separately)
        burn_range(range_start, range_end, &mut era, &mut reward, &mut burn)?;
    }

    // The resolved_slot itself: check if it crosses an era boundary.
    // The reward used for the resolved slot's winner/burn was the `reward`
    // value at the time. If the resolved_slot is AT an era boundary, the
    // era should advance for subsequent slots.
    {
        let era_end = genesis_slot
            .checked_add(
                SLOTS_PER_ERA
                    .checked_mul(
                        (era as u64)
                            .checked_add(1)
                            .ok_or(SeamError::ArithmeticOverflow)?,
                    )
                    .ok_or(SeamError::ArithmeticOverflow)?,
            )
            .unwrap_or(u64::MAX);

        // If the next slot after resolved_slot crosses into a new era
        if resolved_slot.saturating_add(1) > era_end {
            era = era.checked_add(1).ok_or(SeamError::ArithmeticOverflow)?;
            reward /= 2;
        }
    }

    // Range 2: skipped slots AFTER the resolved slot, before current_slot
    if current_slot > resolved_slot.saturating_add(1) {
        let range_start = resolved_slot.saturating_add(1);
        let range_end = current_slot; // exclusive (current_slot is the new mining slot)
        burn_range(range_start, range_end, &mut era, &mut reward, &mut burn)?;
    }

    // Final era check: ensure current_slot is in the correct era.
    // The current_slot is where new mining happens — its reward must reflect
    // the correct era.
    {
        let mut safety = 0u8;
        loop {
            if safety > MAX_ERA {
                break;
            }
            safety += 1;
            let era_end = genesis_slot
                .checked_add(
                    SLOTS_PER_ERA
                        .checked_mul(
                            (era as u64)
                                .checked_add(1)
                                .ok_or(SeamError::ArithmeticOverflow)?,
                        )
                        .ok_or(SeamError::ArithmeticOverflow)?,
                )
                .unwrap_or(u64::MAX);

            if current_slot >= era_end {
                era = era.checked_add(1).ok_or(SeamError::ArithmeticOverflow)?;
                reward /= 2;
            } else {
                break;
            }
        }
    }

    Ok((burn, era, reward))
}

// ─────────────────────────────────────────────────────────────────────────────
// Standalone resolve() instruction
// ─────────────────────────────────────────────────────────────────────────────

/// Standalone resolution instruction for specialized resolver bots.
///
/// Identical logic to the resolution branch in `mine()`, but without
/// recording a mining entry. Returns `Ok(())` silently if no resolution
/// is needed (same-slot no-op).
///
/// # Accounts (10)
///
/// See module-level documentation for the full account list.
///
/// # Instruction data
///
/// `[0x01]` — one byte, no arguments.
pub fn process(
    program_id: &Address,
    accounts: &[AccountView],
    instruction_data: &[u8],
) -> ProgramResult {
    // ── Parse instruction data ──────────────────────────────────────────
    // resolve() only needs the tag byte. mint_authority_bump is read from
    // GlobalStatsPDA inside execute_resolution().
    if instruction_data.is_empty() {
        return Err(pinocchio::error::ProgramError::InvalidInstructionData);
    }

    // ── Parse accounts ──────────────────────────────────────────────────
    if accounts.len() < 10 {
        return Err(pinocchio::error::ProgramError::NotEnoughAccountKeys);
    }
    let caller = &accounts[0];
    let caller_ata = &accounts[1];
    let mining_slot_pda = &accounts[2];
    let winner_queue_pda = &accounts[3];
    let global_stats_pda = &accounts[4];
    let burn_tracker_pda = &accounts[5];
    let mint = &accounts[6];
    let mint_authority_pda = &accounts[7];
    let token_program = &accounts[8];
    let instructions_sysvar = &accounts[9];

    // SECURITY: Validate caller ─────────────────────────────────────────────────
    if !caller.is_signer() {
        return Err(SeamError::MissingSignature.into());
    }

    // SECURITY: Anti-exploit checks ─────────────────────────────────────────────
    super::assert_not_cpi()?;
    super::assert_single_mine(instructions_sysvar, program_id)?;

    // SECURITY: Validate program-owned accounts ─────────────────────────────────
    if !mining_slot_pda.owned_by(program_id) {
        return Err(SeamError::InvalidAccount.into());
    }
    if !winner_queue_pda.owned_by(program_id) {
        return Err(SeamError::InvalidAccount.into());
    }
    if !global_stats_pda.owned_by(program_id) {
        return Err(SeamError::InvalidAccount.into());
    }
    if !burn_tracker_pda.owned_by(program_id) {
        return Err(SeamError::InvalidAccount.into());
    }

    // Validate discriminators + read slot in a single borrow.
    // CU optimization: combines discriminator check + slot_number read.
    let stored_slot;
    {
        // SAFETY: ownership validated above, not borrowed elsewhere.
        let data = unsafe { mining_slot_pda.borrow_unchecked() };
        if mining_slot::get_discriminator(data) != MINING_SLOT_DISC {
            return Err(SeamError::InvalidAccount.into());
        }
        stored_slot = mining_slot::get_slot_number(data);
    }
    // global_stats discriminator checked inside execute_resolution
    // (combined with field reads to save one borrow)

    // Note: mint_authority_pda is validated implicitly by invoke_signed
    // during MintTo CPI (runtime verifies signer seeds match the address).

    // ── Check if resolution is needed ───────────────────────────────────
    let clock = Clock::get()?;
    let current_slot = clock.slot;

    if stored_slot == current_slot {
        // Nothing to resolve — the slot is already current.
        // This is a no-op, not an error. The resolver simply doesn't earn anything.
        return Ok(());
    }

    // ── Execute resolution ──────────────────────────────────────────────
    let resolver_pubkey: [u8; 32] = *caller.address().as_array();

    execute_resolution(
        program_id,
        &resolver_pubkey,
        caller_ata,
        mining_slot_pda,
        winner_queue_pda,
        global_stats_pda,
        burn_tracker_pda,
        mint,
        mint_authority_pda,
        token_program,
        current_slot,
        None, // standalone resolve: no auto-claim
    )
}
