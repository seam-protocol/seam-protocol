# SEAM

*A Deflationary Proof of Spam Mining Token on Solana*

**Ticker: SEAM · Version 1.0**

2026

seamprotocol.xyz · x.com/seamprotocol · github.com/seam-protocol

**Program:** `SEAMoEpc4YkQM8cajQnWT85NMx3AajQW5dPNJKkoDfM`
**Mint:** `SEAMyeZBEyqv4qfgpFVyA9YJA8NhdEX1DujxbCqVxq6`

> *This document is the canonical specification of the SEAM protocol. Because the on-chain program is deployed as non-upgradeable, this whitepaper serves as both public documentation and the immutable technical specification against which all implementations are measured. It does not constitute financial advice.*

## 1. Abstract
> ***A seam** is the layer of valuable mineral running through common rock — the thin line that miners follow because it is where everything worth having concentrates. In geology, finding the seam is the entire point of mining. Everything else is just moving stone.*
>
> ***A seam** is also the line where two things meet — the exact junction between two surfaces. The precise middle point.*

SEAM applies both meanings to the Solana blockchain. In each 400-millisecond slot, miners submit transactions competing to land at the statistical center of all mining activity — the exact midpoint of the slot's transaction sequence. That center position is the seam. The miner who finds it wins the block reward.

SEAM (ticker: SEAM) is a deflationary utility token built on this Proof of Spam mechanism. It introduces a novel mining primitive in which participants compete to have their transaction land at position floor(N/2) among all mining entries in a given slot. Because submitting more transactions increases the probability of landing at the center, the protocol creates a natural, persistent demand for Solana block space — rewarding validators with elevated priority fees while distributing tokens according to a provably fair, fully deterministic on-chain rule.

The minting authority is held exclusively by the program itself, which is deployed as non-upgradeable with its upgrade authority set to None. No team wallet, multisig, or governance key can ever mint SEAM outside the Proof of Spam flow. Supply converges to a maximum of approximately 21 billion tokens with annual halvings. There is no pre-mine, no team allocation, and no ICO. Every SEAM token in existence was won through the mining mechanism described in this document. This is verifiable on-chain from genesis.

> *This whitepaper is the canonical specification for the SEAM program. Because the program is non-upgradeable after deployment, this document defines the immutable rules of the protocol. Any implementation that deviates from this specification is not the canonical SEAM protocol.*

## 2. Background and Motivation
### 2.1 Solana's Fee Market
Solana processes transactions continuously across a stream of slots, each approximately 400 milliseconds in duration. Users attach priority fees to transactions to increase the probability of inclusion during periods of high demand. Under sustained load, these fees rise as users compete for limited block space. Validators benefit directly from this competition — priority fees flow to the leader processing the slot.

Outside of sporadic demand events such as NFT launches or liquidation cascades, there has historically been no persistent, protocol-level incentive for sustained transaction load. Fee revenue for validators is therefore episodic rather than continuous, creating revenue uncertainty for infrastructure operators.

### 2.2 The Problem with Token Distribution
Most tokens on Solana are distributed through team allocations, venture rounds, airdrops, or liquidity mining programs. These mechanisms introduce centralization risk and require trust in a team to honor stated allocations. There exists no widely deployed on-chain mechanism analogous to Bitcoin's proof-of-work mining — one where tokens can only be obtained by performing verifiable, economically useful work on the network itself.

### 2.3 The Proof of Spam Proposal
SEAM proposes that the economically useful work in Solana's context is submitting transactions. Validators are already compensated for processing transactions. SEAM adds a second incentive layer on top of Solana's existing fee mechanism: participants who submit mining transactions compete to have one of their transactions land at the exact statistical center of all mining activity in a slot. The winner of each slot receives 70% of the slot reward. The first transaction of the next slot to trigger resolution earns 30% as a resolver reward.

The result is a self-reinforcing loop: mining activity increases priority fees paid to validators, which keeps the network healthy, which enables more mining. The protocol requires no trusted party, no governance intervention, and no parameter tuning. It runs entirely through its immutable on-chain logic.

## 3. Mining Mechanism
### 3.1 Slot-Based Mining Windows
Solana's runtime divides time into slots of approximately 400 milliseconds each. SEAM treats each slot as an independent mining round. During a slot, any participant may submit one or more mine() transactions to the SEAM program. Each successful mine() call increments an atomic counter stored in the MiningSlotPDA and appends the caller's pubkey at the corresponding array position. Because entries are written sequentially with no gaps, the array position is the counter index — no separate index field is stored. The counter is incremented within Solana's serialized account access model, guaranteeing each entry receives a unique, strictly increasing position with no race conditions.

### 3.2 Winner Selection: The Middle Index Rule
At the close of each slot, the total number of successful mining entries N is known. The winning index is defined precisely as:

> winning_index = floor(N / 2)

The miner whose pubkey is stored at array position winning_index is the winner of that slot. This rule is deterministic, requires no randomness, no oracle, and no off-chain computation. It is fully reproducible by any party inspecting the MiningSlotPDA. The rule cannot produce a tie because each array position is written exactly once by construction.

### 3.3 Probability and the Spam Incentive
A miner submitting K transactions in a slot with N total entries has K entries competing to be closest to floor(N/2). The probability of winning is approximately K/N — a linear relationship between effort and probability. This is the defining property of the mechanism: more spam equals more chances to win.

Sophisticated miners can observe the current counter value on-chain in real time and calibrate their submission timing to target the middle index. Because the counter is publicly readable at any moment, a low-latency node can attempt to snipe the winning position rather than relying purely on transaction volume. This is acknowledged as gameable by design. The uncertainty that limits this advantage is that N — the final entry count — is unknown until the slot closes. Any targeting strategy must make probabilistic assumptions about how many transactions will arrive in the remaining milliseconds, which depends on network propagation variance and other miners' behavior. This uncertainty is sufficient to prevent deterministic sniping while preserving the intended competitive dynamic. The gamesmanship is considered a feature rather than a vulnerability — consistent with the protocol's explicit design philosophy of rewarding technical sophistication.

### 3.4 Self-Resolving Mine Instruction
Resolution of the previous slot occurs automatically inside mine(). When a miner submits mine() and the program detects that the current slot number is greater than the slot number stored in the MiningSlotPDA, it executes the full resolution sequence before recording the new mining entry. This means:

1.  The program reads the total entry count N from the MiningSlotPDA.

2.  It reads the entry at index floor(N/2) to identify the winner's pubkey.

3.  If the resolver is also the winner (auto-claim): a single MintTo for 100% of the slot reward is issued to the resolver's ATA. The WinnerRecord is written with claimed=1 (pre-claimed). The resolver's MinerAccountPDA stats are updated immediately. A ResolutionEvent is emitted (indexers detect auto-claim by checking resolver_pubkey == winner_pubkey). Otherwise: it writes a WinnerRecord to the WinnerQueuePDA: (slot, winner_pubkey, amount=70% of reward, claimed=false), and mints 30% of the slot reward directly to the caller's token ATA (the resolver reward).

4.  It credits any empty or skipped slot rewards to the BurnTrackerPDA.

5.  It wipes and reinitializes the MiningSlotPDA for the new slot.

6.  It updates GlobalStatsPDA with the new last_resolved_slot and era state.

7.  It records the caller's own mining entry for the current slot.

This design means resolution is a side effect of normal mining activity. There is no separate resolver role required for liveness. The protocol cannot stall waiting for a resolver bot because every miner is implicitly a potential resolver. The standalone resolve() instruction exists as an optimization for bots that specialize in resolution without mining, but it is never a liveness requirement.

### 3.5 Reward Distribution

**Recipient**         **Share**                     **Era 1 Amount**   **Mechanism**

Slot winner (miner)   70%                           35 SEAM            Written to WinnerQueuePDA at resolution. Claimed via claim(slot) or claim_on_behalf(winner, slot). 100% if self-claimed, 95% if claimed by bot (5% bounty to bot). If resolver is also the winner, 100% is minted in a single MintTo and the record is pre-claimed (auto-claim).

Resolver              30%                           15 SEAM            Minted directly to resolver's ATA in the same transaction. No deferral. If resolver is also the winner, a single 100% MintTo replaces the separate 30% and 70% flows.

Unissued (burned)     100% of empty/skipped slots   Variable           Slots with zero entries or skipped by the network. Credited to BurnTrackerPDA as permanently unissued supply — never minted.

### 3.6 Claiming Rewards
The winner's 70% share is not minted at resolution time. Instead a WinnerRecord is written to the WinnerQueuePDA — an expandable ring buffer that starts at 182 records (10,216 bytes, fitting the 10KB CPI CreateAccount limit) and is permissionlessly expandable via expand_winner_queue() up to 9,000 records (~1 hour claim window). The resolver cannot write to the winner's MinerAccountPDA because the winner's identity is unknown at transaction submission time — only WinnerQueuePDA, a fixed known address, can be written.

Winners call claim(slot) passing the specific slot they won. The lookup is O(1): ring index = slot % capacity, where capacity is stored in the WinnerQueuePDA header and read at runtime. Any third party may call claim_on_behalf(winner, slot) to claim on a winner's behalf, receiving a 5% bounty (1.75 SEAM in Era 1). The off-chain SDK provides a findUnclaimedWins(pubkey) helper that scans WinnerQueuePDA client-side at zero CU cost to feed slot numbers to bots. The 5% bounty is economically compelling enough that bots claim within seconds of resolution in practice — the claim window is a safety ceiling, not an expected wait time. Both claim() and claim_on_behalf() are idempotent — they return Ok(()) on already-claimed records instead of an error. This allows batching multiple claims in a single transaction without one failure killing the rest.

