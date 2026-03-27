// ─────────────────────────────────────────────────────────────────────────────
// seam-grind-seed — Vanity Mint PDA Seed Grinder
// ─────────────────────────────────────────────────────────────────────────────
// Brute-forces seed strings until the derived PDA (mint address) starts with
// the desired prefix in base58. Uses all available CPU cores.
//
// Usage:
//   seam-grind-seed --program <PROGRAM_ID> --prefix <PREFIX>
//
// Example:
//   seam-grind-seed --program SEAMp... --prefix SEAM
//   seam-grind-seed --program SEAMp... --prefix grain
// ─────────────────────────────────────────────────────────────────────────────

use clap::Parser;
use solana_sdk::pubkey::Pubkey;
use std::str::FromStr;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Instant;

#[derive(Parser)]
#[command(name = "seam-grind-seed", about = "Grind a vanity seed for the SEAM mint PDA")]
struct Args {
    /// SEAM program ID (default: mainnet)
    #[arg(long, default_value = seam_cli::DEFAULT_PROGRAM_ID)]
    program: String,

    /// Desired base58 prefix for the mint PDA address
    #[arg(long)]
    prefix: String,

    /// Maximum seed length to try (default: 32)
    #[arg(long, default_value = "32")]
    max_len: usize,
}

fn main() {
    let args = Args::parse();

    let program_id = Pubkey::from_str(&args.program).expect("Invalid program ID");
    let prefix = args.prefix;
    let max_len = args.max_len.min(32); // PDA seeds max 32 bytes

    let num_threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);

    println!("═══════════════════════════════════════════════════════");
    println!("  SEAM Mint PDA Seed Grinder");
    println!("═══════════════════════════════════════════════════════");
    println!("  Program ID: {}", program_id);
    println!("  Target prefix: \"{}\"", prefix);
    println!("  Max seed length: {}", max_len);
    println!("  CPU threads: {}", num_threads);
    println!("═══════════════════════════════════════════════════════");
    println!();

    let found = Arc::new(AtomicBool::new(false));
    let attempts = Arc::new(AtomicU64::new(0));
    let start = Instant::now();

    // Each thread gets a unique starting counter based on thread index.
    // Thread 0 tries seeds 0, N, 2N, ...
    // Thread 1 tries seeds 1, N+1, 2N+1, ...
    let mut handles = Vec::new();

    for thread_id in 0..num_threads {
        let program_id = program_id;
        let prefix = prefix.clone();
        let found = Arc::clone(&found);
        let attempts = Arc::clone(&attempts);

        handles.push(std::thread::spawn(move || {
            let mut counter: u64 = thread_id as u64;
            let mut local_attempts: u64 = 0;

            loop {
                if found.load(Ordering::Relaxed) {
                    return;
                }

                // Generate seed from counter
                let seed = counter_to_seed(counter, max_len);

                // Derive PDA
                if let Some((pda, _bump)) =
                    try_find_program_address(&[&seed], &program_id)
                {
                    let addr = bs58::encode(pda.to_bytes()).into_string();

                    if addr.starts_with(&prefix) {
                        found.store(true, Ordering::Relaxed);
                        let seed_str = String::from_utf8_lossy(&seed);
                        let total = attempts.load(Ordering::Relaxed) + local_attempts;

                        println!("  FOUND!");
                        println!("  Seed bytes: {:?}", seed);
                        println!("  Seed string: \"{}\"", seed_str);
                        println!("  Seed hex: {}", hex_encode(&seed));
                        println!("  PDA address: {}", addr);
                        println!("  Attempts: {}", total);
                        println!(
                            "  Time: {:.2}s",
                            start.elapsed().as_secs_f64()
                        );
                        println!();
                        println!("  Use in seam-common/src/lib.rs:");
                        println!("    pub const VANITY_SEED: &[u8] = b\"{}\";", seed_str);
                        return;
                    }
                }

                local_attempts += 1;
                counter += num_threads as u64;

                // Periodically report progress
                if local_attempts % 100_000 == 0 {
                    attempts.fetch_add(100_000, Ordering::Relaxed);
                    if thread_id == 0 {
                        let total = attempts.load(Ordering::Relaxed);
                        let elapsed = start.elapsed().as_secs_f64();
                        let rate = total as f64 / elapsed;
                        eprint!(
                            "\r  Searched: {} ({:.0} seeds/sec)    ",
                            total, rate
                        );
                    }
                }
            }
        }));
    }

    for handle in handles {
        handle.join().expect("Grind thread panicked");
    }

    if !found.load(Ordering::Relaxed) {
        println!("\n  No match found within search space.");
    }
}

/// Convert a counter to a variable-length seed.
/// Uses alphanumeric characters for readable seeds.
fn counter_to_seed(mut n: u64, max_len: usize) -> Vec<u8> {
    const CHARSET: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789_-";
    let base = CHARSET.len() as u64;

    if n == 0 {
        return vec![CHARSET[0]];
    }

    let mut seed = Vec::with_capacity(max_len);
    while n > 0 && seed.len() < max_len {
        seed.push(CHARSET[(n % base) as usize]);
        n /= base;
    }

    seed
}

/// Try to find a program address. Returns None if all bumps produce
/// on-curve points (extremely rare).
fn try_find_program_address(seeds: &[&[u8]], program_id: &Pubkey) -> Option<(Pubkey, u8)> {
    // Pubkey::find_program_address panics-free — returns the canonical PDA
    let (pda, bump) = Pubkey::find_program_address(seeds, program_id);
    Some((pda, bump))
}

fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{:02x}", b)).collect()
}
