//! Custom error codes for the SEAM program.
//!
//! # Error philosophy
//!
//! Every error variant has a **stable `u32` discriminant** that is encoded into
//! `ProgramError::Custom(n)`. Because the program is deployed as
//! non-upgradeable, these numbers are permanent and must never be reordered,
//! removed, or reused. Clients and block explorers decode them by number (the
//! runtime logs `"custom program error: 0x{n:x}"`), so stability is critical.
//!
//! Error codes currently range from `0x00` to `0x14` (0 -- 20 decimal).
//! Explorer tooling should map these using the IDL or this source file.
//!
//! The [`From<SeamError> for ProgramError`] impl converts any variant into its
//! `ProgramError::Custom(u32)` representation so instruction handlers can use
//! the `?` operator ergonomically.

use pinocchio::error::ProgramError;

/// All custom errors the SEAM program can return.
///
/// The discriminant value is the `u32` passed to [`ProgramError::Custom`].
/// These numbers are permanent -- the program is non-upgradeable.
///
/// # Numbering contract
///
/// * **Never** reorder existing variants.
/// * **Never** reuse a retired discriminant.
/// * New variants must be appended at the end with the next sequential number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum SeamError {
    // ── Anti-exploit (mine/resolve) ─────────────────────────────────────
    /// The instruction was invoked via CPI (`stack_height > 1`).
    ///
    /// **Returned by:** the shared anti-CPI guard in `instructions/mod.rs`,
    /// which is called at the top of `mine()` and `resolve()`.
    ///
    /// **Why it exists:** prevents fee evasion by wrapping `mine()` inside a
    /// custom program that avoids paying the base-fee transfer.
    ///
    /// **Caller action:** invoke the SEAM program directly as a top-level
    /// instruction, not through CPI.
    CpiNotAllowed = 0,

    /// More than one SEAM instruction appears in the same transaction.
    ///
    /// **Returned by:** the instruction-introspection guard in
    /// `instructions/mod.rs`, called by `mine()`, `mine_fast()`, and `resolve()`.
    /// Detects both `MINE_TAG` (0x00) and `MINE_FAST_TAG` (0x05).
    ///
    /// **Why it exists:** prevents positional gaming (placing two mine
    /// calls in one tx to manipulate entry ordering) and fee evasion.
    ///
    /// **Caller action:** submit each mine call in its own transaction.
    MultipleSeamInstructions = 1,

    // ── MiningSlotPDA ───────────────────────────────────────────────────
    /// `entry_count` has reached the dynamic `max_entries` capacity.
    ///
    /// **Returned by:** `mine()` and `mine_fast()` when the current slot's
    /// buffer is full.
    ///
    /// This is a graceful-degradation path: the miner loses the base fee
    /// already transferred, but the protocol continues normally in the next
    /// slot. Under typical mainnet load this should rarely (if ever) fire.
    ///
    /// **Caller action:** wait for the next slot and retry.
    SlotFull = 2,

    /// The `is_resolving` flag on the `MiningSlotPDA` is already set.
    ///
    /// **Returned by:** `resolve()` as a defense-in-depth reentrancy guard.
    ///
    /// Under correct Solana runtime behaviour this should never fire because
    /// account write-locks already prevent concurrent access. It exists as
    /// an extra safety net.
    ///
    /// **Caller action:** this indicates a bug or an exotic runtime edge
    /// case. Retry after the current resolution completes.
    Reentrancy = 3,

    // ── Claim errors ────────────────────────────────────────────────────
    /// The `WinnerRecord` at the given ring index has already been claimed.
    ///
    /// **Note:** `claim()` and `claim_on_behalf()` are idempotent — they
    /// return `Ok(())` on already-claimed records instead of this error.
    /// This variant is retained for stable numbering but is currently unused.
    AlreadyClaimed = 4,

    /// The caller's pubkey does not match the `WinnerRecord.pubkey`.
    ///
    /// **Returned by:** `claim()` when the signer is not the recorded winner.
    ///
    /// **Caller action:** ensure the correct winner wallet signs the
    /// transaction, or use `claim_on_behalf()` to claim for another wallet.
    NotWinner = 5,

    /// `WinnerRecord.slot` does not match the slot the caller requested.
    ///
    /// **Returned by:** `claim()`, `claim_on_behalf()`, and `mine_fast()`.
    ///
    /// This guards against **ring-wrap collisions**: slot `X` and slot
    /// `X + capacity` map to the same ring index, so the slot field must
    /// be checked to avoid claiming a stale or future record.
    /// For `mine_fast()`, it means the slot changed and the caller must
    /// retry with full `mine()` which handles resolution.
    ///
    /// **Caller action:** verify you are claiming the correct slot. The
    /// record may have been overwritten by a more recent resolution.
    SlotMismatch = 6,

    // ── Token account validation (claim_on_behalf) ──────────────────────
    /// The `winner_ata` account is not owned by the Token program, or its
    /// data is too short to be a valid token account.
    ///
    /// **Returned by:** `claim_on_behalf()` during ATA validation.
    ///
    /// **Caller action:** pass a valid SPL Token account for the winner.
    InvalidTokenAccount = 7,

    /// The `winner_ata` mint field does not match the SEAM mint address.
    ///
    /// **Returned by:** `claim_on_behalf()` during ATA validation.
    ///
    /// **Caller action:** pass the winner's ATA for the SEAM mint, not a
    /// different token.
    WrongMint = 8,

    /// The `winner_ata` owner field does not match the expected winner
    /// pubkey.
    ///
    /// **Returned by:** `claim_on_behalf()` during ATA validation.
    ///
    /// **Caller action:** pass the ATA that belongs to the winner recorded
    /// in the `WinnerRecord`.
    WrongOwner = 9,

    /// The `winner_ata` is frozen (`state` byte == 2).
    ///
    /// **Returned by:** `claim_on_behalf()` during ATA validation.
    ///
    /// The Token program rejects mints to frozen accounts, so we check
    /// eagerly and return a descriptive error instead of a generic CPI
    /// failure.
    ///
    /// **Caller action:** the winner must thaw their token account before
    /// the reward can be claimed.
    FrozenAccount = 10,

    // ── Init errors ─────────────────────────────────────────────────────
    /// `init()` has already been called (`GlobalStatsPDA` already exists
    /// with the correct discriminator).
    ///
    /// **Returned by:** `init()`.
    ///
    /// **Caller action:** none -- the protocol is already initialized.
    AlreadyInitialized = 11,

    // ── Arithmetic ──────────────────────────────────────────────────────
    /// A checked arithmetic operation (`checked_add`, `checked_mul`,
    /// `checked_sub`, or `checked_div`) returned `None`.
    ///
    /// **Returned by:** any instruction that performs arithmetic on counters,
    /// reward amounts, or era calculations -- most commonly `resolve()`,
    /// `claim()`, `claim_on_behalf()`, `mine()`, and `expand_buffer()`.
    ///
    /// The transaction fails atomically with no state corruption.
    ///
    /// **Caller action:** this typically indicates an unexpected edge case.
    /// Report it as a bug if reproducible.
    ArithmeticOverflow = 12,

    // ── Account validation ──────────────────────────────────────────────
    /// A required account has the wrong owner, wrong discriminator byte,
    /// or unexpected data length.
    ///
    /// **Returned by:** every instruction during account validation. This is
    /// the most common error and acts as a catch-all for structurally
    /// invalid accounts.
    ///
    /// **Caller action:** double-check that every account passed to the
    /// instruction matches the expected program, discriminator, and size.
    InvalidAccount = 13,

    /// A required signer did not actually sign the transaction.
    ///
    /// **Returned by:** all instructions that require a signing payer or
    /// caller (`mine`, `mine_fast`, `resolve`, `claim`, `claim_on_behalf`,
    /// `expand_buffer`, `expand_winner_queue`, `init`, `init_winner_queue`).
    ///
    /// **Caller action:** ensure the relevant wallet signs the transaction.
    MissingSignature = 14,

    /// A required account key does not match the expected PDA derivation.
    ///
    /// **Returned by:** `mine()`, `claim()`, `claim_on_behalf()`, `init()`,
    /// and `init_winner_queue()` when a PDA address does not match the seeds
    /// + bump used to derive it.
    ///
    /// **Caller action:** re-derive the PDA using the correct seeds and
    /// pass the right address.
    InvalidPda = 15,

    // ── expand_buffer errors ────────────────────────────────────────────
    /// `is_resolving` is set to `1` on the `MiningSlotPDA`.
    ///
    /// **Returned by:** `expand_buffer()`.
    ///
    /// The buffer cannot be resized while an active resolution CPI chain is
    /// in progress because realloc could invalidate in-flight pointers.
    ///
    /// **Caller action:** wait until resolution completes and retry.
    ResolutionInProgress = 16,

    /// `entry_count > 0` on the `MiningSlotPDA` -- miners are actively
    /// writing to the buffer this slot.
    ///
    /// **Returned by:** `expand_buffer()`.
    ///
    /// Expansion is only safe when the buffer is empty (between slots or
    /// before the first `mine()` of a slot).
    ///
    /// **Caller action:** wait for the current slot to be resolved (or for
    /// a slot with no mining activity) and retry.
    SlotHasEntries = 17,

    /// The requested new size would exceed `MAX_PERMITTED_DATA_LENGTH`
    /// (10 MiB).
    ///
    /// **Returned by:** `expand_buffer()` and `expand_winner_queue()`.
    ///
    /// **Caller action:** the buffer is already at maximum capacity. No
    /// further expansion is possible.
    AtMaximumCapacity = 18,

    /// The payer does not have enough lamports to cover the rent delta
    /// required by the buffer expansion.
    ///
    /// **Returned by:** `expand_buffer()` and `expand_winner_queue()`.
    ///
    /// **Caller action:** fund the payer account with additional SOL and
    /// retry.
    InsufficientFunds = 19,

    /// The `init()` caller is not the authorized deployer.
    ///
    /// **Returned by:** `init()` when the caller is not the deployer.
    ///
    /// **Caller action:** only the hard-coded deployer pubkey may call
    /// `init()`.
    UnauthorizedDeployer = 20,
}

/// Converts a [`SeamError`] variant into [`ProgramError::Custom`] using the
/// variant's `u32` discriminant.
///
/// This impl enables ergonomic use of the `?` operator in instruction handlers:
///
/// ```ignore
/// a.checked_add(b).ok_or(SeamError::ArithmeticOverflow)?;
/// ```
///
/// The resulting `ProgramError::Custom(n)` is what the Solana runtime surfaces
/// in transaction logs as `"custom program error: 0x{n:x}"`.
impl From<SeamError> for ProgramError {
    fn from(e: SeamError) -> Self {
        ProgramError::Custom(e as u32)
    }
}
