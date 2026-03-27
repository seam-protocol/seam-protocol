// ─────────────────────────────────────────────────────────────────────────────
// seam-init — Initialize the SEAM Protocol
// ─────────────────────────────────────────────────────────────────────────────
// Deploys all PDAs, creates the mint, attaches Metaplex metadata, and logs
// the launch memo. Run once after program deployment.
//
// Usage:
//   seam-init --program <PROGRAM_ID> [--keypair <PATH>] [--url <RPC_URL>]
//
// Defaults to ~/.config/solana/id.json and the configured RPC URL.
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

use seam_cli::{build_init_instruction, build_init_winner_queue_instruction, SeamPDAs};

#[derive(Parser)]
#[command(name = "seam-init", about = "Initialize the SEAM Protocol")]
struct Args {
    /// SEAM program ID (default: mainnet)
    #[arg(long, default_value = seam_cli::DEFAULT_PROGRAM_ID)]
    program: String,

    /// Path to deployer keypair (default: Solana CLI config)
    #[arg(long)]
    keypair: Option<String>,

    /// RPC URL (default: Solana CLI config)
    #[arg(long)]
    url: Option<String>,

    /// Skip confirmation prompt
    #[arg(long, short = 'y')]
    yes: bool,
}

fn main() {
    let args = Args::parse();

    // Load Solana CLI config for defaults
    let config =
        SolanaConfig::load(solana_cli_config::CONFIG_FILE.as_ref().unwrap()).unwrap_or_default();

    let rpc_url = args.url.unwrap_or(config.json_rpc_url);
    let keypair_path = args.keypair.unwrap_or(config.keypair_path);

    let program_id = Pubkey::from_str(&args.program).expect("Invalid program ID");

    let payer = read_keypair_file(&keypair_path)
        .expect(&format!("Failed to read keypair from {}", keypair_path));

    let client = RpcClient::new_with_commitment(rpc_url.clone(), CommitmentConfig::confirmed());

    // Derive all PDAs
    let pdas = SeamPDAs::derive(&program_id);

    println!("═══════════════════════════════════════════════════════");
    println!("  SEAM Protocol — Initialization");
    println!("═══════════════════════════════════════════════════════");
    println!("  RPC:             {}", rpc_url);
    println!("  Program:         {}", program_id);
    println!("  Deployer:        {}", payer.pubkey());
    println!("  Mint PDA:        {}", pdas.mint);
    println!("  Mint Authority:  {}", pdas.mint_authority);
    println!("  GlobalStats:     {}", pdas.global_stats);
    println!("  MiningSlot:      {}", pdas.mining_slot);
    println!("  WinnerQueue:     {}", pdas.winner_queue);
    println!("  BurnTracker:     {}", pdas.burn_tracker);
    println!("  Genesis:         {}", pdas.genesis);
    println!("  Metadata:        {}", pdas.metadata);
    println!("═══════════════════════════════════════════════════════");

    // Check if already initialized
    if let Ok(Some(account)) = client
        .get_account_with_commitment(&pdas.global_stats, CommitmentConfig::confirmed())
        .map(|r| r.value)
    {
        if account.owner == program_id {
            eprintln!("ERROR: Protocol already initialized (GlobalStatsPDA exists)");
            std::process::exit(1);
        }
    }

    // Check deployer balance
    let balance = client.get_balance(&payer.pubkey()).unwrap_or(0);
    let required_sol = 500_000_000u64; // ~0.5 SOL minimum for all account creation
    println!("\n  Deployer balance: {} SOL", balance as f64 / 1e9);
    if balance < required_sol {
        eprintln!(
            "ERROR: Need at least ~0.5 SOL for initialization. Have {:.4} SOL",
            balance as f64 / 1e9
        );
        std::process::exit(1);
    }

    if !args.yes {
        println!("\n  Press Enter to initialize, or Ctrl+C to cancel...");
        let mut input = String::new();
        std::io::stdin().read_line(&mut input).expect("Failed to read stdin");
    }

    // ── TX 1: init() — mint + metadata + small accounts + MiningSlotPDA ──
    let init_ix = build_init_instruction(&program_id, &payer.pubkey(), &pdas);
    let cu_ix = solana_compute_budget_interface::ComputeBudgetInstruction::set_compute_unit_limit(
        1_400_000,
    );

    let blockhash = client
        .get_latest_blockhash()
        .expect("Failed to get blockhash");

    let tx1 = Transaction::new_signed_with_payer(
        &[cu_ix, init_ix],
        Some(&payer.pubkey()),
        &[&payer],
        blockhash,
    );

    println!("\n  [1/2] Sending init() transaction...");

    match client.send_and_confirm_transaction(&tx1) {
        Ok(sig) => println!("  OK: {}", sig),
        Err(e) => {
            eprintln!("\n  FAILED: {}", e);
            std::process::exit(1);
        }
    }

    // ── TX 2: init_winner_queue() — WinnerQueuePDA ──────────────────────
    // Separate transaction due to 10KB CPI CreateAccount limit.
    let wq_ix = build_init_winner_queue_instruction(&program_id, &payer.pubkey(), &pdas);

    let blockhash2 = client
        .get_latest_blockhash()
        .expect("Failed to get blockhash");

    let tx2 = Transaction::new_signed_with_payer(
        &[wq_ix],
        Some(&payer.pubkey()),
        &[&payer],
        blockhash2,
    );

    println!("  [2/2] Sending init_winner_queue() transaction...");

    match client.send_and_confirm_transaction(&tx2) {
        Ok(sig) => {
            println!("  OK: {}", sig);
            println!("\n  SUCCESS! Protocol initialized.");
            println!("  Mint: {}", pdas.mint);
        }
        Err(e) => {
            eprintln!("\n  FAILED: {}", e);
            std::process::exit(1);
        }
    }
}
