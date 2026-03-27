// ─────────────────────────────────────────────────────────────────────────────
// seam-expand — Expand MiningSlotPDA or WinnerQueuePDA buffers
// ─────────────────────────────────────────────────────────────────────────────
// Permissionless buffer expansion. Anyone can call, payer covers rent delta.
//
// Usage:
//   seam-expand --program <PROGRAM_ID> --target mining-slot [--times N]
//   seam-expand --program <PROGRAM_ID> --target winner-queue [--times N]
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

use seam_cli::{build_expand_buffer_instruction, build_expand_winner_queue_instruction, SeamPDAs};

#[derive(Parser)]
#[command(name = "seam-expand", about = "Expand SEAM protocol buffers")]
struct Args {
    /// SEAM program ID (default: mainnet)
    #[arg(long, default_value = seam_cli::DEFAULT_PROGRAM_ID)]
    program: String,

    /// Target account to expand: "mining-slot" or "winner-queue"
    #[arg(long)]
    target: String,

    /// Path to payer keypair (default: Solana CLI config)
    #[arg(long)]
    keypair: Option<String>,

    /// RPC URL (default: Solana CLI config)
    #[arg(long)]
    url: Option<String>,

    /// Number of expansion calls (default: 1)
    #[arg(long, default_value = "1")]
    times: u32,
}

fn main() {
    let args = Args::parse();

    let config =
        SolanaConfig::load(solana_cli_config::CONFIG_FILE.as_ref().unwrap()).unwrap_or_default();

    let rpc_url = args.url.unwrap_or(config.json_rpc_url);
    let keypair_path = args.keypair.unwrap_or(config.keypair_path);

    let program_id = Pubkey::from_str(&args.program).expect("Invalid program ID");

    let payer = read_keypair_file(&keypair_path)
        .expect(&format!("Failed to read keypair from {}", keypair_path));

    let client = RpcClient::new_with_commitment(rpc_url.clone(), CommitmentConfig::confirmed());

    let pdas = SeamPDAs::derive(&program_id);

    let (target_name, target_pda, build_ix): (&str, Pubkey, Box<dyn Fn() -> _>) =
        match args.target.as_str() {
            "mining-slot" => (
                "MiningSlotPDA",
                pdas.mining_slot,
                Box::new(|| build_expand_buffer_instruction(&program_id, &payer.pubkey(), &pdas)),
            ),
            "winner-queue" => (
                "WinnerQueuePDA",
                pdas.winner_queue,
                Box::new(|| {
                    build_expand_winner_queue_instruction(&program_id, &payer.pubkey(), &pdas)
                }),
            ),
            other => {
                eprintln!("ERROR: unknown target \"{}\". Use \"mining-slot\" or \"winner-queue\".", other);
                std::process::exit(1);
            }
        };

    // Show current state
    let account = client.get_account(&target_pda).expect("Failed to fetch account");
    let balance = client.get_balance(&payer.pubkey()).unwrap_or(0);

    println!("═══════════════════════════════════════════════════════");
    println!("  SEAM Buffer Expansion");
    println!("═══════════════════════════════════════════════════════");
    println!("  RPC:            {}", rpc_url);
    println!("  Program:        {}", program_id);
    println!("  Target:         {} ({})", target_name, target_pda);
    println!("  Current size:   {} bytes", account.data.len());
    println!("  Payer:          {}", payer.pubkey());
    println!("  Payer balance:  {:.4} SOL", balance as f64 / 1e9);
    println!("  Expansions:     {}", args.times);
    println!("═══════════════════════════════════════════════════════");

    for i in 1..=args.times {
        let ix = build_ix();
        let blockhash = client
            .get_latest_blockhash()
            .expect("Failed to get blockhash");

        let tx = Transaction::new_signed_with_payer(
            &[ix],
            Some(&payer.pubkey()),
            &[&payer],
            blockhash,
        );

        print!("  [{}/{}] Expanding... ", i, args.times);

        match client.send_and_confirm_transaction(&tx) {
            Ok(sig) => {
                let acc = client.get_account(&target_pda).expect("Failed to read account after expansion");
                println!("OK — {} bytes (sig: {})", acc.data.len(), sig);
            }
            Err(e) => {
                eprintln!("FAILED: {}", e);
                if i < args.times {
                    eprintln!("  Stopping (may have hit capacity ceiling).");
                }
                break;
            }
        }
    }

    // Show final state
    if let Ok(acc) = client.get_account(&target_pda) {
        let balance = client.get_balance(&payer.pubkey()).unwrap_or(0);
        println!("\n  Final size: {} bytes", acc.data.len());
        println!("  Payer balance: {:.4} SOL", balance as f64 / 1e9);
    }
}
