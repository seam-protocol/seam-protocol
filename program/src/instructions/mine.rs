//! ─────────────────────────────────────────────────────────────────────────────
//! SEAM Protocol — instructions/mine.rs
//! ─────────────────────────────────────────────────────────────────────────────
//! The HOT PATH. This instruction is called millions of times per day.
//! Every CU counts. Every allocation matters.
//!
//! Instruction data:
//!   [0]  0x00              tag (MINE_TAG)
//!   (no bumps — all derived on-chain or read from accounts)
//!
//! Accounts:
//!   [0]  caller              Signer, Writable
//!   [1]  caller_miner_pda    Writable (program-owned OR system-owned if first call)
//!   [2]  caller_ata          Writable (for resolver reward if resolution triggers)
//!   [3]  mining_slot_pda     Writable
//!   [4]  winner_queue_pda    Writable
//!   [5]  global_stats_pda    Writable
//!   [6]  burn_tracker_pda    Writable
//!   [7]  mint                Writable
//!   [8]  mint_authority_pda  Read-only (signer via invoke_signed for MintTo)
//!   [9]  token_program       Read-only
//!   [10] system_program      Read-only (for MinerAccountPDA creation)
//!   [11] instructions_sysvar Read-only (for anti-exploit checks)
//!
//! Flow (fast path — same slot, ~729 CU):
//!   1. Anti-exploit: CPI check + multi-mine check
//!   2. Single borrow_unchecked_mut: disc check + slot read + entry write
//!   3. IF new miner → create MinerAccountPDA (~1500 CU, once per lifetime)
//!   4. Return
//!
//! Flow (resolution path — slot changed, ~5,700 CU):
//!   1. Anti-exploit checks
//!   2. Validate MinerAccountPDA (needed for auto-claim)
//!   3. Validate resolution accounts (global_stats, winner_queue, burn_tracker)
//!   4. execute_resolution() — winner selection, MintTo, state updates
//!   5. IF new miner → create MinerAccountPDA
//!   6. Write entry to reset MiningSlotPDA
//!
//! DESIGN NOTES:
//!   - MinerAccountPDA creation always uses find_program_address (~1500 CU).
//!     Happens exactly once per miner lifetime. The bump is stored in the
//!     account at offset 1 for use by claim() and claim_on_behalf().
//!   - mine() does NOT emit an event for each entry. The MiningSlotPDA IS the
//!     on-chain record. Logging every entry would waste CU across millions of
//!     daily transactions for no additional information.
//! ─────────────────────────────────────────────────────────────────────────────

use pinocchio::{
    cpi::{Seed, Signer},
    sysvars::{clock::Clock, Sysvar},
    AccountView, Address, ProgramResult,
};
use pinocchio_system::instructions::CreateAccount;

use crate::constants::*;
use crate::error::SeamError;
use crate::events;
use crate::state::{global_stats, miner_account, mining_slot};

/// Creates a new MinerAccountPDA for a first-time miner.
/// ~1500 CU (find_program_address), called exactly once per miner lifetime.
fn create_miner_account(
    program_id: &Address,
    caller: &AccountView,
    caller_miner_pda: &AccountView,
    current_slot: u64,
) -> ProgramResult {
    let caller_key_bytes: &[u8] = caller.address().as_ref();
    let (expected_pda, miner_pda_bump) =
        Address::find_program_address(&[MINER_SEED, caller_key_bytes], program_id);
    if *caller_miner_pda.address() != expected_pda {
        return Err(SeamError::InvalidPda.into());
    }

    let rent = pinocchio::sysvars::rent::Rent::get()?;

    let miner_bump_bytes = [miner_pda_bump];
    let miner_seeds = [
        Seed::from(MINER_SEED),
        Seed::from(caller_key_bytes),
        Seed::from(&miner_bump_bytes),
    ];
    let miner_signer = Signer::from(&miner_seeds);
    CreateAccount {
        from: caller,
        to: caller_miner_pda,
        lamports: rent.try_minimum_balance(MINER_ACCOUNT_SIZE)?,
        space: MINER_ACCOUNT_SIZE as u64,
        owner: program_id,
    }
    .invoke_signed(&[miner_signer])?;

    {
        let mut data = caller_miner_pda.try_borrow_mut()?;
        miner_account::initialize(&mut data, miner_pda_bump, caller_key_bytes);
    }

    events::emit_new_miner(caller_key_bytes, current_slot);
    Ok(())
}

