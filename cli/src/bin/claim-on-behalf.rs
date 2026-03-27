// ─────────────────────────────────────────────────────────────────────────────
// seam-claim-on-behalf — Claim SEAM rewards for another wallet (earn 5% bounty)
// ─────────────────────────────────────────────────────────────────────────────
// Claims one or more won slots on behalf of the winner. Caller earns 5% bounty,
// winner receives 95%. Idempotent — already-claimed slots are no-ops.
//
// Usage:
//   seam-claim-on-behalf --program <PROGRAM_ID> --winner <WINNER_PUBKEY> --slot <SLOT>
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

use seam_cli::{
    build_claim_on_behalf_instruction, create_associated_token_account_instruction,
    get_associated_token_address, SeamPDAs,
};

#[derive(Parser)]
#[command(
    name = "seam-claim-on-behalf",
    about = "Claim SEAM rewards on behalf of a winner (earn 5% bounty)"
)]
struct Args {
    /// SEAM program ID (default: mainnet)
    #[arg(long, default_value = seam_cli::DEFAULT_PROGRAM_ID)]
    program: String,

    /// Winner's wallet pubkey (who won the slot)
    #[arg(long)]
    winner: String,

    /// Slot number(s) to claim (can specify multiple)
    #[arg(long, required = true)]
    slot: Vec<u64>,

    /// Path to caller (bot) keypair (default: Solana CLI config)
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
    let winner = Pubkey::from_str(&args.winner).expect("Invalid winner pubkey");

    let caller = read_keypair_file(&keypair_path)
        .expect(&format!("Failed to read keypair from {}", keypair_path));

    let client = RpcClient::new_with_commitment(rpc_url.clone(), CommitmentConfig::confirmed());

    let pdas = SeamPDAs::derive(&program_id);
    let winner_ata = get_associated_token_address(&winner, &pdas.mint);
    let caller_ata = get_associated_token_address(&caller.pubkey(), &pdas.mint);

    println!("═══════════════════════════════════════════════════════");
    println!("  SEAM Claim On Behalf");
    println!("═══════════════════════════════════════════════════════");
    println!("  RPC:        {}", rpc_url);
    println!("  Program:    {}", program_id);
    println!("  Caller:     {} (earns 5% bounty)", caller.pubkey());
    println!("  Caller ATA: {}", caller_ata);
    println!("  Winner:     {} (receives 95%)", winner);
    println!("  Winner ATA: {}", winner_ata);
    println!("  Slots:      {:?}", args.slot);
    println!("═══════════════════════════════════════════════════════");

    // Ensure caller ATA exists
    if client.get_account(&caller_ata).is_err() {
        println!("\n  Creating caller ATA...");
        let create_ata_ix = create_associated_token_account_instruction(
            &caller.pubkey(),
            &caller.pubkey(),
            &pdas.mint,
        );
        let blockhash = client
            .get_latest_blockhash()
            .expect("Failed to get blockhash");
        let tx = Transaction::new_signed_with_payer(
            &[create_ata_ix],
            Some(&caller.pubkey()),
            &[&caller],
            blockhash,
        );
        match client.send_and_confirm_transaction(&tx) {
            Ok(sig) => println!("  Caller ATA created: {}", sig),
            Err(e) => {
                eprintln!("  Failed to create caller ATA: {}", e);
                std::process::exit(1);
            }
        }
    }

    // Ensure winner ATA exists (caller pays if needed)
    if client.get_account(&winner_ata).is_err() {
        println!("  Creating winner ATA...");
        let create_ata_ix = create_associated_token_account_instruction(
            &caller.pubkey(),
            &winner,
            &pdas.mint,
        );
        let blockhash = client
            .get_latest_blockhash()
            .expect("Failed to get blockhash");
        let tx = Transaction::new_signed_with_payer(
            &[create_ata_ix],
            Some(&caller.pubkey()),
            &[&caller],
            blockhash,
        );
        match client.send_and_confirm_transaction(&tx) {
            Ok(sig) => println!("  Winner ATA created: {}", sig),
            Err(e) => {
                eprintln!("  Failed to create winner ATA: {}", e);
                std::process::exit(1);
            }
        }
    }

    // Build and send claim_on_behalf
    let cu_ix = solana_compute_budget_interface::ComputeBudgetInstruction::set_compute_unit_limit(
        args.cu_limit,
    );
    let mut ixs = vec![cu_ix];
    ixs.extend(args.slot.iter().map(|&slot| {
        build_claim_on_behalf_instruction(
            &program_id,
            &caller.pubkey(),
            &winner,
            &winner_ata,
            &caller_ata,
            slot,
            &pdas,
        )
    }));

    let blockhash = client
        .get_latest_blockhash()
        .expect("Failed to get blockhash");
    let tx = Transaction::new_signed_with_payer(
        &ixs,
        Some(&caller.pubkey()),
        &[&caller],
        blockhash,
    );

    println!("\n  Claiming {} slot(s) on behalf of {}...", args.slot.len(), winner);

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
