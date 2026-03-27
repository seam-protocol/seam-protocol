//! # SEAM Protocol — On-Chain Program
//!
//! A deflationary Proof of Spam mining token on Solana. Every ~400ms slot,
//! miners submit `mine()` transactions. The winner at `floor(N/2)` of all
//! entries receives 70% of the slot reward. The resolver who triggers
//! resolution earns 30%.
//!
//! ## Why Pinocchio?
//!
//! This program is built with [Pinocchio](https://github.com/anza-xyz/pinocchio),
//! a zero-overhead Solana framework. Unlike Anchor which deserializes all
//! accounts into Rust structs on every call, Pinocchio provides direct
//! byte-level access to account data with zero allocation overhead. For a
//! program where `mine()` is called millions of times per day, this matters:
//!
//! - **No deserialization**: account data is read/written at exact byte offsets
//! - **No allocator overhead**: state helpers are `#[inline(always)]` and
//!   operate on raw `&[u8]` / `&mut [u8]` slices
//! - **Minimal CU**: `mine()` = ~729 CU, `mine_fast()` = ~557 CU
//!
//! The tradeoff is manual account validation — every ownership check,
//! discriminator check, and PDA derivation is explicit in the code. This
//! makes the security surface fully auditable.
//!
//! ## Non-Upgradeability
//!
//! This program is deployed with `solana program deploy seam.so --final`.
//! Once deployed, the code is **permanent**. Every edge case, every security
//! check, every arithmetic operation must be correct at deploy time. There
//! is no patching.
//!
//! ## Instructions
//!
//! | Tag    | Instruction              | Accounts | Description |
//! |--------|--------------------------|----------|-------------|
//! | `0x00` | `mine()`                 | 12       | Record mining entry + self-resolve |
//! | `0x01` | `resolve()`              | 10       | Standalone resolution for bots |
//! | `0x02` | `claim(slot)`            | 8        | Winner self-claim |
//! | `0x03` | `claim_on_behalf()`      | 9        | Third-party claim with 5% bounty |
//! | `0x04` | `expand_buffer()`        | 3        | Permissionless MiningSlotPDA expansion |
//! | `0x05` | `mine_fast()`            | 3        | Optimistic same-slot mine |
//! | `0x06` | `expand_winner_queue()`  | 3        | Permissionless WinnerQueuePDA expansion |
//! | `0x07` | `sweep_mint_lamports()` | 6        | Permissionless excess SOL recovery from mint |
//! | `0xFE` | `init_winner_queue()`    | 4        | Create WinnerQueuePDA (post-init) |
//! | `0xFF` | `init()`                 | 12       | One-time protocol initialization |
//!
//! ## Architecture
//!
//! ```text
//! constants.rs     ← re-exports from seam-common (shared with CLI)
//! error.rs         ← 21 custom error codes (stable numbering)
//! events.rs        ← 5 binary events via sol_log_data
//! state/           ← zero-copy account layout helpers
//! instructions/    ← instruction handlers + shared anti-exploit checks
//! ```

pub mod constants;
pub mod error;
pub mod events;
mod instructions;
pub mod state;

use pinocchio::{error::ProgramError, program_entrypoint, AccountView, Address, ProgramResult};

use constants::*;

// Use program_entrypoint! instead of entrypoint! to avoid linking the heap
// allocator. This program has zero heap allocations — all data is stack or
// account-backed. Removing the allocator saves ~4KB of binary size.
program_entrypoint!(process_instruction);
pinocchio::no_allocator!();

/// Program entrypoint — routes to instruction handlers by tag byte.
///
/// Each handler performs its own account validation, PDA verification,
/// and security checks. This function only dispatches.
pub fn process_instruction(
    program_id: &Address,
    accounts: &[AccountView],
    instruction_data: &[u8],
) -> ProgramResult {
    if instruction_data.is_empty() {
        return Err(ProgramError::InvalidInstructionData);
    }

    match instruction_data[0] {
        MINE_TAG => instructions::mine::process(program_id, accounts, instruction_data),
        RESOLVE_TAG => instructions::resolve::process(program_id, accounts, instruction_data),
        CLAIM_TAG => instructions::claim::process(program_id, accounts, instruction_data),
        CLAIM_ON_BEHALF_TAG => {
            instructions::claim_on_behalf::process(program_id, accounts, instruction_data)
        }
        EXPAND_BUFFER_TAG => {
            instructions::expand_buffer::process(program_id, accounts, instruction_data)
        }
        MINE_FAST_TAG => {
            instructions::mine_fast::process(program_id, accounts, instruction_data)
        }
        EXPAND_WINNER_QUEUE_TAG => {
            instructions::expand_winner_queue::process(program_id, accounts, instruction_data)
        }
        SWEEP_MINT_LAMPORTS_TAG => {
            instructions::sweep_mint_lamports::process(program_id, accounts, instruction_data)
        }
        INIT_TAG => instructions::init::process(program_id, accounts, instruction_data),
        INIT_WINNER_QUEUE_TAG => {
            instructions::init_winner_queue::process(program_id, accounts, instruction_data)
        }
        _ => Err(ProgramError::InvalidInstructionData),
    }
}