/// Records a mining entry for the caller in the current slot.
///
/// If the slot has changed since the last entry, triggers resolution of the
/// previous slot first (self-resolution). Creates the callers MinerAccountPDA
/// on first call via `find_program_address`.
///
/// # Accounts (12)
///
/// See module-level documentation for the full account list.
///
/// # Instruction data
///
/// `[0x00]` — one byte, no arguments.
pub fn process(
    program_id: &Address,
    accounts: &[AccountView],
    instruction_data: &[u8],
) -> ProgramResult {
    // ── Parse instruction data ──────────────────────────────────────────
    // No bumps in instruction data. All bumps are derived on-chain:
    //   mint_authority_bump → read from GlobalStatsPDA (stored at init)
    //   miner_pda_bump      → find_program_address on first call, then stored in account
    if instruction_data.is_empty() {
        return Err(pinocchio::error::ProgramError::InvalidInstructionData);
    }

    // ── Parse accounts ──────────────────────────────────────────────────
    if accounts.len() < 12 {
        return Err(pinocchio::error::ProgramError::NotEnoughAccountKeys);
    }
    let caller = &accounts[0];
    let caller_miner_pda = &accounts[1];
    let caller_ata = &accounts[2];
    let mining_slot_pda = &accounts[3];
    let winner_queue_pda = &accounts[4];
    let global_stats_pda = &accounts[5];
    let burn_tracker_pda = &accounts[6];
    let mint = &accounts[7];
    let mint_authority_pda = &accounts[8];
    let token_program = &accounts[9];
    let _system_program = &accounts[10];
    let instructions_sysvar = &accounts[11];

    // SECURITY: Validate caller is signer ───────────────────────────────────────
    if !caller.is_signer() {
        return Err(SeamError::MissingSignature.into());
    }

    // SECURITY: Anti-exploit checks ─────────────────────────────────────────────
    // These MUST run before any state writes. If either fails, zero state
    // has been modified — clean fail.
    super::assert_not_cpi()?;
    super::assert_single_mine(instructions_sysvar, program_id)?;

    // SECURITY: Validate mining_slot_pda (always needed — entry write target).
    if !mining_slot_pda.owned_by(program_id) {
        return Err(SeamError::InvalidAccount.into());
    }

    // ── Get current slot ────────────────────────────────────────────────
    let clock = Clock::get()?;
    let current_slot = clock.slot;

    // ── Fast path: disc + slot check + entry write in one borrow ──────
    // CU optimization: on the common mine-only path (same slot), we do
    // ONE unchecked borrow_mut instead of separate try_borrow + try_borrow_mut.
    // Miner validation is DEFERRED past the fast path — it's only needed
    // for the resolution path (auto-claim). On the fast path we only
    // write to mining_slot_pda, never touch caller_miner_pda.
    {
        // SAFETY: mining_slot_pda is not borrowed elsewhere at this point.
        // We validated ownership above. Using unchecked to skip RefCell overhead.
        let ms_data = unsafe { mining_slot_pda.borrow_unchecked_mut() };
        if mining_slot::get_discriminator(ms_data) != MINING_SLOT_DISC {
            return Err(SeamError::InvalidAccount.into());
        }
        let stored_slot = mining_slot::get_slot_number(ms_data);

        if stored_slot == current_slot {
            // ── FAST PATH: same slot, just record entry ─────────────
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

            // New miner account creation (if needed)
            if !caller_miner_pda.owned_by(program_id) {
                create_miner_account(program_id, caller, caller_miner_pda, current_slot)?;
            }

            return Ok(());
        }
        // Slot changed — fall through to resolution path
    }

    // ── Resolution path ─────────────────────────────────────────────────
    // Miner validation runs here (needed for auto-claim when resolver == winner).
    let is_new_miner = !caller_miner_pda.owned_by(program_id);

    if !is_new_miner {
        // Existing MinerAccountPDA — validate it belongs to the caller.
        // SAFETY: caller_miner_pda is not borrowed elsewhere at this point.
        let data = unsafe { caller_miner_pda.borrow_unchecked() };
        if miner_account::get_discriminator(data) != MINER_ACCOUNT_DISC {
            return Err(SeamError::InvalidAccount.into());
        }
        if miner_account::get_owner(data) != caller.address().as_ref() {
            return Err(SeamError::InvalidAccount.into());
        }
    }

    // SECURITY: Validate accounts needed ONLY for resolution.
    if !global_stats_pda.owned_by(program_id) {
        return Err(SeamError::InvalidAccount.into());
    }
    if !winner_queue_pda.owned_by(program_id) {
        return Err(SeamError::InvalidAccount.into());
    }
    if !burn_tracker_pda.owned_by(program_id) {
        return Err(SeamError::InvalidAccount.into());
    }

    let resolver_pubkey: [u8; 32] = *caller.address().as_array();

    let miner_pda = if is_new_miner {
        None
    } else {
        Some(caller_miner_pda)
    };

    super::resolve::execute_resolution(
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
        miner_pda,
    )?;

    // ── Create MinerAccountPDA if first call ────────────────────────────
    if is_new_miner {
        create_miner_account(program_id, caller, caller_miner_pda, current_slot)?;
    }

    // ── Record mining entry (after resolution) ──────────────────────────
    {
        // SAFETY: mining_slot_pda borrows in execute_resolution are all dropped.
        let ms_data = unsafe { mining_slot_pda.borrow_unchecked_mut() };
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
    }

    Ok(())
}
