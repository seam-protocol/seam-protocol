<p align="center">
  <h1 align="center">SEAM Protocol</h1>
  <p align="center">
    <strong>A Deflationary Proof of Spam Mining Token on Solana</strong>
  </p>
  <p align="center">
    <a href="https://seamprotocol.xyz">Website</a> &middot;
    <a href="https://x.com/seamprotocol">Twitter</a> &middot;
    <a href="SEAM_Whitepaper_v1.0.md">Whitepaper</a>
  </p>
</p>

---

Every ~400ms slot, miners submit transactions competing to land at position `floor(N/2)` — the statistical center of all mining activity. The winner earns 70% of the slot reward. The resolver who triggers resolution earns 30%.

Supply halves annually. Non-upgradeable. No pre-mine. No governance. No team allocation.

## Addresses

| | Address |
|---|---|
| **Program** | [`SEAMoEpc4YkQM8cajQnWT85NMx3AajQW5dPNJKkoDfM`](https://solscan.io/account/SEAMoEpc4YkQM8cajQnWT85NMx3AajQW5dPNJKkoDfM) |
| **Mint** | [`SEAMyeZBEyqv4qfgpFVyA9YJA8NhdEX1DujxbCqVxq6`](https://solscan.io/token/SEAMyeZBEyqv4qfgpFVyA9YJA8NhdEX1DujxbCqVxq6) |

## How It Works

```
Slot N: 5 miners submit mine() transactions
        Entries: [A, B, C, D, E]
        Winner:  floor(5/2) = index 2 → Miner C wins

Slot N+1: First mine() call resolves Slot N
          → 70% (35 SEAM) to Miner C
          → 30% (15 SEAM) to resolver
```

More spam = higher probability of landing at the center. The gamesmanship IS the game.

## Performance

Built with [Pinocchio](https://github.com/anza-xyz/pinocchio) — zero-overhead Solana framework. No deserialization. No heap allocations. Every CU optimized.

| Instruction | CU | Description |
|---|---|---|
| `mine_fast()` | **557** | Optimistic same-slot mine (3 accounts) |
| `mine()` | **729** | Full mine, same slot (12 accounts) |
| `mine()` + resolution | **5,698** | Resolver is also winner — single MintTo 100% |
| `claim()` | **6,009** | Winner self-claim |
| `claim_on_behalf()` | **7,653** | Third-party claim with 5% bounty |

> For comparison, a typical Anchor program consumes 50,000–200,000 CU for similar operations.

## Quick Start

### Mine with the CLI

```bash
# Build
cd cli && cargo build --release

# Start mining (defaults to mainnet program)
seam-mine --keypair ~/.config/solana/id.json --priority-fee 1000

# Check protocol state
seam-status

# Check your miner stats
seam-status --miner <YOUR_PUBKEY>
```

### Build the program

```bash
# Build the on-chain program
cd program && cargo build-sbf

# Run all 122 tests
cd program && cargo test
```

## Architecture

**10 instructions** — every operation the protocol supports:

| Tag | Instruction | Accounts | Purpose |
|-----|-------------|----------|---------|
| `0x00` | `mine()` | 12 | Record entry + self-resolve previous slot |
| `0x01` | `resolve()` | 10 | Standalone resolution for resolver bots |
| `0x02` | `claim(slot)` | 8 | Winner self-claim (idempotent) |
| `0x03` | `claim_on_behalf()` | 9 | Third-party claim with 5% bounty |
| `0x04` | `expand_buffer()` | 3 | Grow MiningSlotPDA (permissionless) |
| `0x05` | `mine_fast()` | 3 | Optimistic same-slot mine (~557 CU) |
| `0x06` | `expand_winner_queue()` | 3 | Grow WinnerQueuePDA (permissionless) |
| `0x07` | `sweep_mint_lamports()` | 6 | Permissionless excess SOL recovery from mint |
| `0xFE` | `init_winner_queue()` | 4 | Create WinnerQueuePDA (post-init) |
| `0xFF` | `init()` | 12 | One-time protocol initialization |

**6 account types:** MinerAccountPDA, MiningSlotPDA, GlobalStatsPDA, WinnerQueuePDA, BurnTrackerPDA, GenesisPDA

## Key Design Decisions

- **`floor(N/2)` winner selection** — the statistical center. More entries = higher probability.
- **Self-resolution** — `mine()` resolves the previous slot. Liveness guaranteed without resolver bots.
- **Auto-claim** — when resolver is the winner, 100% minted in one CPI. No separate claim needed.
- **Idempotent claims** — `claim()` returns Ok on already-claimed slots. Enables safe batching.
- **Expandable buffers** — MiningSlotPDA (309 → 327K entries) and WinnerQueuePDA (182 → 9,000 records) grow permissionlessly.
- **Non-upgradeable** — upgrade authority set to `None`. No admin keys. Code is permanent.

## CLI Tools

| Tool | Purpose |
|------|---------|
| `seam-mine` | Mining loop with auto-claim and resolution |
| `seam-mine-fast` | Optimistic fast miner (fire-and-forget) |
| `seam-resolve` | Standalone slot resolution |
| `seam-claim` | Self-claim with batch support |
| `seam-claim-on-behalf` | Third-party claim (earn 5% bounty) |
| `seam-expand` | Expand MiningSlotPDA or WinnerQueuePDA |
| `seam-status` | Display full protocol state |
| `seam-init` | One-time protocol initialization |
| `seam-grind-seed` | Vanity mint PDA address grinder |

All tools default to the mainnet program. Override with `--program <ID>` for devnet.

## Repository Structure

```
seam-protocol/
├── program/          On-chain Pinocchio program (Rust, SBF)
│   ├── src/          10 instruction handlers, 6 state modules, events, errors
│   └── tests/        122 tests (73 integration + 49 unit)
├── common/           Shared constants crate (no_std, zero dependencies)
├── cli/              9 CLI tools + instruction builders
├── SEAM_Whitepaper_v1.0.md
└── LICENSE
```

## Security

- **122 automated tests** — Mollusk SVM integration tests execute the real BPF binary
- **Checked arithmetic** — `overflow-checks = true` in release profile
- **CPI rejection** — `mine()` and `resolve()` reject cross-program invocation
- **Multi-mine guard** — one mine per transaction, enforced via Instructions sysvar
- **No admin keys** — deployer check only at init, then authority burned
- **Reproducible builds** — `solana-verify` produces identical hash from source

## License

[MIT](LICENSE)
