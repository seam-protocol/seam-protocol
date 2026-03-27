// ─────────────────────────────────────────────────────────────────────────────
// seam-claim-bot — Automated claim_on_behalf bot (earns 5% bounty)
// ─────────────────────────────────────────────────────────────────────────────
// Polls the WinnerQueuePDA for unclaimed records and claims them in batches.
// Each successful claim earns 5% of the winner's reward as bounty.
//
// Usage:
//   seam-claim-bot [--interval <MS>] [--batch-size <N>] [--priority-fee <MICROLAMPORTS>]
//
// The bot creates winner ATAs as needed (payer covers the ~0.002 SOL rent).
// ─────────────────────────────────────────────────────────────────────────────

use clap::Parser;
use solana_cli_config::Config as SolanaConfig;
use solana_commitment_config::CommitmentConfig;
use solana_rpc_client::rpc_client::RpcClient;
use solana_sdk::{
    pubkey::Pubkey,
    signature::{read_keypair_file, Signer},
    transaction::Transaction,
};
use std::str::FromStr;
use std::time::{Duration, Instant};

use seam_cli::{
    build_claim_on_behalf_instruction, create_associated_token_account_instruction,
    get_associated_token_address, SeamPDAs, WINNER_QUEUE_DISC,
    WINNER_QUEUE_HEADER_SIZE, WINNER_RECORD_SIZE,
};

#[derive(Parser)]
#[command(
    name = "seam-claim-bot",
    about = "Claim bot — earns 5% bounty on unclaimed SEAM rewards"
)]
struct Args {
    /// SEAM program ID (default: mainnet)
    #[arg(long, default_value = seam_cli::DEFAULT_PROGRAM_ID)]
    program: String,

    /// Path to bot keypair (default: Solana CLI config)
    #[arg(long)]
    keypair: Option<String>,

    /// RPC URL (default: Solana CLI config)
    #[arg(long)]
    url: Option<String>,

    /// Poll interval in milliseconds (default: 5000 = 5 seconds)
    #[arg(long, default_value = "5000")]
    interval: u64,

    /// Max claims per transaction (default: 5, limited by tx size)
    #[arg(long, default_value = "5")]
    batch_size: usize,

    /// Priority fee in microlamports per CU (default: 0)
    #[arg(long, default_value = "0")]
    priority_fee: u64,

    /// Compute unit limit per transaction (default: 80000)
    #[arg(long, default_value = "80000")]
    cu_limit: u32,
}

/// Parsed unclaimed winner record from the ring buffer.
struct UnclaimedRecord {
    slot: u64,
    winner: Pubkey,
    amount: u64,
    _ring_pos: u32,
}

