// ─────────────────────────────────────────────────────────────────────────────
// seam-claim — Claim SEAM mining rewards
// ─────────────────────────────────────────────────────────────────────────────
// Claims one or more won slots. Idempotent — already-claimed slots are no-ops.
//
// Usage:
//   seam-claim --program <PROGRAM_ID> --slot <SLOT> [--slot <SLOT>...]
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

use seam_cli::{build_claim_instruction, get_associated_token_address, SeamPDAs};

#[derive(Parser)]
#[command(name = "seam-claim", about = "Claim SEAM mining rewards")]
struct Args {
    /// SEAM program ID (default: mainnet)
    #[arg(long, default_value = seam_cli::DEFAULT_PROGRAM_ID)]
    program: String,

    /// Slot number(s) to claim (can specify multiple: --slot 100 --slot 200)
    #[arg(long, required = true)]
    slot: Vec<u64>,

    /// Path to winner keypair (default: Solana CLI config)
    #[arg(long)]
    keypair: Option<String>,

    /// RPC URL (default: Solana CLI config)
    #[arg(long)]
    url: Option<String>,

    /// Compute unit limit per transaction (default: 15000, safe for non-P-Token mainnet)
    #[arg(long, default_value = "15000")]
    cu_limit: u32,
}

fn main() {
    let args = Args::parse();

    let config =
        SolanaConfig::load(solana_cli_config::CONFIG_FILE.as_ref().unwrap()).unwrap_or_default();

    let rpc_url = args.url.unwrap_or(config.json_rpc_url);
    let keypair_path = args.keypair.unwrap_or(config.keypair_path);

    let program_id = Pubkey::from_str(&args.program).expect("Invalid program ID");

    let winner = read_keypair_file(&keypair_path)
        .expect(&format!("Failed to read keypair from {}", keypair_path));

    let client = RpcClient::new_with_commitment(rpc_url.clone(), CommitmentConfig::confirmed());

    let pdas = SeamPDAs::derive(&program_id);
    let winner_ata = get_associated_token_address(&winner.pubkey(), &pdas.mint);

    println!("═══════════════════════════════════════════════════════");
    println!("  SEAM Claim");
    println!("═══════════════════════════════════════════════════════");
    println!("  RPC:       {}", rpc_url);
    println!("  Program:   {}", program_id);
    println!("  Winner:    {}", winner.pubkey());
    println!("  ATA:       {}", winner_ata);
    println!("  Slots:     {:?}", args.slot);
    println!("═══════════════════════════════════════════════════════");

    if args.slot.len() == 1 {
        // Single claim
        let slot = args.slot[0];
        let cu_ix = solana_compute_budget_interface::ComputeBudgetInstruction::set_compute_unit_limit(
            args.cu_limit,
        );
        let ix = build_claim_instruction(&program_id, &winner.pubkey(), &winner_ata, slot, &pdas);

        let blockhash = client
            .get_latest_blockhash()
            .expect("Failed to get blockhash");
        let tx = Transaction::new_signed_with_payer(
            &[cu_ix, ix],
            Some(&winner.pubkey()),
            &[&winner],
            blockhash,
        );

        match client.send_and_confirm_transaction(&tx) {
            Ok(sig) => println!("\n  Slot {} claimed: {}", slot, sig),
            Err(e) => eprintln!("\n  Slot {} failed: {}", slot, e),
        }
    } else {
        // Batch claims — all in one transaction (idempotent, safe to batch)
        let cu_ix = solana_compute_budget_interface::ComputeBudgetInstruction::set_compute_unit_limit(
            args.cu_limit,
        );
        let mut ixs = vec![cu_ix];
        ixs.extend(args.slot.iter().map(|&slot| {
            build_claim_instruction(&program_id, &winner.pubkey(), &winner_ata, slot, &pdas)
        }));

        let blockhash = client
            .get_latest_blockhash()
            .expect("Failed to get blockhash");
        let tx = Transaction::new_signed_with_payer(
            &ixs,
            Some(&winner.pubkey()),
            &[&winner],
            blockhash,
        );

        println!("\n  Sending batch claim for {} slots...", args.slot.len());

        match client.send_and_confirm_transaction(&tx) {
            Ok(sig) => {
                println!("  OK: {}", sig);
                for slot in &args.slot {
                    println!("    Slot {} — claimed (or already claimed)", slot);
                }
            }
            Err(e) => eprintln!("  FAILED: {}", e),
        }
    }
}
