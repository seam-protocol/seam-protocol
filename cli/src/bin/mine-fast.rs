// ─────────────────────────────────────────────────────────────────────────────
// seam-mine-fast — SEAM Protocol Optimistic Miner
// ─────────────────────────────────────────────────────────────────────────────
// Submits mine_fast() transactions (3 accounts, sub-500 CU) using fire-and-
// forget sends. Designed to run alongside a full mine() miner that handles
// resolution.
//
// Usage:
//   seam-mine-fast --program <PROGRAM_ID> [--keypair <PATH>] [--url <RPC_URL>]
//                  [--interval <MS>] [--priority-fee <MICROLAMPORTS>]
//
// This miner does NOT handle resolution. Run seam-mine alongside it.
// First-time miners: run seam-mine once first to create ATA + MinerAccountPDA.
// ─────────────────────────────────────────────────────────────────────────────

use clap::Parser;
use solana_cli_config::Config as SolanaConfig;
use solana_commitment_config::CommitmentConfig;
use solana_rpc_client::rpc_client::RpcClient;
use solana_rpc_client_api::config::RpcSendTransactionConfig;
use solana_sdk::{
    instruction::{AccountMeta, Instruction},
    pubkey::Pubkey,
    signature::{read_keypair_file, Signer},
    sysvar,
    transaction::Transaction,
};
use std::str::FromStr;
use std::time::{Duration, Instant};

use seam_cli::{SeamPDAs, MINE_FAST_TAG, MINER_SEED};

#[derive(Parser)]
#[command(
    name = "seam-mine-fast",
    about = "Mine SEAM tokens (fast path, fire-and-forget)"
)]
struct Args {
    /// SEAM program ID (default: mainnet)
    #[arg(long, default_value = seam_cli::DEFAULT_PROGRAM_ID)]
    program: String,

    /// Path to miner keypair (default: Solana CLI config)
    #[arg(long)]
    keypair: Option<String>,

    /// RPC URL (default: Solana CLI config)
    #[arg(long)]
    url: Option<String>,

    /// Interval between sends in milliseconds (default: 10)
    #[arg(long, default_value = "10")]
    interval: u64,

    /// Priority fee in microlamports per CU (default: 0)
    #[arg(long, default_value = "0")]
    priority_fee: u64,

    /// Compute unit limit per transaction (default: 1500, mine_fast uses ~557 CU)
    #[arg(long, default_value = "1500")]
    cu_limit: u32,

    /// Number of sends (default: unlimited)
    #[arg(long)]
    count: Option<u64>,
}

fn main() {
    let args = Args::parse();

    let config =
        SolanaConfig::load(solana_cli_config::CONFIG_FILE.as_ref().unwrap()).unwrap_or_default();

    let rpc_url = args.url.unwrap_or(config.json_rpc_url);
    let keypair_path = args.keypair.unwrap_or(config.keypair_path);

    let program_id = Pubkey::from_str(&args.program).expect("Invalid program ID");

    let miner = read_keypair_file(&keypair_path)
        .expect(&format!("Failed to read keypair from {}", keypair_path));

    let client = RpcClient::new_with_commitment(rpc_url.clone(), CommitmentConfig::processed());

    let pdas = SeamPDAs::derive(&program_id);
    let (miner_pda, _) =
        Pubkey::find_program_address(&[MINER_SEED, miner.pubkey().as_ref()], &program_id);

    println!("═══════════════════════════════════════════════════════");
    println!("  SEAM Fast Miner (fire-and-forget)");
    println!("═══════════════════════════════════════════════════════");
    println!("  RPC:          {}", rpc_url);
    println!("  Program:      {}", program_id);
    println!("  Miner:        {}", miner.pubkey());
    println!("  Miner PDA:    {}", miner_pda);
    println!("  Interval:     {} ms", args.interval);
    println!("  Priority fee: {} microlamports/CU", args.priority_fee);
    println!("═══════════════════════════════════════════════════════");

    // ── Preflight checks ─────────────────────────────────────────────────
    let miner_exists = client
        .get_account(&miner_pda)
        .map(|a| a.owner == program_id)
        .unwrap_or(false);

    if !miner_exists {
        eprintln!("\n  ERROR: MinerAccountPDA does not exist.");
        eprintln!("  Run seam-mine first to create it (one full mine() call).");
        std::process::exit(1);
    }
    println!("\n  MinerAccountPDA exists.");

    let interval = Duration::from_millis(args.interval);

    let mut count = 0u64;
    let mut sent = 0u64;
    let mut rpc_errors = 0u64;

    println!("  Sending mine_fast() — fire-and-forget. Check explorer for results.\n");

    loop {
        let start = Instant::now();
        count += 1;

        if let Some(max_count) = args.count {
            if count > max_count {
                break;
            }
        }

        let blockhash = match client.get_latest_blockhash() {
            Ok(bh) => bh,
            Err(e) => {
                rpc_errors += 1;
                eprintln!("  [{}] Blockhash error: {}", count, e);
                std::thread::sleep(interval);
                continue;
            }
        };

        // Build fresh instruction with entropy each iteration.
        // Program only reads instruction_data[0] (tag) — extra bytes ignored.
        // Without entropy: same signer + same data + same blockhash =
        // same tx signature = leader deduplicates all but the first.
        let mut fast_data = vec![MINE_FAST_TAG];
        fast_data.extend_from_slice(&count.to_le_bytes());
        let fast_ix = Instruction::new_with_bytes(
            program_id,
            &fast_data,
            vec![
                AccountMeta::new(miner.pubkey(), true),
                AccountMeta::new(pdas.mining_slot, false),
                AccountMeta::new_readonly(sysvar::instructions::id(), false),
            ],
        );

        let mut ixs = vec![
            solana_compute_budget_interface::ComputeBudgetInstruction::set_compute_unit_limit(
                args.cu_limit,
            ),
        ];
        if args.priority_fee > 0 {
            ixs.push(
                solana_compute_budget_interface::ComputeBudgetInstruction::set_compute_unit_price(
                    args.priority_fee,
                ),
            );
        }
        ixs.push(fast_ix);

        let tx =
            Transaction::new_signed_with_payer(&ixs, Some(&miner.pubkey()), &[&miner], blockhash);

        // Fire-and-forget: skip preflight so the tx goes directly to the leader.
        // Preflight simulation runs on the RPC's local state which may be a
        // different slot than the leader — causing false SlotMismatch rejections.
        match client.send_transaction_with_config(
            &tx,
            RpcSendTransactionConfig {
                skip_preflight: true,
                ..Default::default()
            },
        ) {
            Ok(sig) => {
                sent += 1;
                println!("  [{}] SENT sig={}", count, sig);
            }
            Err(e) => {
                rpc_errors += 1;
                eprintln!("  [{}] RPC error: {}", count, e);
            }
        }

        let elapsed = start.elapsed();
        if elapsed < interval {
            std::thread::sleep(interval - elapsed);
        }
    }

    println!(
        "\n  Stopped. {} attempts — {} sent, {} RPC errors.",
        count - 1,
        sent,
        rpc_errors
    );
    println!("  Check explorer for on-chain results (success/SlotMismatch).");
}
