// ─────────────────────────────────────────────────────────────────────────────
// seam-status — Display SEAM Protocol on-chain state
// ─────────────────────────────────────────────────────────────────────────────
// Fetches all PDAs and displays their fields in a readable format.
//
// Usage:
//   seam-status --program <PROGRAM_ID> [--url <RPC_URL>] [--miner <PUBKEY>]
// ─────────────────────────────────────────────────────────────────────────────

use clap::Parser;
use solana_cli_config::Config as SolanaConfig;
use solana_commitment_config::CommitmentConfig;
use solana_rpc_client::rpc_client::RpcClient;
use solana_sdk::pubkey::Pubkey;
use std::str::FromStr;

use seam_common::*;
use seam_cli::SeamPDAs;

#[derive(Parser)]
#[command(name = "seam-status", about = "Display SEAM Protocol on-chain state")]
struct Args {
    /// SEAM program ID (default: mainnet)
    #[arg(long, default_value = seam_cli::DEFAULT_PROGRAM_ID)]
    program: String,

    /// RPC URL (default: Solana CLI config)
    #[arg(long)]
    url: Option<String>,

    /// Miner pubkey to look up (optional)
    #[arg(long)]
    miner: Option<String>,
}

fn read_u8_at(data: &[u8], offset: usize) -> u8 {
    data[offset]
}

fn read_u32_at(data: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([data[offset], data[offset+1], data[offset+2], data[offset+3]])
}

fn read_u64_at(data: &[u8], offset: usize) -> u64 {
    u64::from_le_bytes(data[offset..offset+8].try_into().unwrap())
}

fn read_i64_at(data: &[u8], offset: usize) -> i64 {
    i64::from_le_bytes(data[offset..offset+8].try_into().unwrap())
}

fn read_pubkey_at(data: &[u8], offset: usize) -> Pubkey {
    Pubkey::new_from_array(data[offset..offset+32].try_into().unwrap())
}

fn format_seam(raw: u64) -> String {
    let whole = raw / 1_000_000;
    let frac = raw % 1_000_000;
    if frac == 0 {
        format!("{} SEAM", whole)
    } else {
        format!("{}.{:06} SEAM", whole, frac)
    }
}

