// ─────────────────────────────────────────────────────────────────────────────
// seam-mine — SEAM Protocol Miner
// ─────────────────────────────────────────────────────────────────────────────
// Submits mine() transactions in a loop. Each call records a mining entry
// and may trigger resolution of the previous slot (earning the 30% resolver
// reward, or 100% via auto-claim if also the winner).
//
// Usage:
//   seam-mine [--keypair <PATH>] [--url <RPC_URL>]
//             [--interval <MS>] [--priority-fee <MICROLAMPORTS>]
//
// Transactions are sent fire-and-forget (skip preflight, no confirmation wait)
// for maximum throughput. Blockhash is refreshed in a background thread so the
// mining loop never blocks on RPC. Check explorer or seam-status for results.
//
// The miner's ATA is created automatically on first run if it doesn't exist.
// ─────────────────────────────────────────────────────────────────────────────

use clap::Parser;
use solana_cli_config::Config as SolanaConfig;
use solana_commitment_config::CommitmentConfig;
use solana_rpc_client::rpc_client::RpcClient;
use solana_rpc_client_api::config::RpcSendTransactionConfig;
use solana_sdk::{
    hash::Hash,
    instruction::AccountMeta,
    pubkey::Pubkey,
    signature::{read_keypair_file, Signer},
    transaction::Transaction,
};
use std::str::FromStr;
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use seam_cli::{
    create_associated_token_account_instruction, get_associated_token_address,
    SeamPDAs, MINER_SEED,
};

#[derive(Parser)]
#[command(name = "seam-mine", about = "Mine SEAM tokens")]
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

    /// Interval between mine() calls in milliseconds (default: 400 = 1 per slot)
    #[arg(long, default_value = "400")]
    interval: u64,

    /// Priority fee in microlamports per CU (default: 0)
    #[arg(long, default_value = "0")]
    priority_fee: u64,

    /// Compute unit limit per transaction (default: 15000, safe for non-P-Token mainnet)
    #[arg(long, default_value = "15000")]
    cu_limit: u32,

    /// Number of mine() calls (default: unlimited)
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

    let client = Arc::new(RpcClient::new_with_commitment(
        rpc_url.clone(),
        CommitmentConfig::processed(),
    ));

    let pdas = SeamPDAs::derive(&program_id);
    let miner_ata = get_associated_token_address(&miner.pubkey(), &pdas.mint);
    let (miner_pda, _) =
        Pubkey::find_program_address(&[MINER_SEED, miner.pubkey().as_ref()], &program_id);

    println!("═══════════════════════════════════════════════════════");
    println!("  SEAM Miner");
    println!("═══════════════════════════════════════════════════════");
    println!("  RPC:          {}", rpc_url);
    println!("  Program:      {}", program_id);
    println!("  Miner:        {}", miner.pubkey());
    println!("  Miner ATA:    {}", miner_ata);
    println!("  Mint:         {}", pdas.mint);
    println!("  Interval:     {} ms", args.interval);
    println!("  Priority fee: {} microlamports/CU", args.priority_fee);
    println!("  CU limit:     {}", args.cu_limit);
    println!("═══════════════════════════════════════════════════════");

    // Check if ATA exists, create if not
    if client.get_account(&miner_ata).is_err() {
        println!("\n  Creating ATA for SEAM mint...");
        let create_ata_ix = create_associated_token_account_instruction(
            &miner.pubkey(),
            &miner.pubkey(),
            &pdas.mint,
        );
        let blockhash = client
            .get_latest_blockhash()
            .expect("Failed to get blockhash");
        let tx = Transaction::new_signed_with_payer(
            &[create_ata_ix],
            Some(&miner.pubkey()),
            &[&miner],
            blockhash,
        );
        match client.send_and_confirm_transaction(&tx) {
            Ok(sig) => println!("  ATA created: {}", sig),
            Err(e) => {
                eprintln!("  Failed to create ATA: {}", e);
                std::process::exit(1);
            }
        }
    } else {
        println!("\n  ATA exists.");
    }

    // ── Background blockhash refresher ───────────────────────────────────
    // Fetches a fresh blockhash every 2 seconds so the mining loop never
    // blocks on RPC. The mining loop reads the latest hash via RwLock.
    let blockhash = Arc::new(RwLock::new(
        client
            .get_latest_blockhash()
            .expect("Failed to get initial blockhash"),
    ));

    {
        let blockhash = Arc::clone(&blockhash);
        let client = Arc::clone(&client);
        std::thread::spawn(move || loop {
            std::thread::sleep(Duration::from_secs(2));
            if let Ok(new_hash) = client.get_latest_blockhash() {
                if let Ok(mut hash) = blockhash.write() {
                    *hash = new_hash;
                }
            }
        });
    }

    // ── Mining loop ──────────────────────────────────────────────────────
    let interval = Duration::from_millis(args.interval);

    let mut count = 0u64;
    let mut sent = 0u64;
    let mut rpc_errors = 0u64;

    println!("\n  Mining started (fire-and-forget). Press Ctrl+C to stop.\n");

    loop {
        let start = Instant::now();
        count += 1;

        if let Some(max_count) = args.count {
            if count > max_count {
                break;
            }
        }

        // Read latest blockhash (non-blocking)
        let current_blockhash: Hash = *blockhash.read().expect("Blockhash lock poisoned");

        // Build fresh instruction with entropy per iteration.
        // Program only reads instruction_data[0] (tag byte) — extra bytes
        // are ignored. Without entropy, same signer + same data + same
        // blockhash = same signature = leader deduplicates.
        let mut mine_data = vec![seam_cli::MINE_TAG];
        mine_data.extend_from_slice(&count.to_le_bytes());
        let mine_ix = solana_sdk::instruction::Instruction::new_with_bytes(
            program_id,
            &mine_data,
            vec![
                AccountMeta::new(miner.pubkey(), true),
                AccountMeta::new(miner_pda, false),
                AccountMeta::new(miner_ata, false),
                AccountMeta::new(pdas.mining_slot, false),
                AccountMeta::new(pdas.winner_queue, false),
                AccountMeta::new(pdas.global_stats, false),
                AccountMeta::new(pdas.burn_tracker, false),
                AccountMeta::new(pdas.mint, false),
                AccountMeta::new_readonly(pdas.mint_authority, false),
                AccountMeta::new_readonly(seam_cli::TOKEN_PROGRAM_ID, false),
                AccountMeta::new_readonly(seam_cli::SYSTEM_PROGRAM_ID, false),
                AccountMeta::new_readonly(seam_cli::SYSVAR_INSTRUCTIONS_ID, false),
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

        ixs.push(mine_ix);

        let tx = Transaction::new_signed_with_payer(
            &ixs,
            Some(&miner.pubkey()),
            &[&miner],
            current_blockhash,
        );

        // Fire-and-forget: skip preflight to avoid false rejections from
        // stale RPC state. The leader processes the tx directly.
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
}
