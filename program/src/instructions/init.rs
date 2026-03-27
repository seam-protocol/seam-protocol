//! ─────────────────────────────────────────────────────────────────────────────
//! SEAM Protocol — instructions/init.rs
//! ─────────────────────────────────────────────────────────────────────────────
//! One-time program initialization. Creates all PDAs, the token mint, attaches
//! Metaplex metadata, and logs a memo.
//!
//! Instruction data:
//!   [0]    0xFF              tag (that's it — all config is in constants.rs)
//!
//! Accounts:
//!   [0]  payer              Signer, Writable (must be DEPLOYER_PUBKEY)
//!   [1]  mint_pda           Writable (created here)
//!   [2]  mint_authority_pda Read-only (signing-only PDA)
//!   [3]  global_stats_pda   Writable (created here)
//!   [4]  mining_slot_pda    Writable (created here)
//!   [5]  burn_tracker_pda   Writable (created here)
//!   [6]  genesis_pda        Writable (created here)
//!   [7]  token_program      Read-only
//!   [8]  system_program     Read-only
//!   [9]  metadata_pda       Writable (created by Metaplex CPI)
//!   [10] metaplex_program   Read-only (Token Metadata program)
//!   [11] memo_program       Read-only (SPL Memo v2)
//!
//! NOTE: WinnerQueuePDA is created by a separate init_winner_queue()
//! instruction due to the 10KB CPI CreateAccount limit.
//!
//! Flow:
//!   1. Verify payer == DEPLOYER_PUBKEY
//!   2. Anti-CPI check
//!   3. Double-init guard (GlobalStatsPDA must be system-owned)
//!   4. Derive all PDA bumps via find_program_address
//!   5. CreateAccount + InitializeMint2 (mint PDA)
//!   6. CreateMetadataAccountV3 CPI + revoke update_authority (dead address)
//!   7. Create + initialize GlobalStatsPDA, MiningSlotPDA, BurnTrackerPDA,
//!      GenesisPDA
//!   8. SPL Memo CPI (launch message attributed to deployer)
//! ─────────────────────────────────────────────────────────────────────────────

use pinocchio::{
    cpi::{invoke, invoke_signed, Seed, Signer},
    instruction::{InstructionAccount, InstructionView},
    sysvars::{clock::Clock, rent::Rent, Sysvar},
    AccountView, Address, ProgramResult,
};
use pinocchio_system::instructions::CreateAccount;
use pinocchio_token::instructions::InitializeMint2;

use crate::constants::*;
use crate::error::SeamError;
use crate::state::{burn_tracker, genesis, global_stats, mining_slot};

/// Serialize a borsh String into a fixed buffer: 4-byte LE length + UTF-8 bytes.
/// Returns the new write position.
fn write_borsh_string(buf: &mut [u8], pos: usize, s: &str) -> usize {
    let len_bytes = (s.len() as u32).to_le_bytes();
    buf[pos..pos + 4].copy_from_slice(&len_bytes);
    let str_bytes = s.as_bytes();
    buf[pos + 4..pos + 4 + str_bytes.len()].copy_from_slice(str_bytes);
    pos + 4 + str_bytes.len()
}

