// ─────────────────────────────────────────────────────────────────────────────
// seam-sweep — Sweep excess lamports from the SEAM mint
// ─────────────────────────────────────────────────────────────────────────────
// Permissionless — anyone can call. Recovers excess SOL accidentally sent to
// the mint account. The caller's wallet receives the excess lamports.
//
// Usage:
//   seam-sweep [--keypair <PATH>] [--url <RPC_URL>]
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

use seam_cli::{build_sweep_mint_lamports_instruction, SeamPDAs};

#[derive(Parser)]
#[command(name = "seam-sweep", about = "Sweep excess SOL from the SEAM mint")]
struct Args {
    /// SEAM program ID (default: mainnet)
    #[arg(long, default_value = seam_cli::DEFAULT_PROGRAM_ID)]
    program: String,

    /// Path to caller keypair (default: Solana CLI config)
    #[arg(long)]
    keypair: Option<String>,

    /// RPC URL (default: Solana CLI config)
    #[arg(long)]
    url: Option<String>,
}

fn main() {
    let args = Args::parse();

    let config =
        SolanaConfig::load(solana_cli_config::CONFIG_FILE.as_ref().unwrap()).unwrap_or_default();

    let rpc_url = args.url.unwrap_or(config.json_rpc_url);
    let keypair_path = args.keypair.unwrap_or(config.keypair_path);

    let program_id = Pubkey::from_str(&args.program).expect("Invalid program ID");
    let caller = read_keypair_file(&keypair_path)
        .expect(&format!("Failed to read keypair from {}", keypair_path));

    let client = RpcClient::new_with_commitment(rpc_url.clone(), CommitmentConfig::confirmed());
    let pdas = SeamPDAs::derive(&program_id);

    // Check mint balance
    let mint_balance = client
        .get_balance(&pdas.mint)
        .expect("Failed to get mint balance");
    let caller_balance = client
        .get_balance(&caller.pubkey())
        .expect("Failed to get caller balance");

    println!("═══════════════════════════════════════════════════════");
    println!("  SEAM Sweep — Excess SOL Recovery");
    println!("═══════════════════════════════════════════════════════");
    println!("  RPC:            {}", rpc_url);
    println!("  Program:        {}", program_id);
    println!("  Mint:           {}", pdas.mint);
    println!("  Mint balance:   {:.6} SOL", mint_balance as f64 / 1e9);
    println!("  Caller:         {}", caller.pubkey());
    println!("  Caller balance: {:.6} SOL", caller_balance as f64 / 1e9);
    println!("═══════════════════════════════════════════════════════");

    // Destination = caller's wallet
    let ix = build_sweep_mint_lamports_instruction(
        &program_id,
        &caller.pubkey(),
        &caller.pubkey(), // destination = caller
        &pdas,
    );

    let blockhash = client
        .get_latest_blockhash()
        .expect("Failed to get blockhash");
    let tx = Transaction::new_signed_with_payer(
        &[ix],
        Some(&caller.pubkey()),
        &[&caller],
        blockhash,
    );

    println!("\n  Sweeping excess lamports...");

    match client.send_and_confirm_transaction(&tx) {
        Ok(sig) => {
            let new_mint_balance = client.get_balance(&pdas.mint).unwrap_or(0);
            let new_caller_balance = client.get_balance(&caller.pubkey()).unwrap_or(0);
            let recovered = new_caller_balance.saturating_sub(caller_balance);
            println!("  OK: {}", sig);
            println!("  Recovered: {:.6} SOL", recovered as f64 / 1e9);
            println!("  Mint balance: {:.6} SOL", new_mint_balance as f64 / 1e9);
        }
        Err(e) => {
            eprintln!("  FAILED: {}", e);
            eprintln!("  (This is expected if the mint has no excess lamports)");
        }
    }
}