fn main() {
    let args = Args::parse();

    let config =
        SolanaConfig::load(solana_cli_config::CONFIG_FILE.as_ref().unwrap()).unwrap_or_default();

    let rpc_url = args.url.unwrap_or(config.json_rpc_url);
    let program_id = Pubkey::from_str(&args.program).expect("Invalid program ID");

    let client = RpcClient::new_with_commitment(rpc_url.clone(), CommitmentConfig::confirmed());
    let pdas = SeamPDAs::derive(&program_id);

    println!("═══════════════════════════════════════════════════════════════════");
    println!("  SEAM Protocol Status");
    println!("═══════════════════════════════════════════════════════════════════");
    println!("  RPC:     {}", rpc_url);
    println!("  Program: {}", program_id);
    println!("  Mint:    {}", pdas.mint);

    // ── GlobalStatsPDA ───────────────────────────────────────────────────
    println!("\n─── GlobalStatsPDA ({}) ───", pdas.global_stats);
    match client.get_account(&pdas.global_stats) {
        Ok(acc) if acc.data.len() >= GLOBAL_STATS_SIZE => {
            let d = &acc.data;
            let era = read_u8_at(d, 1);
            let mint_auth_bump = read_u8_at(d, 2);
            let total_minted = read_u64_at(d, 8);
            let last_resolved = read_u64_at(d, 16);
            let era_start = read_u64_at(d, 24);
            let reward = read_u64_at(d, 32);
            let genesis_slot = read_u64_at(d, 40);

            println!("  Current era:        {}", era);
            println!("  Current reward:     {}", format_seam(reward));
            println!("  Total minted:       {}", format_seam(total_minted));
            println!("  Last resolved slot: {}", last_resolved);
            println!("  Era start slot:     {}", era_start);
            println!("  Genesis slot:       {}", genesis_slot);
            println!("  Mint auth bump:     {}", mint_auth_bump);
            println!("  Rent:               {:.4} SOL", acc.lamports as f64 / 1e9);
        }
        Ok(_) => println!("  (invalid data size)"),
        Err(_) => println!("  (not initialized)"),
    }

    // ── MiningSlotPDA ────────────────────────────────────────────────────
    println!("\n─── MiningSlotPDA ({}) ───", pdas.mining_slot);
    match client.get_account(&pdas.mining_slot) {
        Ok(acc) if acc.data.len() >= MINING_SLOT_HEADER_SIZE => {
            let d = &acc.data;
            let is_resolving = read_u8_at(d, 1);
            let slot_number = read_u64_at(d, 8);
            let entry_count = read_u32_at(d, 16);
            let max_entries = read_u32_at(d, 20);
            let capacity_pct = if max_entries > 0 {
                entry_count as f64 / max_entries as f64 * 100.0
            } else {
                0.0
            };

            println!("  Slot number:        {}", slot_number);
            println!("  Entry count:        {} / {} ({:.1}%)", entry_count, max_entries, capacity_pct);
            println!("  Max entries:        {}", max_entries);
            println!("  Is resolving:       {}", if is_resolving != 0 { "YES" } else { "no" });
            println!("  Data size:          {} bytes", acc.data.len());
            println!("  Expandable to:      {} entries (10 MiB)", ABSOLUTE_MAX_ENTRIES);
            println!("  Rent:               {:.4} SOL", acc.lamports as f64 / 1e9);

            // Show last few entries if any
            if entry_count > 0 {
                let show = entry_count.min(5);
                println!("  Recent entries:");
                for i in (entry_count - show)..entry_count {
                    let offset = MINING_SLOT_HEADER_SIZE + (i as usize * ENTRY_SIZE);
                    if offset + 32 <= acc.data.len() {
                        let pk = read_pubkey_at(d, offset);
                        println!("    [{}] {}", i, pk);
                    }
                }
            }
        }
        Ok(_) => println!("  (invalid data size)"),
        Err(_) => println!("  (not initialized)"),
    }

    // ── WinnerQueuePDA ───────────────────────────────────────────────────
    println!("\n─── WinnerQueuePDA ({}) ───", pdas.winner_queue);
    match client.get_account(&pdas.winner_queue) {
        Ok(acc) if acc.data.len() >= WINNER_QUEUE_HEADER_SIZE => {
            let d = &acc.data;
            let head = read_u32_at(d, 8);
            let capacity = read_u32_at(d, 12);
            let total_wins = read_u64_at(d, 16);
            let claim_window_secs = capacity as f64 * 0.4;

            println!("  Capacity:           {} records", capacity);
            println!("  Max capacity:       {} records", WINNER_QUEUE_MAX_CAPACITY);
            println!("  Claim window:       {:.0} seconds ({:.1} min)", claim_window_secs, claim_window_secs / 60.0);
            println!("  Total wins:         {}", total_wins);
            println!("  Head (analytics):   {}", head);
            println!("  Data size:          {} bytes", acc.data.len());
            println!("  Rent:               {:.4} SOL", acc.lamports as f64 / 1e9);

            // Scan ALL records for non-empty entries
            let mut unclaimed_count = 0u32;
            let mut claimed_count = 0u32;
            let mut all_records: Vec<(u64, Pubkey, u64, bool, u32)> = Vec::new(); // (slot, pk, amount, claimed, position)

            for pos in 0..capacity {
                let offset = WINNER_QUEUE_HEADER_SIZE + (pos as usize * WINNER_RECORD_SIZE);
                if offset + WINNER_RECORD_SIZE > acc.data.len() {
                    break;
                }
                let slot = read_u64_at(d, offset);
                if slot == 0 {
                    continue; // empty slot
                }
                let pk = read_pubkey_at(d, offset + 8);
                let amount = read_u64_at(d, offset + 40);
                let claimed = read_u8_at(d, offset + 48) != 0;
                if claimed {
                    claimed_count += 1;
                } else {
                    unclaimed_count += 1;
                }
                all_records.push((slot, pk, amount, claimed, pos));
            }

            println!("  Records:            {} claimed, {} UNCLAIMED", claimed_count, unclaimed_count);

            // Show unclaimed first (most useful)
            if unclaimed_count > 0 {
                println!("  UNCLAIMED records:");
                for (slot, _pk, _amount, _, _pos) in &all_records {
                    if all_records.iter().find(|(s, _, _, c, _)| s == slot && !c).is_some() {
                        // Only show unclaimed
                    }
                }
                for (slot, pk, amount, claimed, pos) in &all_records {
                    if !claimed {
                        println!("    [pos {}] slot {} → {} | {} | UNCLAIMED",
                            pos, slot, pk, format_seam(*amount));
                    }
                }
            }

            // Show last few claimed
            let mut claimed_records: Vec<_> = all_records.iter().filter(|(_, _, _, c, _)| *c).collect();
            claimed_records.sort_by(|a, b| b.0.cmp(&a.0)); // newest first
            let show_claimed = claimed_records.len().min(5);
            if show_claimed > 0 {
                println!("  Recent claimed (last {}):", show_claimed);
                for (slot, pk, amount, _, pos) in &claimed_records[..show_claimed] {
                    println!("    [pos {}] slot {} → {} | {} | claimed",
                        pos, slot, pk, format_seam(*amount));
                }
            }
        }
        Ok(_) => println!("  (invalid data size)"),
        Err(_) => println!("  (not initialized)"),
    }

    // ── BurnTrackerPDA ───────────────────────────────────────────────────
    println!("\n─── BurnTrackerPDA ({}) ───", pdas.burn_tracker);
    match client.get_account(&pdas.burn_tracker) {
        Ok(acc) if acc.data.len() >= BURN_TRACKER_SIZE => {
            let total_burned = read_u64_at(&acc.data, 8);
            println!("  Total burned:       {}", format_seam(total_burned));
            println!("  Rent:               {:.4} SOL", acc.lamports as f64 / 1e9);
        }
        Ok(_) => println!("  (invalid data size)"),
        Err(_) => println!("  (not initialized)"),
    }

    // ── GenesisPDA ───────────────────────────────────────────────────────
    println!("\n─── GenesisPDA ({}) ───", pdas.genesis);
    match client.get_account(&pdas.genesis) {
        Ok(acc) if acc.data.len() >= GENESIS_SIZE => {
            let d = &acc.data;
            let slot = read_u64_at(d, 8);
            let timestamp = read_i64_at(d, 16);
            let msg_bytes = &d[24..24+GENESIS_MESSAGE_CAPACITY];
            // Trim null padding
            let msg_end = msg_bytes.iter().position(|&b| b == 0).unwrap_or(GENESIS_MESSAGE_CAPACITY);
            let msg = String::from_utf8_lossy(&msg_bytes[..msg_end]);

            println!("  Genesis slot:       {}", slot);
            println!("  Timestamp:          {} (unix)", timestamp);
            println!("  Message:            \"{}\"", msg);
        }
        Ok(_) => println!("  (invalid data size)"),
        Err(_) => println!("  (not initialized)"),
    }

    // ── Miner lookup (optional) ──────────────────────────────────────────
    if let Some(miner_str) = &args.miner {
        let miner_pubkey = Pubkey::from_str(miner_str).expect("Invalid miner pubkey");
        let (miner_pda, _) = Pubkey::find_program_address(
            &[MINER_SEED, miner_pubkey.as_ref()],
            &program_id,
        );

        println!("\n─── MinerAccountPDA ({}) ───", miner_pda);
        println!("  Wallet: {}", miner_pubkey);
        match client.get_account(&miner_pda) {
            Ok(acc) if acc.data.len() >= MINER_ACCOUNT_SIZE => {
                let d = &acc.data;
                let bump = read_u8_at(d, 1);
                let owner = read_pubkey_at(d, 8);
                let total_earned = read_u64_at(d, 40);
                let total_claimed = read_u64_at(d, 48);
                let last_win_slot = read_u64_at(d, 56);
                let wins = read_u32_at(d, 64);

                println!("  Owner:              {}", owner);
                println!("  Bump:               {}", bump);
                println!("  Total earned:       {}", format_seam(total_earned));
                println!("  Total claimed:      {}", format_seam(total_claimed));
                println!("  Last win slot:      {}", last_win_slot);
                println!("  Wins:               {}", wins);
            }
            Ok(_) => println!("  (invalid data size)"),
            Err(_) => println!("  (no miner account — never mined)"),
        }
    }

    println!("\n═══════════════════════════════════════════════════════════════════");
}