/// One-time protocol initialization.
///
/// Creates all PDAs, the token mint, attaches Metaplex metadata, and
/// logs a launch memo. Can only be called once (double-init guard).
/// On mainnet, restricted to the hardcoded deployer pubkey.
///
/// # Accounts (12)
///
/// See module-level documentation for the full account list.
///
/// # Instruction data
///
/// `[0xFF]` — one byte. All config is hardcoded in constants.
pub fn process(
    program_id: &Address,
    accounts: &[AccountView],
    _instruction_data: &[u8],
) -> ProgramResult {
    // ── Parse accounts ──────────────────────────────────────────────────
    if accounts.len() < 12 {
        return Err(pinocchio::error::ProgramError::NotEnoughAccountKeys);
    }
    let payer = &accounts[0];
    let mint_pda = &accounts[1];
    let mint_authority_pda = &accounts[2];
    let global_stats_pda = &accounts[3];
    let mining_slot_pda = &accounts[4];
    let burn_tracker_pda = &accounts[5];
    let genesis_pda = &accounts[6];
    let token_program = &accounts[7];
    let system_program = &accounts[8]; // used in Metaplex CPI accounts
    let metadata_pda = &accounts[9];
    let _metaplex_program = &accounts[10];
    let _memo_program = &accounts[11];

    // SECURITY: Validate payer is signer ────────────────────────────────────────
    if !payer.is_signer() {
        return Err(SeamError::MissingSignature.into());
    }

    // SECURITY: Only the hardcoded deployer can call init() ─────────────────────
    if payer.address().as_ref() != &DEPLOYER_PUBKEY {
        return Err(SeamError::UnauthorizedDeployer.into());
    }

    // SECURITY: Anti-CPI ────────────────────────────────────────────────────────
    super::assert_not_cpi()?;

    // SECURITY: Guard — init() can only be called once ───────────────────────────
    if global_stats_pda.owned_by(program_id) {
        return Err(SeamError::AlreadyInitialized.into());
    }

    // ── Derive all PDA bumps on-chain ───────────────────────────────────
    let mint_pda_bump = super::derive_and_verify(&[VANITY_SEED], program_id, mint_pda)?;
    let mint_auth_bump = super::derive_and_verify(&[MINT_AUTHORITY_SEED], program_id, mint_authority_pda)?;
    let global_stats_bump = super::derive_and_verify(&[GLOBAL_STATS_SEED], program_id, global_stats_pda)?;
    let mining_slot_bump = super::derive_and_verify(&[MINING_SLOT_SEED], program_id, mining_slot_pda)?;
    let burn_tracker_bump = super::derive_and_verify(&[BURN_TRACKER_SEED], program_id, burn_tracker_pda)?;
    let genesis_bump = super::derive_and_verify(&[GENESIS_SEED], program_id, genesis_pda)?;

    // Verify metadata PDA (derived by Metaplex, not our program)
    let metaplex_id = Address::new_from_array(METAPLEX_METADATA_PROGRAM_ID);
    let (expected_metadata, _metadata_bump) = Address::find_program_address(
        &[
            METADATA_SEED,
            metaplex_id.as_ref(),
            mint_pda.address().as_ref(),
        ],
        &metaplex_id,
    );
    if *metadata_pda.address() != expected_metadata {
        return Err(SeamError::InvalidPda.into());
    }

    // ── Get rent and clock ──────────────────────────────────────────────
    let rent = Rent::get()?;
    let clock = Clock::get()?;
    let current_slot = clock.slot;
    let current_timestamp = clock.unix_timestamp;

    // ── 1. Create Mint PDA ──────────────────────────────────────────────
    let mint_bump_bytes = [mint_pda_bump];
    let mint_seeds = [Seed::from(VANITY_SEED), Seed::from(&mint_bump_bytes)];
    let mint_signer = Signer::from(&mint_seeds);
    CreateAccount {
        from: payer,
        to: mint_pda,
        lamports: rent.try_minimum_balance(MINT_SIZE as usize)?,
        space: MINT_SIZE,
        owner: token_program.address(),
    }
    .invoke_signed(&[mint_signer])?;

    // ── 2. Initialize Mint ──────────────────────────────────────────────
    let mint_auth_address =
        Address::create_program_address(&[MINT_AUTHORITY_SEED, &[mint_auth_bump]], program_id)?;
    InitializeMint2 {
        mint: mint_pda,
        decimals: TOKEN_DECIMALS,
        mint_authority: &mint_auth_address,
        freeze_authority: None,
    }
    .invoke()?;

    // ── 3. Create Metaplex Token Metadata ───────────────────────────────
    // Construct the CreateMetadataAccountV3 CPI manually.
    // Borsh format: discriminator(1) + DataV2 + is_mutable(1) + collection_details(1)
    {
        // Build instruction data on the stack (no heap allocation).
        // Max size: 1 + (4+32) + (4+10) + (4+200) + 2 + 5 = ~262 bytes.
        let mut ix_data = [0u8; 300];
        let mut pos = 0;

        ix_data[pos] = CREATE_METADATA_IX_DISC; // discriminator = 33
        pos += 1;

        // DataV2
        pos = write_borsh_string(&mut ix_data, pos, TOKEN_NAME);
        pos = write_borsh_string(&mut ix_data, pos, TOKEN_SYMBOL);
        pos = write_borsh_string(&mut ix_data, pos, TOKEN_URI);
        ix_data[pos..pos + 2].copy_from_slice(&0u16.to_le_bytes()); // seller_fee_basis_points
        pos += 2;
        ix_data[pos] = 0x00;
        pos += 1; // creators = None
        ix_data[pos] = 0x00;
        pos += 1; // collection = None
        ix_data[pos] = 0x00;
        pos += 1; // uses = None

        // is_mutable = false (immutable metadata)
        ix_data[pos] = 0x00;
        pos += 1;

        // collection_details = None
        ix_data[pos] = 0x00;
        pos += 1;

        let ix_data = &ix_data[..pos]; // slice to actual length

        // Accounts for CreateMetadataAccountV3:
        //   [0] metadata (writable)
        //   [1] mint (read-only)
        //   [2] mint_authority (signer via invoke_signed)
        //   [3] payer (signer, writable)
        //   [4] update_authority (signer — set to mint_authority_pda, then immutable)
        //   [5] system_program
        //   [6] rent (optional — omit by not including)
        let metaplex_accounts = [
            InstructionAccount::writable(metadata_pda.address()),
            InstructionAccount::readonly(mint_pda.address()),
            InstructionAccount::readonly_signer(mint_authority_pda.address()),
            InstructionAccount::writable_signer(payer.address()),
            InstructionAccount::readonly_signer(mint_authority_pda.address()), // update_authority = mint_authority_pda
            InstructionAccount::readonly(system_program.address()),
        ];

        let metaplex_ix = InstructionView {
            program_id: &metaplex_id,
            accounts: &metaplex_accounts,
            data: &ix_data,
        };

        // Sign with mint_authority_pda (it's both mint_authority and update_authority)
        let auth_bump_bytes = [mint_auth_bump];
        let auth_seeds = [
            Seed::from(MINT_AUTHORITY_SEED),
            Seed::from(&auth_bump_bytes),
        ];
        let auth_signer = Signer::from(&auth_seeds);

        invoke_signed(
            &metaplex_ix,
            &[
                metadata_pda,
                mint_pda,
                mint_authority_pda,
                payer,
                mint_authority_pda,
                system_program,
            ],
            &[auth_signer],
        )?;

        // ── 3b. Revoke metadata update authority ──────────────────────
        // Set update_authority to system program (all-zero address = dead).
        // Metadata is already is_mutable=false, but revoking the authority
        // removes any trust concern from token scanners and explorers.
        //
        // UpdateMetadataAccountV2 borsh format:
        //   [0]      15              discriminator
        //   [1]      0x00            data = None (don't change)
        //   [2]      0x01            new_update_authority = Some
        //   [3..35]  [0u8; 32]       system program address (dead)
        //   [35]     0x00            primary_sale_happened = None
        //   [36]     0x00            is_mutable = None
        let mut update_data = [0u8; 37];
        update_data[0] = UPDATE_METADATA_IX_DISC; // 15
        update_data[1] = 0x00; // data = None
        update_data[2] = 0x01; // new_update_authority = Some
        // [3..35] already zeroed = system program address (dead authority)
        // [35] already zeroed = primary_sale_happened = None
        // [36] already zeroed = is_mutable = None

        let update_accounts = [
            InstructionAccount::writable(metadata_pda.address()),
            InstructionAccount::readonly_signer(mint_authority_pda.address()),
        ];
        let update_ix = InstructionView {
            program_id: &metaplex_id,
            accounts: &update_accounts,
            data: &update_data,
        };

        // Reuse the same auth_signer (mint_authority_pda is still the update_authority)
        let auth_bump_bytes2 = [mint_auth_bump];
        let auth_seeds2 = [
            Seed::from(MINT_AUTHORITY_SEED),
            Seed::from(&auth_bump_bytes2),
        ];
        let auth_signer2 = Signer::from(&auth_seeds2);

        invoke_signed(
            &update_ix,
            &[metadata_pda, mint_authority_pda],
            &[auth_signer2],
        )?;
    }

    // ── 4. Create & initialize GlobalStatsPDA ───────────────────────────
    let gs_bump_bytes = [global_stats_bump];
    let gs_seeds = [Seed::from(GLOBAL_STATS_SEED), Seed::from(&gs_bump_bytes)];
    let gs_signer = Signer::from(&gs_seeds);
    CreateAccount {
        from: payer,
        to: global_stats_pda,
        lamports: rent.try_minimum_balance(GLOBAL_STATS_SIZE)?,
        space: GLOBAL_STATS_SIZE as u64,
        owner: program_id,
    }
    .invoke_signed(&[gs_signer])?;

    {
        let mut data = global_stats_pda.try_borrow_mut()?;
        global_stats::set_discriminator(&mut data);
        global_stats::set_current_era(&mut data, 0);
        global_stats::set_mint_authority_bump(&mut data, mint_auth_bump);
        global_stats::set_total_minted(&mut data, 0);
        global_stats::set_last_resolved_slot(&mut data, current_slot);
        global_stats::set_current_era_start(&mut data, current_slot);
        global_stats::set_current_reward(&mut data, INITIAL_REWARD);
        global_stats::set_genesis_slot(&mut data, current_slot);
    }

    // ── 5. Create & initialize MiningSlotPDA ────────────────────────────
    let ms_bump_bytes = [mining_slot_bump];
    let ms_seeds = [Seed::from(MINING_SLOT_SEED), Seed::from(&ms_bump_bytes)];
    let ms_signer = Signer::from(&ms_seeds);
    CreateAccount {
        from: payer,
        to: mining_slot_pda,
        lamports: rent.try_minimum_balance(MINING_SLOT_INITIAL_SIZE)?,
        space: MINING_SLOT_INITIAL_SIZE as u64,
        owner: program_id,
    }
    .invoke_signed(&[ms_signer])?;

    {
        let mut data = mining_slot_pda.try_borrow_mut()?;
        mining_slot::set_discriminator(&mut data);
        mining_slot::set_is_resolving(&mut data, 0);
        mining_slot::set_slot_number(&mut data, current_slot);
        mining_slot::set_entry_count(&mut data, 0);
        mining_slot::set_max_entries(&mut data, INITIAL_MAX_ENTRIES);
    }

    // NOTE: WinnerQueuePDA is created in a separate init_winner_queue()
    // instruction due to the 10KB CPI CreateAccount limit. Both init() and
    // init_winner_queue() must be called before the protocol is operational.

    // ── 6. Create & initialize BurnTrackerPDA ───────────────────────────
    let bt_bump_bytes = [burn_tracker_bump];
    let bt_seeds = [Seed::from(BURN_TRACKER_SEED), Seed::from(&bt_bump_bytes)];
    let bt_signer = Signer::from(&bt_seeds);
    CreateAccount {
        from: payer,
        to: burn_tracker_pda,
        lamports: rent.try_minimum_balance(BURN_TRACKER_SIZE)?,
        space: BURN_TRACKER_SIZE as u64,
        owner: program_id,
    }
    .invoke_signed(&[bt_signer])?;

    {
        let mut data = burn_tracker_pda.try_borrow_mut()?;
        burn_tracker::set_discriminator(&mut data);
        burn_tracker::set_total_burned(&mut data, 0);
    }

    // ── 7. Create & initialize GenesisPDA ──────────────────────────────
    let gen_bump_bytes = [genesis_bump];
    let gen_seeds = [Seed::from(GENESIS_SEED), Seed::from(&gen_bump_bytes)];
    let gen_signer = Signer::from(&gen_seeds);
    CreateAccount {
        from: payer,
        to: genesis_pda,
        lamports: rent.try_minimum_balance(GENESIS_SIZE)?,
        space: GENESIS_SIZE as u64,
        owner: program_id,
    }
    .invoke_signed(&[gen_signer])?;

    {
        let mut data = genesis_pda.try_borrow_mut()?;
        genesis::initialize(&mut data, current_slot, current_timestamp);
    }

    // ── 8. SPL Memo CPI — launch message attributed to deployer ─────────
    {
        let memo_id = Address::new_from_array(MEMO_PROGRAM_ID);
        let memo_accounts = [InstructionAccount::readonly_signer(payer.address())];
        let memo_ix = InstructionView {
            program_id: &memo_id,
            accounts: &memo_accounts,
            data: MEMO_MESSAGE,
        };

        invoke(&memo_ix, &[payer])?;
    }

    Ok(())
}