fn main() {
    let args = Args::parse();

    let config =
        SolanaConfig::load(solana_cli_config::CONFIG_FILE.as_ref().unwrap()).unwrap_or_default();

    let rpc_url = args.url.unwrap_or(config.json_rpc_url);
    let keypair_path = args.keypair.unwrap_or(config.keypair_path);

    let program_id = Pubkey::from_str(&args.program).expect("Invalid program ID");

    let bot = read_keypair_file(&keypair_path)
        .expect(&format!("Failed to read keypair from {}", keypair_path));

    let client = RpcClient::new_with_commitment(rpc_url.clone(), CommitmentConfig::confirmed());

    let pdas = SeamPDAs::derive(&program_id);
    let bot_ata = get_associated_token_address(&bot.pubkey(), &pdas.mint);

    println!("═══════════════════════════════════════════════════════");
    println!("  SEAM Claim Bot (5% bounty)");
    println!("═══════════════════════════════════════════════════════");
    println!("  RPC:          {}", rpc_url);
    println!("  Program:      {}", program_id);
    println!("  Bot wallet:   {}", bot.pubkey());
    println!("  Bot ATA:      {}", bot_ata);
    println!("  Poll interval: {} ms", args.interval);
    println!("  Batch size:   {}", args.batch_size);
    println!("  CU limit:     {}", args.cu_limit);
    println!("═══════════════════════════════════════════════════════");

    // Ensure bot ATA exists
    if client.get_account(&bot_ata).is_err() {
        println!("\n  Creating bot ATA...");
        let create_ata_ix = create_associated_token_account_instruction(
            &bot.pubkey(),
            &bot.pubkey(),
            &pdas.mint,
        );
        let blockhash = client
            .get_latest_blockhash()
            .expect("Failed to get blockhash");
        let tx = Transaction::new_signed_with_payer(
            &[create_ata_ix],
            Some(&bot.pubkey()),
            &[&bot],
            blockhash,
        );
        match client.send_and_confirm_transaction(&tx) {
            Ok(sig) => println!("  Bot ATA created: {}", sig),
            Err(e) => {
                eprintln!("  Failed to create bot ATA: {}", e);
                std::process::exit(1);
            }
        }
    } else {
        println!("\n  Bot ATA exists.");
    }

    let interval = Duration::from_millis(args.interval);
    let mut total_claimed = 0u64;
    let mut total_bounty = 0u64;
    let mut cycles = 0u64;

    println!("  Scanning for unclaimed rewards...\n");

    loop {
        let start = Instant::now();
        cycles += 1;

        // Fetch WinnerQueuePDA
        let wq_account = match client.get_account(&pdas.winner_queue) {
            Ok(acc) => acc,
            Err(e) => {
                eprintln!("  [{}] Failed to fetch WinnerQueue: {}", cycles, e);
                std::thread::sleep(interval);
                continue;
            }
        };

        let data = &wq_account.data;
        if data.len() < WINNER_QUEUE_HEADER_SIZE || data[0] != WINNER_QUEUE_DISC {
            eprintln!("  [{}] Invalid WinnerQueue data", cycles);
            std::thread::sleep(interval);
            continue;
        }

        let capacity =
            u32::from_le_bytes([data[12], data[13], data[14], data[15]]);

        // Scan for unclaimed records
        let mut unclaimed: Vec<UnclaimedRecord> = Vec::new();

        for pos in 0..capacity {
            let offset = WINNER_QUEUE_HEADER_SIZE + (pos as usize * WINNER_RECORD_SIZE);
            if offset + WINNER_RECORD_SIZE > data.len() {
                break;
            }

            let slot = u64::from_le_bytes(
                data[offset..offset + 8].try_into().unwrap(),
            );
            if slot == 0 {
                continue; // empty slot
            }

            let claimed = data[offset + 48];
            if claimed != 0 {
                continue; // already claimed
            }

            let amount = u64::from_le_bytes(
                data[offset + 40..offset + 48].try_into().unwrap(),
            );
            if amount == 0 {
                continue; // zero reward
            }

            let winner = Pubkey::new_from_array(
                data[offset + 8..offset + 40].try_into().unwrap(),
            );

            unclaimed.push(UnclaimedRecord {
                slot,
                winner,
                amount,
                _ring_pos: pos,
            });
        }

        if unclaimed.is_empty() {
            if cycles % 10 == 1 {
                println!(
                    "  [{}] No unclaimed records (total claimed: {}, bounty: {:.6} SEAM)",
                    cycles, total_claimed, total_bounty as f64 / 1e6
                );
            }
            std::thread::sleep(interval);
            continue;
        }

        println!(
            "  [{}] Found {} unclaimed records",
            cycles,
            unclaimed.len()
        );

        // Process in batches
        for batch in unclaimed.chunks(args.batch_size) {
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

            // Build claim instructions (skip winners without ATAs)
            let mut valid_claims = 0;
            for record in batch {
                let winner_ata = get_associated_token_address(&record.winner, &pdas.mint);

                // Skip if winner ATA doesn't exist — winner must create their own.
                // Most miners already have ATAs (created by seam-mine at startup).
                if client.get_account(&winner_ata).is_err() {
                    continue;
                }

                ixs.push(build_claim_on_behalf_instruction(
                    &program_id,
                    &bot.pubkey(),
                    &record.winner,
                    &winner_ata,
                    &bot_ata,
                    record.slot,
                    &pdas,
                ));
                valid_claims += 1;
            }

            if valid_claims == 0 {
                continue;
            }

            let blockhash = match client.get_latest_blockhash() {
                Ok(bh) => bh,
                Err(e) => {
                    eprintln!("    Blockhash error: {}", e);
                    continue;
                }
            };

            let tx = Transaction::new_signed_with_payer(
                &ixs,
                Some(&bot.pubkey()),
                &[&bot],
                blockhash,
            );

            match client.send_and_confirm_transaction(&tx) {
                Ok(sig) => {
                    let batch_bounty: u64 = batch
                        .iter()
                        .map(|r| r.amount * 5 / 100)
                        .sum();
                    total_claimed += valid_claims as u64;
                    total_bounty += batch_bounty;
                    println!(
                        "    Claimed {} slots — bounty: {:.6} SEAM (sig: {})",
                        valid_claims,
                        batch_bounty as f64 / 1e6,
                        sig
                    );
                }
                Err(e) => {
                    eprintln!("    Batch failed: {}", e);
                }
            }
        }

        let elapsed = start.elapsed();
        if elapsed < interval {
            std::thread::sleep(interval - elapsed);
        }
    }
}