When the resolver is also the winner at floor(N/2), the resolution path issues a single MintTo for 100% of the slot reward to the resolver's ATA. The WinnerRecord is written with claimed=1 (pre-claimed) and the resolver's MinerAccountPDA stats are updated immediately. This eliminates one MintTo CPI and the need for a separate claim() transaction. Only a ResolutionEvent is emitted — no ClaimEvent. Indexers detect auto-claim by checking `resolver_pubkey == winner_pubkey` in the ResolutionEvent.

WinnerRecords that have not been claimed before their ring buffer position is overwritten are considered forfeited. Their amounts are added to the BurnTrackerPDA when the ring buffer position is overwritten. This creates an additional deflationary pressure on uncirculated supply. At the initial capacity of 182 records, the claim window is approximately 73 seconds (182 slots at 400ms each). Expanding to the maximum 9,000 records extends the window to approximately 1 hour.

## 4. Tokenomics
### 4.1 Supply Parameters
SEAM is modeled after Bitcoin's supply schedule, scaled by a factor of 1,000 to make individual units more accessible at market prices. The maximum supply converges to approximately 21 billion SEAM. The halving interval is one calendar year, corresponding to approximately 78,840,000 slots at Solana's average slot time of 400 milliseconds. The schedule is slot-count-based — year-based figures in this document are approximations.

