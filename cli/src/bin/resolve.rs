// ─────────────────────────────────────────────────────────────────────────────
// seam-resolve — Standalone slot resolution
// ─────────────────────────────────────────────────────────────────────────────
// Resolves the pending slot without mining. Earns 30% resolver reward.
// Leaves MiningSlotPDA in IDLE state (entry_count=0) — required for
// expand_buffer().
//
// Usage:
//   seam-resolve --program <PROGRAM_ID> [--keypair <PATH>] [--url <RPC_URL>]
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
    build_resolve_instruction, create_associated_token_account_instruction,
    get_associated_token_address, SeamPDAs,
};

#[derive(Parser)]
#[command(name = "seam-resolve", about = "Resolve pending SEAM slot (earn 30% reward)")]
struct Args {
    /// SEAM program ID (default: mainnet)
    #[arg(long, default_value = seam_cli::DEFAULT_PROGRAM_ID)]
    program: String,

    /// Path to resolver keypair (default: Solana CLI config)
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
    let resolver = read_keypair_file(&keypair_path)
        .expect(&format!("Failed to read keypair from {}", keypair_path));

    let client = RpcClient::new_with_commitment(rpc_url.clone(), CommitmentConfig::confirmed());
    let pdas = SeamPDAs::derive(&program_id);
    let resolver_ata = get_associated_token_address(&resolver.pubkey(), &pdas.mint);

    println!("═══════════════════════════════════════════════════════");
    println!("  SEAM Resolve");
    println!("═══════════════════════════════════════════════════════");
    println!("  RPC:       {}", rpc_url);
    println!("  Program:   {}", program_id);
    println!("  Resolver:  {}", resolver.pubkey());
    println!("  ATA:       {}", resolver_ata);
    println!("═══════════════════════════════════════════════════════");

    // Ensure ATA exists
    if client.get_account(&resolver_ata).is_err() {
        println!("\n  Creating ATA...");
        let create_ata_ix = create_associated_token_account_instruction(
            &resolver.pubkey(),
            &resolver.pubkey(),
            &pdas.mint,
        );
        let blockhash = client.get_latest_blockhash().expect("Failed to get blockhash");
        let tx = Transaction::new_signed_with_payer(
            &[create_ata_ix],
            Some(&resolver.pubkey()),
            &[&resolver],
            blockhash,
        );
        match client.send_and_confirm_transaction(&tx) {
            Ok(sig) => println!("  ATA created: {}", sig),
            Err(e) => {
                eprintln!("  Failed to create ATA: {}", e);
                std::process::exit(1);
            }
        }
    }

    // Send resolve
    let cu_ix = solana_compute_budget_interface::ComputeBudgetInstruction::set_compute_unit_limit(
        args.cu_limit,
    );
    let ix = build_resolve_instruction(&program_id, &resolver.pubkey(), &resolver_ata, &pdas);
    let blockhash = client.get_latest_blockhash().expect("Failed to get blockhash");
    let tx = Transaction::new_signed_with_payer(
        &[cu_ix, ix],
        Some(&resolver.pubkey()),
        &[&resolver],
        blockhash,
    );

    match client.send_and_confirm_transaction(&tx) {
        Ok(sig) => println!("\n  Resolved: {}", sig),
        Err(e) => eprintln!("\n  Failed: {}", e),
    }
}