Token decimals are set to 6 — the Solana ecosystem standard used by USDC and most SPL tokens. The smallest unit is 0.000001 SEAM, informally called a grain in keeping with the geological metaphor. Decimals of 9 (Solana's native SOL precision) would cause a u64 overflow before the protocol reaches maximum supply: 21,000,000,000 × 10⁹ = 21 × 10¹⁸, which exceeds the u64 maximum of \~18.4 × 10¹⁸. At 6 decimals the maximum raw supply is 21 × 10¹⁵ — safely within u64 range and using only 0.11% of its capacity.

> **Supply constants:**\
> Average slot duration: 400 ms\
> Slots per day: 216,000\
> Slots per year (approx): 78,840,000\
> Initial reward per slot: 50 SEAM\
> Halving interval: 78,840,000 slots (\~1 year)\
> Token decimals: 6\
> Smallest unit: 0.000001 SEAM (1 grain)\
> Max raw supply: 21,000,000,000,000,000 (well within u64)\
> Maximum supply: \~21,000,000,000 SEAM

### 4.2 Emission Schedule

**Era**   **Slot Range**       **Timeline**   **Reward/Slot**   **New Tokens**   **Cumulative**   **% of Max**

1         0 -- 78.84M          Year 0--1      50 SEAM           \~3.94B          \~3.94B          \~18.8%

2         78.84M -- 157.68M    Year 1--2      25 SEAM           \~1.97B          \~5.91B          \~28.2%

3         157.68M -- 236.52M   Year 2--3      12.5 SEAM         \~985M           \~6.89B          \~32.9%

4         236.52M -- 315.36M   Year 3--4      6.25 SEAM         \~493M           \~7.38B          \~35.2%

5+        315.36M+             Year 4+        Halving...        ...              → \~21B          100%

Approximately 18.8% of total supply is distributed in Era 1, creating strong early incentives for participation. The supply curve mirrors Bitcoin's geometric convergence toward a fixed maximum. By Era 5 the per-slot reward falls below 2 SEAM and the marginal supply increase becomes negligible.

### 4.3 Economic End State
Mining activity will cease organically long before the theoretical maximum supply is approached. At each halving the per-slot reward halves while the cost to mine remains fixed. At some era the expected SEAM earnings per epoch fall below the SOL cost of submitting transactions — at that point rational miners stop participating and the network sees no SEAM-related activity. The program remains deployed and technically functional indefinitely but receives no transactions. This is the natural end state: not a dramatic final block but a quiet fadeout as rewards diminish below economic viability.

In integer arithmetic at 6 decimals, current_reward in raw units eventually rounds to zero at approximately Era 27 (\~27 years post-deployment). Before that point — likely many eras earlier — mining becomes economically irrational at any plausible SEAM price. Unlike Bitcoin, SEAM has no secondary revenue source for miners (such as transaction fees) that could sustain participation after token rewards vanish. The protocol is honest about this: SEAM is a fair-launch token distribution mechanism, not a permanent consensus layer. Its economic life is the era during which mining is profitable, which the market determines.

What happens to the token's value after the mining era is outside the protocol's scope and outside this whitepaper's claims. But it is not outside precedent. Bitcoin's value today bears no relationship to the cost of mining a single coin. The mining era established scarcity, distributed supply broadly, and created a community with shared belief in the asset. The token's value after production ended became a function of that scarcity and that community — not of ongoing utility or protocol revenue. SEAM makes no claim to replicate Bitcoin's outcome. But the mechanism by which a fairly distributed scarce asset can hold value beyond its production phase is historically documented and does not require protocol utility to function. What holders choose to assign to SEAM after mining concludes is their determination to make.

### 4.4 Halving Boundary Handling
The halving boundary is enforced entirely on-chain in the GlobalStatsPDA. When a resolution detects that the current slot has crossed an era boundary, the current_reward field is halved and the era counter is incremented atomically. If skipped slots span an era boundary, the program calculates the burn tracker contribution in two parts: pre-boundary slots at the old reward rate and post-boundary slots at the halved rate. The calculation uses a bounded loop through era boundaries — O(era_count) with a maximum of 30 iterations regardless of how many slots were skipped.

At the same era boundary, the BurnTrackerPDA total_burned field is preserved as a permanent record. No disbursement logic runs — there is nothing to disburse. The era transition simply halves current_reward, increments current_era, and resets current_era_start. The burn ledger continues accumulating independently of era boundaries.

### 4.5 Burn Tracker
Slots with zero mining entries, slots skipped by the Solana network, and WinnerQueuePDA records overwritten before being claimed all result in SEAM that is permanently unissued. These amounts are credited to the BurnTrackerPDA as an accounting record. No mint CPI is ever issued against them — they simply never exist as tokens. This is distinct from user-initiated burns, which reduce the mint account supply field after tokens have already been minted. Both mechanisms make SEAM deflationary but through different paths. The theoretical maximum supply of \~21 billion SEAM is a ceiling the protocol will never reach.

There is no governance mechanism, no foundation allocation, and no disbursement key for unissued supply. The authoritative circulating supply of SEAM at any time is the supply field of the SEAM mint account — maintained by P-Token and decremented by any burn, whether user-initiated or protocol-initiated. The BurnTrackerPDA separately records the cumulative total of SEAM that was never minted due to protocol mechanics — empty slots, skipped slots, and forfeited claims. This figure is distinct from user burns and is provided for ecosystem transparency and analytics rather than supply accounting.

The foundation funds its operations entirely through competitive mining in Era 1 — the same mechanism available to every participant — and through SOL-denominated fundraising from investors who receive equity in the foundation entity rather than token allocations. No SEAM is reserved for the foundation outside of what it earns by mining.

**Era**   **Reward/Slot**   **Best Case Burn**   **Realistic Burn**   **Worst Case Burn**

1         50 SEAM           \~63M SEAM           \~177M SEAM          \~434M SEAM

2         25 SEAM           \~32M SEAM           \~89M SEAM           \~217M SEAM

3         12.5 SEAM         \~16M SEAM           \~44M SEAM           \~108M SEAM

4         6.25 SEAM         \~8M SEAM            \~22M SEAM           \~54M SEAM

5+        Halving...        Declining            Declining            Declining

### 4.6 No Pre-mine, No Team Allocation
SEAM has no pre-minted supply. No tokens are allocated to any team, investor, advisor, or foundation at launch. Every SEAM token in existence was won through the mining mechanism described in this document. This guarantee is enforced by the non-upgradeable program — no external actor possesses a key that can bypass it. It is verifiable on-chain from the genesis transaction.

> *The foundation funds its operations through two mechanisms that do not compromise the fair-launch guarantee: (1) competitive mining in Era 1 alongside all other participants — the same mechanism available to everyone; (2) SOL-denominated fundraising from investors who receive equity in the foundation entity, not token allocations. Every SEAM the foundation holds was mined by the foundation. No SEAM was reserved, pre-minted, or allocated outside of mining.*

## 5. Program Architecture
### 5.1 Implementation
The SEAM program is implemented using Pinocchio — the zero-overhead Rust framework that eliminates the deserialization overhead of higher-level frameworks like Anchor. Pinocchio provides manual zero-copy account access, explicit account validation, and direct CPI construction. This is essential for a program where mine() will be called millions of times per day.

For token operations, SEAM calls the SPL Token program address — the same canonical address before and after P-Token activation. P-Token (SIMD-0266), approved by Solana governance on March 14, 2026 and activating on mainnet in April 2026, replaces the SPL Token executable in-place: the program address does not change, the instruction interface does not change, and the account layouts do not change. SEAM calls the same address at deployment whether P-Token has activated or not. The CU reduction from approximately 4,538 to approximately 123 per MintTo — a 97% improvement — applies automatically across the entire network when P-Token activates, with no action required from the SEAM program. There is no technical deployment dependency on P-Token timing.

The program uses a single tag byte for instruction routing, single-byte account discriminators at offset 0 for all account types, packed repr(C) account layouts for cache efficiency, checked arithmetic throughout all financial calculations, and sol_log_data for structured event emission without CPI overhead.

Account discriminators follow Solana convention — a single byte at offset 0 identifying the account type. With six account types in the program, values 0x01 through 0x06 are sufficient and unambiguous. Placing the discriminator at offset 0 allows standard getProgramAccounts memcmp filtering at offset 0 with no special documentation required for integrating tools.

### 5.2 Account Model

**Account**         **Lifecycle**            **Purpose**

MiningSlotPDA       Per-slot ephemeral       Stores all mining entries for the current slot. Deploys with 309 entries (9,920 bytes, sized to fit within the 10KB CPI CreateAccount limit). Expandable permissionlessly via expand_buffer() to 327,679 entries (10 MiB). Each entry is 32 bytes — pubkey only, position IS the counter index. max_entries field in header tracks current capacity. Discriminator 0x02 at offset 0. Wiped atomically on resolution.

WinnerQueuePDA      Persistent ring buffer   Expandable ring buffer of winner records. Initial capacity: 182 records (10,216 bytes, fits 10KB CPI CreateAccount limit). Expandable permissionlessly via expand_winner_queue() to 9,000 records (~1 hour claim window). Created by separate init_winner_queue() instruction. Discriminator 0x04 at offset 0. Stores (slot, pubkey, amount, claimed). Ring index = slot % capacity. Winners claim from here. Forfeited amounts flow to BurnTrackerPDA.

GlobalStatsPDA      Persistent               Discriminator 0x03 at offset 0. Total minted, current era, reward, genesis_slot. Era boundaries = genesis_slot + (78,840,000 x N). 48 bytes.

MinerAccountPDA     Persistent per miner     Created on first mine() call, paid by miner (\~0.0016 SOL). Discriminator 0x01 at offset 0. Lifetime stats tracker — written only at claim(slot) time. Seeds: \[\"miner\", pubkey\]. 72 bytes.

BurnTrackerPDA      Persistent               Protocol-level analytics account. Records cumulative SEAM that was never minted due to empty slots, skipped slots, and forfeited claims. Distinct from user-initiated burns tracked by the mint account. Discriminator 0x05 at offset 0. 16 bytes.

Mint PDA            Persistent               SEAM token mint. PDA of the SEAM program — seeds: \[b\"\<vanity_seed\>\"\]. Created atomically during init(). Mint authority is MintAuthority PDA. Program-controlled from genesis — no human keypair ever held authority. 82 bytes.

MintAuthority PDA   Virtual (never created)   Signs all MintTo CPIs via invoke_signed. Seeds: \[b\"mint_authority\"\]. Not a real account — never created on-chain, holds no SOL, holds no tokens. Exists solely as a derived address for invoke_signed authorization.

### 5.3 MiningSlotPDA Layout
The MiningSlotPDA deploys with 309 entries of 32 bytes each — the caller's pubkey only. The initial size of 9,920 bytes (32-byte header + 309 entries at 32 bytes) is sized to fit within the 10KB CPI CreateAccount limit imposed by the Solana runtime. Each entry stores only the miner's pubkey — no separate index field is needed because the array position itself is the counter index. 309 entries is sufficient for early launch when competition is low. The buffer is permissionlessly expandable via expand_buffer() up to the Solana account maximum of 10 MiB (327,679 entries). At ~729 CU per mine() call (or ~557 CU via mine_fast()) and the current 60 million CU block limit (increasing to 100 million under SIMD-286), the realistic ceiling is ~82,000–108,000 mine calls per block regardless of buffer size — the CU budget, not the buffer capacity, is always the binding constraint on slot participation.

> Header (32 bytes):
>
> discriminator: u8 // offset 0 — 0x02
>
> is_resolving: u8 // offset 1 — reentrancy guard
>
> \_pad: \[u8;6\] // offset 2 — align to 8
>
> slot_number: u64 // offset 8 — slot this PDA is active for
>
> entry_count: u32 // offset 16 — atomic counter
>
> max_entries: u32 // offset 20 — buffer capacity, updated by expand_buffer()
>
> \_pad2: \[u8;8\] // offset 24 — pad header to 32 bytes
>
> Entry (32 bytes each, from offset 32):
>
> miner_pubkey: \[u8;32\] // offset 0 — 32 bytes
>
> Total pre-allocated: 32 + (309 × 32) = 9,920 bytes at deployment (fits 10KB CPI CreateAccount limit)
>
> Expandable to: 32 + (327,679 × 32) = 10,485,760 bytes (MAX_PERMITTED_DATA_LENGTH)
>
> Expansion: expand_buffer() adds 10,240 bytes (320 entries) per call
>
> Rent: calculated live via Rent::get().minimum_balance(new_size)

**Slot Reset Strategy**

Wiping the entry data region on every resolution would cost millions of CU at scale — far exceeding the per-transaction limit. The protocol instead uses a header-only reset, exploiting the fact that entry validity is bounded entirely by entry_count. Any entry at index \>= entry_count is logically invisible and never read by the program.

On resolution, only three fields are written in the 32-byte header. The entry region is left in place and becomes dead bytes the moment slot_number advances. This reduces the wipe cost from millions of CU to approximately 150 CU regardless of how many entries the previous slot accumulated.

> // Slot reset — \~150 CU total, O(1) regardless of entry count
>
> // offset 1: is_resolving = 0 (clear reentrancy guard)
>
> // offset 8: slot_number = new_slot (advance slot boundary)
>
> // offset 16: entry_count = 0 (invalidate all entries)
>
> // Entry data (offsets 24..\~2.4MB) — never touched.
>
> // Logically invisible: entry_count = 0 means zero reads.
>
> // Stale bytes are overwritten organically by new entries.

The slot_number field at offset 8 is the logical validity boundary. On every mine() call the program reads slot_number first. If slot_number != current_slot, resolution fires and the three-field reset executes before any new entry is recorded. This check costs a single 8-byte read — effectively free.

### 5.3.1 Permissionless Buffer Expansion
The MiningSlotPDA buffer capacity is permanently expandable by anyone via the expand_buffer() instruction. This instruction requires no privileged key — it is as permissionless as mine() itself. The payer provides the exact rent increase required to maintain rent-exemption at the new size. The rent delta is calculated on-chain using the live Rent sysvar rather than a hardcoded lamports-per-byte constant, ensuring correctness if the network rent rate ever changes via governance.

> // Constants used in expand_buffer() — never hardcoded
>
> MAX_PERMITTED_DATA_INCREASE: usize = 10_240 // 10 KiB per realloc (runtime limit)
>
> MAX_PERMITTED_DATA_LENGTH: usize = 10 \* 1024 \* 1024 // 10 MiB (account ceiling)
>
> ABSOLUTE_MAX_ENTRIES: u32 = (MAX_PERMITTED_DATA_LENGTH - HEADER_SIZE)
>
> / ENTRY_SIZE // = 327,679 entries
>
> // Rent calculation — always live, never hardcoded
>
> let rent = Rent::get()?;
>
> let old_rent = rent.minimum_balance(current_size);
>
> let new_rent = rent.minimum_balance(new_size);
>
> let rent_delta = new_rent.saturating_sub(old_rent);
>
> // Transfer rent_delta from payer to MiningSlotPDA
>
> // Realloc to new_size (always current_size + MAX_PERMITTED_DATA_INCREASE)
>
> // Update max_entries in header
>
> *To expand from 309 entries to 10,000 entries requires approximately 31 calls. To reach 50,000 entries requires approximately 156 calls. Each call adds exactly 320 entries (10,240 bytes) and is paid by whoever initiates it. The recommended pattern is to pair expand_buffer() with resolve() in the same transaction — resolution always leaves the buffer in IDLE state (entry_count = 0, is_resolving = 0), guaranteeing the expand_buffer() check passes atomically. If resolution fails, the entire transaction reverts and the payer loses nothing beyond the base fee. Any participant may contribute one or more calls at any time between slots. The SDK should monitor the ratio of entry_count to max_entries and alert when the buffer is approaching capacity.*

### 5.4 WinnerQueuePDA Layout
The WinnerQueuePDA is an expandable ring buffer. It starts at 182 records (10,216 bytes, fitting the 10KB CPI CreateAccount limit) and is permissionlessly expandable via expand_winner_queue() up to 9,000 records (~1 hour claim window). Each winner record is written at position ring_index(slot) = slot % capacity, where capacity is stored in the header and read at runtime, providing O(1) lookup by slot number. When a new record overwrites an existing position, the overwritten record (if unclaimed) is forfeited to the burn tracker. The head field tracks the most recent write position for analytics and monitoring.

> Header (24 bytes):
>
> discriminator: u8 // offset 0 — 0x04
>
> \_pad: \[u8;7\] // offset 1 — align to 8
>
> head: u32 // offset 8 — write position (0..capacity-1)
>
> capacity: u32 // offset 12 — current ring buffer size (initially 182, max 9,000)
>
> total_wins: u64 // offset 16 — all-time winner count
>
> WinnerRecord (56 bytes each, from offset 24):
>
> slot: u64 // offset 0 — 8 bytes
>
> pubkey: \[u8;32\] // offset 8 — 32 bytes
>
> amount: u64 // offset 40 — 8 bytes
>
> claimed: u8 // offset 48 — 1 byte
>
> \_pad: \[u8;7\] // offset 49 — 7 bytes
>
> Initial: 24 + (182 × 56) = 10,216 bytes (fits 10KB CPI CreateAccount limit)
>
> Maximum: 24 + (9,000 × 56) = 504,024 bytes (\~492 KB)
>
> Account size: 24 + (capacity × 56) bytes — grows with expand_winner_queue()
>
> Initial claim window: 182 slots × 400ms = \~73 seconds
>
> Maximum claim window: 9,000 slots × 400ms = \~1 hour

### 5.5 MinerAccount PDA
Created on the first mine() call by a new participant. The miner pays the rent (\~0.0016 SOL) as a one-time cost. The account persists indefinitely. It serves as a lifetime stats tracker — total SEAM won, total claimed, win count, and last winning slot. All fields are written at claim(slot) time, never at resolution time. The resolver cannot write to this account because the winner's identity is unknown until after on-chain execution begins. Unclaimed rewards live in WinnerQueuePDA, not here.

> *The caller's token ATA (Associated Token Account) for SEAM must be created before the first mine() call. The program never creates ATAs — this is the caller's responsibility. A mine() call with a nonexistent ATA fails cleanly during account validation before any state is written. Creating the ATA is a one-time setup cost of \~0.002 SOL. The canonical SDK helper: createAssociatedTokenAccountInstruction(wallet, ata, wallet, seamMint).*
>
> seeds: \[b\"miner\", owner_pubkey\]
>
> discriminator: u8 // offset 0 — 0x01
>
> bump: u8 // offset 1
>
> \_pad: \[u8;6\] // offset 2 — align to 8
>
> owner: \[u8;32\] // offset 8
>
> total_earned: u64 // offset 40 — lifetime SEAM won
>
> total_claimed: u64 // offset 48 — lifetime SEAM claimed
>
> last_win_slot: u64 // offset 56 — updated at claim time
>
> wins: u32 // offset 64 — total wins ever
>
> \_pad2: \[u8;4\] // offset 68
>
> Total: 72 bytes
>
> // All fields written at claim(slot) time — never at resolution.
>
> // Resolver cannot touch this account (unknown at tx submission).
>
> // Unclaimed rewards live in WinnerQueuePDA, not here.
>
> // getProgramAccounts — all MinerAccounts:
>
> // memcmp { offset: 0, bytes: \[0x01\] } + dataSize: 72

### 5.6 GlobalStatsPDA Layout
> seeds: \[\"global_stats\"\]
>
> discriminator: u8 // offset 0 — 0x03
>
> current_era: u8 // offset 1
>
> mint_authority_bump: u8 // offset 2 — stored at init, used for MintTo signing
>
> \_pad: \[u8;5\] // offset 3 — align to 8
>
> total_minted: u64 // offset 8
>
> last_resolved_slot: u64 // offset 16
>
> current_era_start: u64 // offset 24
>
> current_reward: u64 // offset 32
>
> genesis_slot: u64 // offset 40 — set once at init
>
> Total: 48 bytes
>
> // Era N boundary = genesis_slot + (78,840,000 x N)

The `total_minted` field is updated by three instruction paths: resolution (mine or resolve) adds the 30% resolver reward when minted (or 100% if auto-claim fires); claim(slot) adds the winner's full reward amount when self-claimed; claim_on_behalf() adds both the winner's 95% share and the 5% bounty when bot-claimed. This ensures `total_minted` tracks all tokens actually minted across all mint operations. The claim instructions require GlobalStatsPDA as a writable account for this update.

### 5.7 BurnTrackerPDA Layout
Tokens credited to the BurnTrackerPDA are never minted. This account is a protocol analytics ledger — it records how much SEAM was permanently unissued due to protocol mechanics specifically. It does not track user-initiated burns.

The authoritative circulating supply at any time is the supply field of the SEAM mint account, maintained by P-Token and decremented by any burn whether user-initiated or protocol-initiated. BurnTrackerPDA.total_burned is supplementary data that tells you how much of the supply reduction came from protocol mechanics versus user burns — useful for ecosystem analytics but not the canonical supply source.

> seeds: \[\"burn_tracker\"\]
>
> discriminator: u8 // offset 0 — 0x05
>
> \_pad: \[u8;7\] // offset 1 — align to 8
>
> total_burned: u64 // offset 8 — never decrements
>
> Total: 16 bytes
>
> // Authoritative supply: mint_account.supply (P-Token maintained)
>
> // Protocol burn attribution: BurnTrackerPDA.total_burned
>
> // User burn attribution: total_minted - total_burned - mint_account.supply
>
> // All three figures readable on-chain, no external oracle needed

### 5.8 Instruction Set

**Instruction**                              **Tag**   **Accounts**   **Earns**                                            **Description**

mine()                                       0x00      12             30% of slot reward (if resolver), 100% if auto-claim   Records mining entry. Enforces two anti-manipulation checks before any state is written: (1) rejects CPI calls via get_stack_height() — mine() must be called directly from a transaction; (2) rejects any transaction containing more than one mine() or mine_fast() instruction regardless of signer — one fee buys exactly one entry. Resolution failure fails the entire transaction by design, preserving Jito bundle zero-cost retry. Accounts: caller, caller_miner_pda, caller_ata, mining_slot_pda, winner_queue_pda, global_stats_pda, burn_tracker_pda, mint, mint_authority_pda, token_program, system_program, instructions_sysvar.

mine_fast()                                  0x05      3              None                                                 Optimistic same-slot mine with minimal accounts. ~557 CU. Only works when the slot hasn't changed (no resolution needed). Fails with SlotMismatch if the slot changed — the miner must retry with full mine(). Enforces the same CPI and multi-mine checks as mine(). First-time miners must use full mine() to create their MinerAccountPDA. Accounts: caller, mining_slot_pda, instructions_sysvar.

resolve()                                    0x01      10             30% of slot reward                                   Standalone resolution fallback. Identical logic to mine() resolution branch. Enforces same CPI rejection and single-instruction-per-transaction checks as mine(). For bots that only resolve, never mine. Accounts: caller, caller_ata, mining_slot_pda, winner_queue_pda, global_stats_pda, burn_tracker_pda, mint, mint_authority_pda, token_program, instructions_sysvar.

claim(slot: u64)                             0x02      8              Slot reward (100% if self-claimed)                   Winner claims a specific slot reward. O(1) lookup: ring index = slot % capacity. Verifies pubkey match and slot match. Idempotent — returns Ok(()) on already-claimed records. Mints 70% of slot reward to winner ATA. Updates MinerAccountPDA stats. Accounts: caller, caller_miner_pda, caller_ata, winner_queue_pda, mint, mint_authority_pda, token_program, global_stats_pda.

claim_on_behalf(winner: Pubkey, slot: u64)   0x03      9              5% bounty (1.75 SEAM Era 1)                          Permissionless crank. Anyone claims on behalf of a winner by passing winner pubkey and slot. O(1) lookup. Idempotent — returns Ok(()) on already-claimed records. Winner receives 95% of gross reward (33.25 SEAM Era 1). Caller receives 5% bounty (1.75 SEAM). Off-chain SDK provides findUnclaimedWins(pubkey) to feed slot numbers to bots. Accounts: caller, winner_miner_pda, winner_ata, caller_ata, winner_queue_pda, mint, mint_authority_pda, token_program, global_stats_pda.

expand_buffer()                              0x04      3              None — public good                                 Permissionless MiningSlotPDA capacity expansion. Increases MiningSlotPDA by exactly MAX_PERMITTED_DATA_INCREASE (10,240 bytes = 320 entries) per call. Payer covers exact rent delta calculated live from Rent sysvar. Hard ceiling: MAX_PERMITTED_DATA_LENGTH (10 MiB = 327,679 entries). Requires IDLE state: entry_count = 0 and is_resolving = 0. Rejects CPI calls. Best pattern: pair with resolve() in the same transaction — resolution always leaves the buffer in IDLE state, guaranteeing the check passes. Accounts: payer, mining_slot_pda, system_program.

expand_winner_queue()                        0x06      3              None — public good                                 Permissionless WinnerQueuePDA ring buffer expansion. Increases capacity by up to 10,240 bytes per call, capped at 9,000 records (~1 hour claim window). Payer covers exact rent delta. Can be called at any time (orphaned records are handled by the forfeiture check in resolve()). Accounts: payer, winner_queue_pda, system_program.

sweep_mint_lamports()                        0x07      6              Excess SOL from mint → caller                     Permissionless recovery of excess lamports accidentally sent to the SEAM mint. Calls P-Token WithdrawExcessLamports signed by mint_authority_pda. Anyone can call — bots are incentivized to monitor the mint and sweep as soon as excess appears. Accounts: caller, mint, destination, mint_authority_pda, global_stats_pda, token_program.

init()                                       0xFF      12             N/A                                                  One-time protocol initialization. Creates mint PDA, GlobalStatsPDA, MiningSlotPDA, BurnTrackerPDA, GenesisPDA, and Metaplex metadata. After creating metadata with is_mutable=false, calls UpdateMetadataAccountV2 to set update_authority to the system program address (dead authority), making metadata permanently immutable with no trust assumptions. Also logs a launch memo via SPL Memo CPI. Does NOT create WinnerQueuePDA — see init_winner_queue(). Accounts: payer, mint_pda, mint_authority_pda, global_stats_pda, mining_slot_pda, burn_tracker_pda, genesis_pda, token_program, system_program, metadata_pda, metaplex_program, memo_program.

init_winner_queue()                          0xFE      4              N/A                                                  Creates WinnerQueuePDA separately from init(). Required due to the 10KB CPI CreateAccount limit — each instruction gets its own 10KB allocation budget. Must be called after init() and before the first mine(). Accounts: payer, winner_queue_pda, system_program, global_stats_pda.

### 5.9 CU Budget

**Instruction**                             **Measured CU**       **Notes**

mine_fast() — same slot, no resolution     \~557 CU              3-account optimistic path. Hottest path for 2nd+ miner in a slot.

mine() — same slot, no resolution          \~729 CU              12-account full path with no resolution. Includes sysvar anti-manipulation checks.

mine() + resolution (resolver only, 30%)   \~5,400 CU            MintTo for 30% resolver reward + WinnerRecord write + PDA reset + ResolutionEvent.

mine() + resolution + auto-claim (100%)    \~5,698 CU            Resolver is also winner. Single MintTo for 100% + MinerAccountPDA stats + ResolutionEvent.

claim(slot)                                 \~6,009 CU            O(1) lookup via slot % capacity. Single MintTo. Includes PDA validation and stats update.

claim_on_behalf(winner, slot)               \~7,653 CU            O(1) lookup. Two MintTo CPIs (winner 95%, caller 5%). Includes ATA validation.

CU figures above are measured on devnet with sol_log_data events enabled. Without events, subtract approximately 300--400 CU per instruction. MintTo CPI overhead (~4,500 CU without P-Token, ~120 CU with P-Token) dominates all minting paths.

For comparison, an equivalent Anchor + SPL Token implementation would consume approximately 15,000--25,000 CU per instruction. The Pinocchio + P-Token combination achieves a 20--40x reduction on mint-heavy instructions. The hot path mine_fast() stays under 560 CU — lean enough to remain competitive even at elevated priority fee levels. P-Token alone accounts for a 97% reduction on every MintTo CPI, dropping from \~4,538 CU to \~123 CU per call.

### 5.10 Event Logging
The program emits structured binary events via sol_log_data for indexing by Yellowstone gRPC subscribers, Helius webhooks, and block explorers. mine() entries are deliberately not logged — the MiningSlotPDA is the on-chain record and logging every entry would add \~145 CU per call across millions of daily transactions for no additional information. Only semantically meaningful events are logged. The ForfeitureEvent is an anomaly signal — it fires only when an unclaimed WinnerRecord is overwritten. Under normal operating conditions with active claim bots it should never appear. The BufferExpandedEvent fires on every successful expand_buffer() call and allows explorers to display a complete capacity history — who expanded the buffer, when, how much they paid, and the resulting new capacity.

**Event**                    **Instruction**                              **CU Cost**     **Fields Emitted**

ResolutionEvent (0x01)       mine() / resolve()                           \~212 CU        slot, winner_pubkey, winner_index, total_entries, miner_reward, resolver_reward, resolver_pubkey, era

NewMinerEvent (0x02)         mine() first call                            \~148 CU        pubkey, slot

ClaimEvent (0x03)            claim(slot) / claim_on_behalf(winner,slot)   \~156 CU        winner, amount, slot, claim_type (u8: 0=self-claim, 1=claim_on_behalf). NOT emitted for auto-claim — indexers detect auto-claim from ResolutionEvent when resolver_pubkey == winner_pubkey.

ForfeitureEvent (0x04)       mine() / resolve()                           \~156 CU        forfeited_slot, amount, resolver_pubkey — emitted only when an unclaimed record is overwritten. Anomaly signal for indexers.

BufferExpandedEvent (0x05)   expand_buffer()                              \~148 CU        slot, payer_pubkey, old_max_entries, new_max_entries, rent_paid — emitted on every successful buffer expansion. Allows explorers and dashboards to display buffer capacity history.

mine() entry                 mine()                                       0 CU (no log)   None — MiningSlotPDA is the record

### 5.11 Non-Upgradeability and Mint Authority
The SEAM program is deployed with upgrade authority set to None using the \--final flag. This is the single most important trust guarantee in the protocol. Once deployed, no entity can modify the program bytecode. The program's PDA is the sole mint authority for the SEAM token. Because the program can only issue MintTo instructions through its mine(), resolve(), claim(slot), and claim_on_behalf(winner, slot) flows, it is cryptographically impossible to mint SEAM by any other means. Unissued supply — from empty slots, skipped slots, and forfeited claims — is never minted. There is no disburse_reserve() instruction, no foundation disbursement key, and no mechanism that can mint tokens that were not won through active mining.

The SEAM token mint is itself a PDA of the SEAM program, created atomically during the init() instruction. The mint address is derived from a vanity seed string chosen after devnet deployment — the seed is ground until the resulting PDA carries a recognizable prefix. Because the PDA is derived purely from the program ID and the seed, the mint address is mathematically bound to the program address with no dependency on any wallet keypair. The mint authority is a separate PDA derived from seeds \[b\"mint_authority\"\] — also program-owned and signing all MintTo calls via invoke_signed.

This architecture means the mint has been program-controlled from the moment it existed. There is no window during which a human keypair held mint authority. The init() transaction simultaneously creates the mint PDA, sets the mint authority to the program PDA, initializes GlobalStatsPDA with genesis_slot, and writes the GenesisPDA record. The deployment transaction IS the token genesis transaction — verifiable on any explorer from a single transaction signature.

> // Mint PDA derivation
>
> seeds: \[b\"\<vanity_seed\>\"\] // ground after devnet deploy
>
> program_id: SEAM_PROGRAM_ID
>
> // MintAuthority PDA — signs all MintTo calls
>
> seeds: \[b\"mint_authority\"\]
>
> program_id: SEAM_PROGRAM_ID
>
> // init() sequence (12 accounts, single transaction)
> // All PDA bumps derived on-chain via find_program_address — no user-supplied bumps
> // Instruction data: [0xFF] — one byte, all config hardcoded in constants
>
> 1\. Derive all PDA bumps on-chain via find_program_address
>
> 2\. CreateAccount for mint PDA via invoke_signed
>
> 3\. InitializeMint2 CPI — decimals: 6, authority: mint_authority PDA, freeze: None
>
> 4\. CreateMetadataAccountV3 CPI — name, symbol, URI, is_mutable: false
>
> 5\. UpdateMetadataAccountV2 CPI — set update_authority to system program (dead authority)
>
> 6\. Initialize GlobalStatsPDA — genesis_slot, current_reward, era, mint_authority_bump
>
> 7\. Initialize MiningSlotPDA — entry_count: 0, max_entries: 309, slot_number: current_slot
>
> 8\. Initialize BurnTrackerPDA — total_burned: 0
>
> 9\. Write GenesisPDA — slot, timestamp, message
>
> 10\. SPL Memo CPI — launch message attributed to deployer
>
> // init_winner_queue() — separate instruction (4 accounts), same transaction
> // Required due to 10KB CPI CreateAccount limit
>
> 11\. Initialize WinnerQueuePDA — head: 0, capacity: 182, total_wins: 0
>
> solana program deploy seam.so \--final

Any token claiming to be SEAM but whose mint authority is not this program's MintAuthority PDA is not the canonical token. The mint address itself is a PDA of the SEAM program — verifiable by anyone who knows the vanity seed and the program ID. The upgrade authority field of the deployed program will show None. Both are verifiable by any participant via any Solana explorer or by inspecting the published source code.

## 6. Edge Case Specification
Because the program is non-upgradeable, every edge case must be handled correctly at deployment. The following table specifies the canonical behavior for all identified edge cases. This section serves as the formal specification for the implementation and audit.

**Scenario**                  **Detection**                                **Resolution**

Normal new slot               current_slot \> pda_slot                     Resolution fires inline in mine(). PDA wiped, new slot opened.

Single skipped slot           current_slot - pda_slot == 2                 Slot reward credited to BurnTrackerPDA. Jump directly to current_slot.

Multiple skipped slots        current_slot - pda_slot \> 2                 Bounded loop through era boundaries: each era's skipped slots burned at that era's reward rate. O(era_count), max 30 iterations.

Halving boundary in skip      skipped range spans era boundary             Split calculation: pre-boundary slots at old rate, post-boundary at halved rate.

Slow or absent resolver       mine() detects stale PDA slot                mine() self-resolves. Resolver bot is optional optimization, not a liveness requirement.

MiningSlotPDA full            entry_count \>= max_entries (header field)   mine() returns SlotFull error. State unchanged. Miner loses fee, retries next slot. Buffer can be expanded permissionlessly via expand_buffer().

Zero mining entries in slot   entry_count == 0 at resolution               Full slot reward → BurnTrackerPDA. No winner record written.

> *The skipped-slots + halving-boundary case is the most subtle. If a network outage causes slots to be skipped across an era boundary, the program must calculate reserve contributions at two different reward rates. The implementation uses a bounded loop through era boundaries — at most 30 iterations — with CU cost proportional to the number of era boundaries crossed, not the number of slots skipped.*

### 6.1 Zero Participation Liveness
The protocol handles zero mining activity indefinitely without any failure state. If no mine() transaction ever lands after deployment, every slot reward accumulates in BurnTrackerPDA as permanently unissued supply. The program never enters an error state, never requires admin intervention, and never becomes unrecoverable. A single mine() call at any point in the future — even years after deployment — triggers resolution of all skipped slots in O(1) via the bulk skip calculation and opens a new mining window. The protocol is as durable as the Solana network itself.

## 7. Validator Economics
### 7.1 The Indirect Benefit Model
SEAM does not modify Solana's fee distribution mechanism. Validators earn priority fees through the existing runtime, independent of the SEAM program. The protocol's contribution to validators is indirect but structural: it creates a permanent, protocol-level incentive for users to submit high-frequency transactions to the network.

Each mine() call is a standard Solana transaction. Miners who wish to maximize their probability of winning must submit many transactions per slot. In a competitive mining environment, this generates sustained baseline transaction volume. When network load is already high, miners must attach elevated priority fees to ensure their transactions are processed quickly — directly increasing validator revenue above the SEAM-free baseline.

### 7.2 The Dual Fee Pressure Loop
SEAM creates two distinct sources of fee pressure operating simultaneously:

-   Mining fee pressure — Spam transactions competing to land at floor(N/2). More miners means more competition means higher priority fees on mine() calls.

-   Resolver fee pressure — Jito bundle competition to be the first transaction of the new slot and capture the 30% resolver reward. Resolver bots will bid up Jito tips to guarantee first position, generating additional validator revenue through the Jito tip distribution mechanism.

These two pressures are independent and additive. A heavily mined slot generates fee pressure from both miners during the slot and from resolver bots at the slot boundary. Both flow to validators through Solana's existing mechanisms.

A second-order effect strengthens this further: as competition increases, miners raise priority fees to land transactions reliably. Higher fees raise the cost per transaction, which raises the break-even SEAM price required for mining to remain profitable. This means competition itself raises the minimum viable token price — a self-reinforcing value floor that does not exist in proof-of-work or most other token mechanisms. Unlike Bitcoin where mining cost is external (electricity, hardware), SEAM's mining cost is endogenous — generated by the competitive behavior itself.

### 7.3 Localized Fee Market Compatibility
Solana's account-based fee prioritization means transactions contending on the same writable accounts compete in the same fee priority queue. Because mine() writes primarily to MiningSlotPDA — a SEAM-specific account — fee competition is concentrated among mining transactions rather than uniformly distributed across all network activity. This substantially reduces the impact on unrelated programs but does not eliminate it. Heavy SEAM mining still consumes block space and contributes to overall network load. The protocol makes no claim of complete fee isolation — the congestion externality is real and is acknowledged honestly in the risks section.

### 7.4 Validator Fee Floor
At maximum CU-constrained saturation of approximately 82,000–108,000 mine calls per block (the limit imposed by the 60M CU block budget at ~557–729 CU each, increasing under SIMD-286), validators receive a guaranteed base fee floor of approximately 82,000–108,000 × 5,000 lamports = 0.41–0.54 SOL per slot. Across Solana's approximately 216,000 daily slots this approaches 89,000–117,000 SOL per day at full competition — independent of SEAM token price, independent of who wins each slot, and independent of priority fees. This floor scales with mining participation and is denominated entirely in SOL.

Priority fees add to this floor when the expected SEAM reward per transaction exceeds the base fee in value — a function of competition level and SEAM market price that the protocol does not control. The base fee floor is the mechanically guaranteed minimum. The resolver Jito tip competition at each slot boundary generates a second, independent revenue stream for validators above this floor.

### 7.5 Miner Economics
Mining costs 2.16 SOL per epoch regardless of competition — one epoch is approximately 432,000 slots or two days. This is the fixed cost floor: 432,000 transactions at 5,000 lamports base fee each. Priority fees are additional and voluntary. Returns scale linearly with your share of total slot activity. The cost per SEAM column in the table below is also the break-even SEAM price in SOL — the minimum price at which mining becomes profitable at each competition level.

The table below shows expected returns for a miner submitting one transaction per slot over one full epoch at Era 1 reward rates, across different competition levels. The SOL cost is identical in all scenarios — only the expected SEAM earned changes.

**Competition**                   **Win Chance/Slot**   **Expected Wins**   **Expected SEAM**   **Cost per SEAM (SOL)**

Solo (only miner)                 100%                  432,000             15,120,000 SEAM     \~0.00000014 SOL

10 total miners (1 tx each)       10%                   43,200              1,512,000 SEAM      \~0.0000014 SOL

100 total miners (1 tx each)      1%                    4,320               151,200 SEAM        \~0.000014 SOL

1,000 total miners (1 tx each)    0.1%                  432                 15,120 SEAM         \~0.000143 SOL

10,000 total miners (1 tx each)   0.01%                 43                  1,512 SEAM          \~0.00143 SOL

Early participation when competition is lowest carries the highest expected return per SOL spent — the same dynamic that rewarded early Bitcoin miners. A solo miner in the first epoch earns 15,120,000 SEAM for 2.16 SOL. At 10,000 competing miners sending the same volume, the same 2.16 SOL yields 1,512 SEAM. The protocol does not artificially cap early rewards or throttle supply to late entrants — the market determines participation levels and therefore individual returns.

Miners who submit more transactions per slot increase their win probability proportionally. A miner sending 10 transactions in a slot with 100 total entries has a 10% win chance versus 1% for a single-transaction miner. The additional cost is 9 more base fees per slot. Sophisticated miners will calibrate transaction volume against expected slot competition in real time, exactly as Bitcoin miners calibrate hash rate against network difficulty.

> *These figures assume base fees only and Era 1 slot rewards of 50 SEAM. Actual returns depend on competition levels, priority fees paid, and the market value of SEAM — none of which the protocol controls or predicts. This table is for mechanical illustration only and does not constitute a return projection.*

## 8. Security Analysis
### 8.1 Counter Integrity
The atomic counter in MiningSlotPDA is incremented within Solana's serialized account write model. No two mine() calls can execute concurrently against the same MiningSlotPDA. Each entry is written at position entry_count, which is then incremented atomically. No two entries can occupy the same position. There is no race condition and no mechanism by which two entries can share the same array index.

### 8.2 Strategic Timing Attacks
A miner who can observe the current counter value on-chain may attempt to time submissions to land near floor(N/2). This is not an attack — it is the intended competitive behavior. The uncertainty is that N is unknown until the slot closes, meaning any targeting strategy must make probabilistic assumptions about future activity. This uncertainty bounds the advantage available to sophisticated timers and preserves meaningful competition for less sophisticated participants. The mechanism rewards technical sophistication without excluding casual participants.

### 8.3 Self-Resolution
A miner who is first in the new slot captures both the resolver reward (30%) and their own mining entry for the current slot. This dual capture is permitted by design — it rewards the technically sophisticated behavior of timing submissions across a slot boundary. It does not compromise protocol fairness because the slot N winner was already determined by the previous slot's entries, which are immutable by the time the new slot opens.

### 8.4 Sybil Resistance
SEAM requires no identity or stake. Sybil resistance is economic: each mine() call costs SOL in transaction fees. A miner generating many wallet addresses still pays per transaction. The cost of additional identities is the transaction fee cost, which flows to validators. There is no free-rider path — additional sybil accounts require additional spending.

### 8.5 Resolver Liveness
Resolution cannot be blocked. The mine() instruction self-resolves — any miner who calls mine() in a new slot triggers resolution of the previous slot as a side effect. The standalone resolve() instruction is an optimization for specialized bots, not a liveness requirement. Even if every resolver bot went offline simultaneously, the next mine() call from any miner would restore resolution automatically.

### 8.6 WinnerQueuePDA Ring Overflow
If a winner does not claim before their ring buffer position is overwritten, their WinnerRecord is forfeited. The claim window depends on the current capacity — initially 182 slots (~73 seconds), expandable to 9,000 slots (~1 hour) via expand_winner_queue(). Before overwriting, the program checks the claimed flag and amount of the record at the target ring position (ring_index = slot % capacity). If claimed = false and amount \> 0, the unclaimed amount is forfeited to the BurnTrackerPDA.

Critically, forfeiture requires no mint CPI and no unknown accounts. The BurnTrackerPDA is a fixed known address that the resolver always includes in the transaction. Forfeiture is a pure arithmetic write — the program reads total_burned in BurnTrackerPDA and increments it by the forfeited amount. Tokens credited here are never minted under any circumstances. There is no governance instruction, no key, and no mechanism that can ever mint forfeited supply.

The forfeiture check runs on every resolution regardless of whether forfeiture fires. In the common case where claims happen promptly the branch costs \~20 CU. When forfeiture fires the cost rises to \~70 CU. The amount \> 0 guard prevents no-op writes on the first ring wrap when positions have never been written.

> // Forfeiture check — runs before every WinnerRecord overwrite
>
> let write_pos = ring_index(resolved_slot); // slot % capacity
>
> let rec = 24 + (write_pos \* 56); // record offset in WinnerQueuePDA
>
> let claimed = queue_data\[rec + 48\]; // claimed flag
>
> let amount = u64::from_le_bytes(queue_data\[rec+40..rec+48\]);
>
> if claimed == 0 && amount \> 0 {
>
> // Increment burn ledger — no mint CPI, no unknown accounts
>
> let burned = u64::from_le_bytes(burn_data\[8..16\]);
>
> burn_data\[8..16\] = (burned + amount).to_le_bytes();
>
> emit ForfeitureEvent { slot: rec_slot, amount, resolver };
>
> }
>
> // Overwrite with new winner at ring_index(slot)

A ForfeitureEvent (discriminator 0x04) is emitted via sol_log_data whenever forfeiture fires. Indexers and monitoring tools subscribe to this event as an anomaly signal — a burst of forfeiture events indicates claim bots are offline and the community should be alerted. In normal operation with active bots the ForfeitureEvent should be rare to nonexistent.

The claim_on_behalf(winner, slot) bounty mechanism and the off-chain findUnclaimedWins(pubkey) SDK helper together ensure that bots have every incentive and all the information needed to claim within seconds of resolution. The claim window and the forfeiture mechanics are last-resort safety valves, not expected operating conditions.

### 8.7 MiningSlotPDA Capacity
The MiningSlotPDA deploys with 309 entries (9,920 bytes, sized to fit within the 10KB CPI CreateAccount limit) and can be expanded permissionlessly via the expand_buffer() instruction. Each expand_buffer() call increases capacity by exactly MAX_PERMITTED_DATA_INCREASE (10,240 bytes = 320 entries) — the maximum permitted by the Solana runtime per realloc call. The hard ceiling is MAX_PERMITTED_DATA_LENGTH (10 MiB = 327,679 entries). The CU budget — not the buffer — is the ceiling on realistic participation: ~82,000–108,000 mine calls fit within the 60 million CU block limit at ~557–729 CU each (increasing further under SIMD-286). If a slot reaches the current max_entries before the CU limit, mine() returns a SlotFull error gracefully — miner retries next slot. Any participant can expand the buffer by calling expand_buffer() and paying the exact rent delta, calculated live from the Rent sysvar.

### 8.8 Reentrancy
The is_resolving flag in the MiningSlotPDA header acts as a reentrancy guard during the resolution CPI sequence. The flag is set before any token CPI is issued and cleared after all state writes are complete. Any concurrent attempt to resolve the same slot while the flag is set will fail. In practice, Solana's account lock model prevents concurrent execution against the same account, making this a defense-in-depth measure.

### 8.9 Program Upgrade Attack
The upgrade authority is set to None at deployment. This eliminates the upgrade attack surface entirely. No key exists that could modify the program. No governance mechanism can authorize an upgrade. No social engineering attack against any individual or organization can result in unauthorized token minting. The security guarantee is cryptographic, not organizational.

### 8.10 Validator Transaction Ordering Attack
A Solana leader has discretion over transaction ordering within their slot. A rogue validator could in principle attempt to insert their own mine() transaction at position floor(N/2) by predicting the final entry count N for the slot and timing their transaction accordingly. This attack is substantially harder than it appears and is economically self-defeating.

The technical difficulty: N is not known until the slot closes. The validator processes transactions as they arrive in real time over the full 400ms slot. Predicting the final N requires knowing how many mining transactions will arrive in the remaining milliseconds — a value that depends on external miner behavior, network propagation variance, and random timing. Any validator who guesses wrong lands off-center and does not win the slot reward. Consistent accuracy would require statistical near-certainty about future transaction arrival, which is not achievable against a diverse, unpredictable miner population.

The economic disincentive: A validator's primary revenue from SEAM mining is priority fees attached to every mine() transaction it processes — revenue that is denominated in SOL and is immediate regardless of who wins the slot reward. If miners detect a specific validator winning at suspiciously perfect middle positions during their own leader slots — which is detectable on-chain, since every entry's counter index is permanently recorded in the WinnerQueuePDA — they can reduce or stop mining during that validator's leader slots. The validator then loses priority fee revenue from potentially thousands of mine() transactions per slot in exchange for a token reward worth 30% of the current slot reward. At any rational SEAM valuation, this trade is negative for the validator.

The community response: The leader schedule is public and deterministic in advance on Solana. Any participant can precompute which validator leads which slot and cross-reference that against WinnerQueuePDA records. A statistically improbable win rate during a validator's own leader slots is detectable by any observer with basic on-chain analysis. The appropriate response is collective — miners reduce activity on that validator's slots, withdrawing fee revenue directly. No protocol-level enforcement is needed because economic self-interest enforces honest behavior more reliably than any slashing mechanism.

### 8.11 Arithmetic Safety
All financial arithmetic uses checked operations throughout the implementation. Any overflow or underflow results in a program error and transaction failure rather than silent corruption. This applies to reward calculations, balance updates, era boundary arithmetic, and skipped slot accumulation.

### 8.12 Multi-Instruction and CPI Attack Prevention
SEAM enforces a strict one-fee-per-entry guarantee through two complementary checks applied at the start of every mine() and resolve() call before any state is written.

The first check rejects CPI calls. The Solana runtime exposes the current call stack depth via get_stack_height(). A transaction-level instruction executes at depth 1. Any CPI call arrives at depth 2 or higher. mine() checks this value and returns SeamError::CpiNotAllowed if the depth exceeds 1. This prevents an attacker program from CPI-calling mine() multiple times within a single transaction fee, which would otherwise allow hundreds of entries for the cost of one fee.

The second check rejects any transaction containing more than one mine() or mine_fast() instruction regardless of who signs them. The Instructions sysvar exposes all instructions in the current transaction at runtime. Before parsing the sysvar data, the program validates that the passed account's address matches the canonical Instructions sysvar ID — this prevents an attacker from substituting a crafted account with fake sysvar data that hides additional mine() instructions. After validation, mine() iterates the instruction list and checks whether any other instruction in the same transaction targets the SEAM program with either the mine() tag byte (0x00) or the mine_fast() tag byte (0x05). If one is found, the transaction fails with SeamError::MultipleSeamInstructions. This rule applies regardless of signer — two different wallets coordinating mine() calls in the same transaction gain information about each other's counter positions and can use that information to time the center, defeating the spam incentive.

> // Both checks run before any state is written (\~210 CU total)
>
> if get_stack_height() \> 1 {
>
> return Err(SeamError::CpiNotAllowed.into());
>
> }
>
> for each ix in transaction_instructions (excluding self) {
>
> if ix.program_id == SEAM_PROGRAM_ID && (ix.data\[0\] == MINE_TAG || ix.data\[0\] == MINE_FAST_TAG) {
>
> return Err(SeamError::MultipleSeamInstructions.into());
>
> }
>
> }

claim(slot) and claim_on_behalf() are deliberately exempt from these restrictions. Multiple claim instructions in a single transaction are legitimate — a winner claiming several slots or a bot claiming for multiple winners in one transaction is efficient and does not affect the mining game. The restriction applies only to instructions that create new mining entries.

> *The Instructions sysvar check inspects mine() tag bytes (0x00) and mine_fast() tag bytes (0x05), not all SEAM instructions. A transaction containing both mine() and claim(slot) is valid — the check specifically targets coordination of entry-creating calls.*

## 9. Comparison to Proof of Work
SEAM is designed as a spiritual analog to Bitcoin's proof-of-work mining, adapted for Solana's high-throughput architecture. The comparison is instructive for understanding both what SEAM inherits from Bitcoin and where it deliberately diverges.

**Property**         **Bitcoin PoW**               **SEAM Proof of Spam**

Work performed       SHA-256 hash computation      Transaction submission to Solana

Winner selection     Lowest hash meets target      Closest to floor(N/2) by arrival counter

Reward schedule      \~4-year halving              1-year halving

Max supply           21,000,000 BTC (8 decimals)   \~21,000,000,000 SEAM (6 decimals)

Mint authority       Protocol rules (no key)       Non-upgradeable program (no key)

Pre-mine             None                          None

Validator benefit    Block reward + fees           Priority fee pressure from spam

Energy consumption   Extremely high                Near-zero marginal cost

Hardware advantage   ASICs dominate                Low-latency nodes + Jito bundles

Fair launch          Yes                           Yes

The most significant departure from Bitcoin is the nature of the work performed. Bitcoin's SHA-256 hashing is computationally expensive but produces no economic value outside the mining context — it is work for work's sake, valued precisely because it is wasteful. SEAM's transaction submission is economically productive: it directly funds validator operations, contributes to network liveness, and stress-tests the fee market. In this sense SEAM mining is more economically efficient than proof-of-work while preserving the same trustless, permissionless distribution guarantee.

The hardware advantage dynamic is also meaningfully different. Bitcoin mining has centralized around ASIC manufacturers and large mining pools with access to cheap electricity. SEAM mining advantages accrue to participants with low-latency Solana RPC connections, efficient transaction construction pipelines, and Jito bundle access — infrastructure that is broadly available and geographically distributed. There is no SEAM ASIC equivalent that would create winner-take-most dynamics.

## 10. Risks and Limitations
### 10.1 Network Congestion Externalities
Large-scale SEAM mining increases Solana network transaction volume. While account-based fee prioritization concentrates fee competition among mining transactions, heavy mining activity during periods of high organic demand will still consume block space and may contribute to elevated fees for unrelated programs. This is a known and accepted trade-off. The protocol makes no attempt to throttle mining activity — any such mechanism would require an upgradeable program and introduce centralization risk.

### 10.2 Philosophical Opposition
SEAM will attract criticism from participants who consider transaction spam harmful to network health regardless of its economic incentive structure. This criticism is particularly likely from Solana core contributors who have invested significant effort in spam mitigation infrastructure. The protocol's response is that it monetizes economic behavior that already exists on the network during high-demand events, and that account-based fee prioritization concentrates the fee pressure among mining transactions rather than distributing it uniformly. The criticism is noted honestly rather than dismissed.

### 10.3 Slot Time Variability
Solana's average slot time is approximately 400ms but individual slot times vary. The halving schedule is defined in slot count, not wall clock time. If Solana's average slot time changes materially due to protocol upgrades, the calendar-year halving estimates in this document will drift. The slot-count-based schedule is canonical — year-based descriptions are approximations.

### 10.4 Miner Centralization
As with Bitcoin, mining may centralize over time among participants with the lowest latency, most efficient transaction pipelines, and best Jito bundle access. This is an inherent property of any competitive mining system. The protocol does not prevent it. Early participation carries higher expected returns due to lower competition and higher per-slot rewards.

### 10.5 Smart Contract Risk
The program is non-upgradeable. Any bug present at deployment is permanent. A vulnerability in reward calculation or PDA validation could result in incorrect token distribution with no recovery path. There is no fund custody risk — the program only mints tokens, it does not hold SOL or user assets. This risk is mitigated by comprehensive devnet testing against this specification (122 automated tests across all instruction paths, security rejections, and edge cases using Mollusk SVM), multiple manual audit passes, and AI-assisted code review. The source code is published at mainnet deployment alongside a reproducible build verification — anyone can independently confirm the deployed binary matches the published source using solana-verify.

### 10.6 WinnerQueue Forfeiture
Winners who do not claim before their ring buffer position is overwritten forfeit their rewards permanently. The initial claim window is approximately 73 seconds (182 slots) and is expandable to approximately 1 hour (9,000 slots) via expand_winner_queue(). The forfeited amount is credited to the BurnTrackerPDA — no mint CPI is ever issued against it. Forfeited SEAM is permanently unissued supply, reducing the real circulating total below the theoretical maximum. Participants who lose access to their wallet or are unaware of the claiming requirement may lose earned tokens with no recovery path. The claim_on_behalf(winner, slot) mechanism with its 5% bounty creates strong market incentives for bots to claim within seconds of resolution. The off-chain findUnclaimedWins(pubkey) SDK helper lets anyone discover unclaimed slots at zero on-chain CU cost. ForfeitureEvents emitted as sol_log_data anomaly signals allow monitoring tools to alert the community if claim bots go offline.

### 10.7 Liquidity Risk
SEAM has no guaranteed liquidity at launch. Token value is entirely determined by secondary market participants. The protocol does not provide, guarantee, or subsidize any liquidity pool. Participants should assume zero liquidity at genesis and treat any secondary market as emergent rather than guaranteed.

### 10.8 Token Program Dependency
SEAM calls the SPL Token program address for all MintTo operations. P-Token replaced SPL Token in-place under SIMD-0266 — the canonical address is identical before and after activation. There is no P-Token-specific address that could become invalid. The relevant risk is that any future Solana network upgrade could modify the token program interface in a way that breaks SEAM. Because SEAM is non-upgradeable it cannot adapt to interface changes. This risk is substantially mitigated by the fact that the SPL Token external interface has been stable for years and SIMD-0266 explicitly preserved byte-level compatibility as a design requirement. The risk cannot be eliminated entirely given the non-upgradeable design, but it is substantially lower than previously stated.

## 11. Comparison to ORE — The Precedent on Solana
ORE is the closest existing reference point for SEAM. Launched on April 2, 2024 by pseudonymous developer HardhatChad, ORE was the first proof-of-work mining token deployed on Solana. Its history is directly instructive for understanding both the opportunity SEAM addresses and the risks it must navigate honestly.

### 11.1 What ORE Proved
ORE V1 accidentally created exactly the mechanism SEAM intentionally builds. V1 rewarded constant transaction submissions, causing miners to flood the network with hash attempts to maximize their chances. Within two weeks of launch the protocol reached 124,000 users and 12 million transactions, briefly becoming the single most active program on all of Solana. Validators earned significant fee revenue. The demand for a fair-launch mining token on Solana was demonstrated beyond any doubt.

The V1 congestion was severe enough to expose a latency bug in Solana's networking layer and disrupt unrelated dApps. HardhatChad paused mining on April 16, 2024 and relaunched as V2 in August 2024 with a redesigned mechanism specifically engineered to eliminate spam. SEAM arrives after Solana shipped the infrastructure improvements that V1 stress-tested — QUIC, stake-weighted QoS, and account-based fee prioritization. The network is now substantially better equipped to handle the load ORE V1 accidentally created. SEAM is the protocol ORE V1 accidentally was, deployed on an infrastructure that can now support it by design.

### 11.2 How ORE V2 Diverged
ORE V2 changed the mechanism so fundamentally that it is difficult to describe it as proof-of-work mining in any traditional sense. Miners deploy SOL on blocks in a 5x5 grid. At the end of each 60-second round, a random number generator selects one winning block. All SOL from the 24 losing blocks is redistributed to miners on the winning block proportionally. The hash computation that defined V1 is gone. The result is closer to on-chain roulette than mining — a genuinely innovative mechanism, but a different product entirely from what V1 promised.

ORE has also been upgraded twice, changing its supply cap, emission schedule, and core mechanism between versions. Every change required trust in the development team to execute faithfully. This upgrade history is not a criticism — it reflects a team responding honestly to problems. But it means ORE cannot make the guarantee that is SEAM's core property: the rules were set at deployment and can never change.

### 11.3 Side-by-Side Comparison

**Property**               **ORE V1**                        **ORE V2**                 **SEAM**

Launch date                April 2024                        August 2024                April 2026 (target)

Mining mechanism           Hash computation (DrillX)         SOL wagering on 5x5 grid   Transaction submission

Round duration             60 seconds                        60 seconds                 \~400ms (one slot)

Rounds per minute          1                                 1                          \~150

Winner selection           Best hash (proportional share)    Random block selection     Closest to floor(N/2)

Spam incentive             Accidental — eliminated in V2   Eliminated by design       Intentional — the mechanism

Validator fee benefit      Indirect (accidental spam)        Minimal                    Direct + dual (miners + resolvers)

Max supply                 21M (changed to 5M in V2)         5M                         \~21B

Halving schedule           Linear \~1 ORE/min over 40yr      Same emission model        Annual halvings

Pre-mine                   None                              None                       None

Program upgradeable        Yes — upgraded to V2            Yes                        No — frozen at deploy

Sell pressure mitigation   None (caused crash in V1)         Staking + 10% claim tax    None — market determines

Hardware advantage         CPU (DrillX)                      None (SOL wagering)        Low-latency RPC + Jito

VC funding                 Post-V1 seed round                Yes (Solana Ventures)      None

Jito tip competition       No                                No                         Yes — resolver race every slot

Network congestion         Severe (paused)                   Eliminated                 Intentional + account-scoped

### 11.4 The Sell Pressure Problem
ORE V1 identified a genuine problem that SEAM does not solve: miners who receive tokens have no built-in reason to hold them. ORE V1 saw its price drop from approximately ,000 to 20 as miners claimed and immediately sold. ORE V2 addressed this with staking multipliers and a 10% refining fee tax on claims. SEAM makes no attempt to mitigate sell pressure through protocol mechanics. This is a deliberate choice — any mechanism that creates holding incentives requires either an upgradeable program or complex on-chain governance, both of which compromise the non-upgradeability guarantee. The honest expectation is that SEAM will experience sell pressure from miners, particularly in early high-emission eras. Whether the secondary market absorbs this is determined by demand, not protocol design.

### 11.5 What SEAM Offers That ORE Does Not
-   Immutability — SEAM deploys once, frozen forever. ORE has been rewritten twice. The rules of SEAM are the same on day 3,000 as on day 1.

-   Intentional spam incentive — ORE V2 specifically eliminated spam as a mining strategy. SEAM makes spam the only strategy. This produces stronger and more persistent validator fee pressure.

-   400ms slot granularity — ORE operates on 60-second rounds. SEAM operates on Solana slots, producing 150 mining events per minute versus ORE's 1. Fee pressure is correspondingly more continuous and granular.

-   Dual fee pressure — The resolver race at each slot boundary creates a second independent source of Jito tip competition that ORE has no equivalent of.

-   No sell pressure mitigation mechanics — a philosophical difference. SEAM trusts the market to price the token; it does not engineer artificial holding incentives.

-   No investment funding — ORE received seed funding from Solana Ventures and Foundation Capital after V1. SEAM has no venture backing and no institutional allocation. The fair launch guarantee is structurally cleaner.

> *ORE V1's unintentional stress test of Solana's infrastructure is the single most important precedent for SEAM. It proved the demand, identified the risks, and triggered the network improvements that make SEAM viable. SEAM is not competing with ORE — it is completing the experiment ORE started and then walked away from.*

## 12. Deployment and Launch Sequence
SEAM is a non-upgradeable program. The deployment sequence below reflects practical verification steps rather than a formal enterprise release process. The program has no admin keys, no treasury, and no custodial risk — the worst case of an undiscovered bug is incorrect token distribution, not fund loss. Verification is handled through devnet battle-testing, 122 automated tests (Mollusk SVM + unit tests), multiple manual security audit passes, and AI-assisted code review before mainnet deployment. The deployed binary is verifiable against the published source using the solana-verify tool by Ellipsis Labs and OtterSec — anyone can reproduce the build deterministically and confirm it matches the on-chain program hash.

1.  Implement program in Pinocchio against this specification. Full unit and integration test suite on devnet.

2.  Run 122 automated tests (73 Mollusk SVM integration + 49 unit) covering all instruction paths, security rejections, edge cases, and arithmetic. Multiple manual audit passes and AI-assisted code review.

3.  Devnet stress test — mine(), resolve(), claim(), and claim_on_behalf() under simulated load. Verify all edge cases from Section 6.

4.  Publish TypeScript SDK to npm as \@seam-protocol/sdk.

5.  Build final binary using solana-verify inside Docker for a reproducible, deterministic build.

6.  Mainnet deployment with \--final flag. Upgrade authority burned. Upload on-chain verification data via solana-verify verify-from-repo.

7.  Whitepaper, source code, SDK, and canonical bot implementations published simultaneously.

> *Reproducible builds are achieved using solana-verify (Ellipsis Labs / OtterSec) which builds the program inside a pinned Docker container, producing a byte-identical binary on any machine. After deployment, solana-verify verify-from-repo uploads a on-chain PDA containing the program address, GitHub URL, and commit hash. Anyone can then independently verify the build by running the same command — no trust in the deployer required. Solana Explorer and SolanaFM display a verified badge automatically once the on-chain verification data exists.*

### 12.1 Canonical Resources
The following are the official and canonical resources for the SEAM protocol. Any resource not listed here should be treated as unofficial until verified through one of these channels.

> **Website:** seamprotocol.xyz
>
> **Twitter:** x.com/seamprotocol
>
> **GitHub:** github.com/seam-protocol
>
> **Author:** Adit (x.com/Seam_dev)
>
> *The program address published at mainnet deployment is the canonical identifier of the SEAM protocol. Any token whose mint authority does not match that address is not SEAM. Verify the program address through the GitHub repository before interacting with any SEAM-related contract.*

## 13. Conclusion
Proof of Spam introduces a mining mechanism that turns Solana's high-throughput architecture into a fair, trustless token distribution engine. By rewarding the miner who lands nearest the statistical center of slot activity, SEAM creates a probabilistic, permissionless, and fully deterministic competition that is open to any participant with a Solana wallet. The deflationary supply schedule, non-upgradeable mint authority, and zero pre-mine guarantee that the token's scarcity and fairness properties are enforced by mathematics and code rather than trust.

The protocol aligns incentives across all participants: miners are incentivized to spam, validators benefit from the fee pressure that spamming generates, resolver bots compete via Jito tips at slot boundaries, and claim bots keep the winner queue clean for a small bounty. No team can print tokens. No upgrade key can change the rules. The spam is the work. The work is the distribution. The distribution is the point.

***\"Mine the seam.\"***
