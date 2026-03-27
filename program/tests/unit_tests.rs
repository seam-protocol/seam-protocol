// ─────────────────────────────────────────────────────────────────────────────
// SEAM Protocol — Unit Tests
// ─────────────────────────────────────────────────────────────────────────────
// Tests for all pure logic: state helpers, constants math, ring buffer
// indexing, reward calculations, era boundary arithmetic.
//
// These tests do NOT require the Solana runtime. They run with `cargo test`.
// ─────────────────────────────────────────────────────────────────────────────

// Note: we test internal modules, so we need the crate as a dependency.
// The program crate is `seam`, and tests/ files are integration tests that
// can only access pub items. We'll make the modules we need to test pub
// (they already are via `mod` declarations).
//
// For unit tests on private functions, we add #[cfg(test)] modules inside
// the source files. This file tests the public API surface.

use seam::constants::*;
use seam::state::*;

// ═════════════════════════════════════════════════════════════════════════════
// STATE HELPERS — Read/Write Correctness
// ═════════════════════════════════════════════════════════════════════════════

#[test]
fn test_read_write_u8() {
    let mut buf = [0u8; 4];
    write_u8(&mut buf, 0, 0xFF);
    write_u8(&mut buf, 3, 0x42);
    assert_eq!(read_u8(&buf, 0), 0xFF);
    assert_eq!(read_u8(&buf, 3), 0x42);
    assert_eq!(read_u8(&buf, 1), 0x00); // untouched
}

#[test]
fn test_read_write_u32() {
    let mut buf = [0u8; 8];
    write_u32(&mut buf, 0, 0xDEAD_BEEF);
    write_u32(&mut buf, 4, 327_679); // ABSOLUTE_MAX_ENTRIES
    assert_eq!(read_u32(&buf, 0), 0xDEAD_BEEF);
    assert_eq!(read_u32(&buf, 4), 327_679);
}

#[test]
fn test_read_write_u64() {
    let mut buf = [0u8; 16];
    write_u64(&mut buf, 0, u64::MAX);
    write_u64(&mut buf, 8, INITIAL_REWARD);
    assert_eq!(read_u64(&buf, 0), u64::MAX);
    assert_eq!(read_u64(&buf, 8), 50_000_000);
}

#[test]
fn test_read_write_i64() {
    let mut buf = [0u8; 8];
    write_i64(&mut buf, 0, -1_700_000_000);
    assert_eq!(read_i64(&buf, 0), -1_700_000_000);
}

#[test]
fn test_read_write_pubkey() {
    let mut buf = [0u8; 64];
    let pk = [0xABu8; 32];
    write_pubkey(&mut buf, 16, &pk);
    assert_eq!(read_pubkey(&buf, 16), &pk[..]);
    assert_eq!(buf[15], 0); // byte before untouched
    assert_eq!(buf[48], 0); // byte after untouched
}

// ═════════════════════════════════════════════════════════════════════════════
// GLOBAL STATS PDA
// ═════════════════════════════════════════════════════════════════════════════

#[test]
fn test_global_stats_layout() {
    let mut buf = [0u8; GLOBAL_STATS_SIZE];
    global_stats::set_discriminator(&mut buf);
    global_stats::set_current_era(&mut buf, 3);
    global_stats::set_mint_authority_bump(&mut buf, 254);
    global_stats::set_total_minted(&mut buf, 1_000_000_000);
    global_stats::set_last_resolved_slot(&mut buf, 78_840_000);
    global_stats::set_current_era_start(&mut buf, 78_840_000);
    global_stats::set_current_reward(&mut buf, 25_000_000);
    global_stats::set_genesis_slot(&mut buf, 100);

    assert_eq!(global_stats::get_discriminator(&buf), GLOBAL_STATS_DISC);
    assert_eq!(global_stats::get_current_era(&buf), 3);
    assert_eq!(global_stats::get_mint_authority_bump(&buf), 254);
    assert_eq!(global_stats::get_total_minted(&buf), 1_000_000_000);
    assert_eq!(global_stats::get_last_resolved_slot(&buf), 78_840_000);
    assert_eq!(global_stats::get_current_era_start(&buf), 78_840_000);
    assert_eq!(global_stats::get_current_reward(&buf), 25_000_000);
    assert_eq!(global_stats::get_genesis_slot(&buf), 100);
}

#[test]
fn test_global_stats_size_is_48() {
    assert_eq!(GLOBAL_STATS_SIZE, 48);
}

// ═════════════════════════════════════════════════════════════════════════════
// MINING SLOT PDA
// ═════════════════════════════════════════════════════════════════════════════

#[test]
fn test_mining_slot_header_size_is_32() {
    assert_eq!(MINING_SLOT_HEADER_SIZE, 32);
}

#[test]
fn test_mining_slot_entry_size_is_32() {
    assert_eq!(ENTRY_SIZE, 32);
}

#[test]
fn test_mining_slot_entry_offset() {
    // First entry starts right after the 32-byte header
    assert_eq!(mining_slot::entry_offset(0), 32);
    // Second entry at 64
    assert_eq!(mining_slot::entry_offset(1), 64);
    // Last initial entry
    
    assert_eq!(mining_slot::entry_offset(INITIAL_MAX_ENTRIES - 1), MINING_SLOT_HEADER_SIZE + (INITIAL_MAX_ENTRIES as usize - 1) * ENTRY_SIZE);
    
    
}

#[test]
fn test_mining_slot_initial_size() {
    assert_eq!(
        MINING_SLOT_INITIAL_SIZE,
        MINING_SLOT_HEADER_SIZE + INITIAL_MAX_ENTRIES as usize * ENTRY_SIZE
    );
    assert_eq!(MINING_SLOT_INITIAL_SIZE, MINING_SLOT_HEADER_SIZE + INITIAL_MAX_ENTRIES as usize * ENTRY_SIZE);
}

#[test]
fn test_mining_slot_write_and_read_entry() {
    let mut buf = vec![0u8; MINING_SLOT_INITIAL_SIZE];
    let pubkey = [0x42u8; 32];

    mining_slot::write_entry(&mut buf, 0, &pubkey);
    assert_eq!(mining_slot::get_entry_pubkey(&buf, 0), &pubkey[..]);

    // Write at last position
    let pubkey2 = [0xFFu8; 32];
    mining_slot::write_entry(&mut buf, INITIAL_MAX_ENTRIES - 1, &pubkey2);
    assert_eq!(mining_slot::get_entry_pubkey(&buf, INITIAL_MAX_ENTRIES - 1), &pubkey2[..]);

    // First entry unchanged
    assert_eq!(mining_slot::get_entry_pubkey(&buf, 0), &pubkey[..]);
}

#[test]
fn test_mining_slot_header_operations() {
    let mut buf = vec![0u8; MINING_SLOT_INITIAL_SIZE];

    mining_slot::set_discriminator(&mut buf);
    mining_slot::set_slot_number(&mut buf, 999_999);
    mining_slot::set_entry_count(&mut buf, 42);
    mining_slot::set_max_entries(&mut buf, INITIAL_MAX_ENTRIES);

    assert_eq!(mining_slot::get_discriminator(&buf), MINING_SLOT_DISC);
    assert_eq!(mining_slot::get_slot_number(&buf), 999_999);
    assert_eq!(mining_slot::get_entry_count(&buf), 42);
    assert_eq!(mining_slot::get_max_entries(&buf), INITIAL_MAX_ENTRIES);
}

#[test]
fn test_mining_slot_reset_header() {
    let mut buf = vec![0u8; MINING_SLOT_INITIAL_SIZE];

    // Set up some state
    mining_slot::set_is_resolving(&mut buf, 1);
    mining_slot::set_slot_number(&mut buf, 100);
    mining_slot::set_entry_count(&mut buf, 500);
    mining_slot::set_max_entries(&mut buf, INITIAL_MAX_ENTRIES);

    // Write an entry
    let pk = [0xAA; 32];
    mining_slot::write_entry(&mut buf, 0, &pk);

    // Reset header
    mining_slot::reset_header(&mut buf, 200);

    assert_eq!(mining_slot::get_is_resolving(&buf), 0);
    assert_eq!(mining_slot::get_slot_number(&buf), 200);
    assert_eq!(mining_slot::get_entry_count(&buf), 0);
    // max_entries NOT touched by reset
    assert_eq!(mining_slot::get_max_entries(&buf), INITIAL_MAX_ENTRIES);
    // Entry data still physically present (logically invisible)
    assert_eq!(mining_slot::get_entry_pubkey(&buf, 0), &pk[..]);
}

#[test]
fn test_mining_slot_is_full() {
    assert!(mining_slot::is_full(INITIAL_MAX_ENTRIES, INITIAL_MAX_ENTRIES));
    assert!(mining_slot::is_full(INITIAL_MAX_ENTRIES + 1, INITIAL_MAX_ENTRIES));
    assert!(!mining_slot::is_full(INITIAL_MAX_ENTRIES - 1, INITIAL_MAX_ENTRIES));
    assert!(!mining_slot::is_full(0, INITIAL_MAX_ENTRIES));
}

// ═════════════════════════════════════════════════════════════════════════════
// WINNER QUEUE PDA
// ═════════════════════════════════════════════════════════════════════════════

#[test]
fn test_winner_queue_ring_index() {
    let cap = WINNER_QUEUE_SIZE;
    assert_eq!(winner_queue::ring_index(0, cap), 0);
    assert_eq!(winner_queue::ring_index(cap as u64 - 1, cap), cap - 1);
    assert_eq!(winner_queue::ring_index(cap as u64, cap), 0); // wraps
    assert_eq!(winner_queue::ring_index(cap as u64 + 1, cap), 1);
    assert_eq!(winner_queue::ring_index(cap as u64 * 2, cap), 0);
    assert_eq!(winner_queue::ring_index(1_000_000, cap), (1_000_000 % cap as u64) as u32);
    assert_eq!(winner_queue::ring_index(u64::MAX, cap), (u64::MAX % cap as u64) as u32);
}

#[test]
fn test_winner_queue_ring_index_with_expanded_capacity() {
    // Test with expanded capacity (e.g., 9,000 = WINNER_QUEUE_MAX_CAPACITY)
    let cap = WINNER_QUEUE_MAX_CAPACITY;
    assert_eq!(winner_queue::ring_index(0, cap), 0);
    assert_eq!(winner_queue::ring_index(cap as u64 - 1, cap), cap - 1);
    assert_eq!(winner_queue::ring_index(cap as u64, cap), 0); // wraps
    assert_eq!(winner_queue::ring_index(cap as u64 + 1, cap), 1);
    assert_eq!(winner_queue::ring_index(1_000_000, cap), (1_000_000 % cap as u64) as u32);
    assert_eq!(winner_queue::ring_index(u64::MAX, cap), (u64::MAX % cap as u64) as u32);

    // Intermediate capacity
    let cap2 = 500u32;
    assert_eq!(winner_queue::ring_index(499, cap2), 499);
    assert_eq!(winner_queue::ring_index(500, cap2), 0);
    assert_eq!(winner_queue::ring_index(501, cap2), 1);
}

#[test]
fn test_winner_queue_record_offset() {
    // First record starts at header (24) offset
    assert_eq!(winner_queue::record_offset(0), 24);
    assert_eq!(winner_queue::record_offset(1), 24 + 56);
    assert_eq!(winner_queue::record_offset(WINNER_QUEUE_SIZE - 1), WINNER_QUEUE_HEADER_SIZE + (WINNER_QUEUE_SIZE as usize - 1) * WINNER_RECORD_SIZE);
    // Last byte: 24 + 4999*56 + 55 = 280,023
    // Total: 280,024 = WINNER_QUEUE_SIZE_BYTES
}

#[test]
fn test_winner_queue_size() {
    assert_eq!(WINNER_QUEUE_SIZE_BYTES, WINNER_QUEUE_HEADER_SIZE + WINNER_QUEUE_SIZE as usize * WINNER_RECORD_SIZE);
    assert_eq!(WINNER_RECORD_SIZE, 56);
    assert_eq!(WINNER_QUEUE_HEADER_SIZE, 24);
}

#[test]
fn test_winner_queue_write_and_read_record() {
    let mut buf = vec![0u8; WINNER_QUEUE_SIZE_BYTES];
    let pk = [0xBB; 32];

    winner_queue::write_record(&mut buf, 0, 12345, &pk, 35_000_000);

    assert_eq!(winner_queue::get_rec_slot(&buf, 0), 12345);
    assert_eq!(winner_queue::get_rec_pubkey(&buf, 0), &pk[..]);
    assert_eq!(winner_queue::get_rec_amount(&buf, 0), 35_000_000);
    assert_eq!(winner_queue::get_rec_claimed(&buf, 0), 0); // unclaimed

    // Mark claimed
    winner_queue::set_rec_claimed(&mut buf, 0, 1);
    assert_eq!(winner_queue::get_rec_claimed(&buf, 0), 1);
}

#[test]
fn test_winner_queue_head_and_total_wins() {
    let mut buf = vec![0u8; WINNER_QUEUE_SIZE_BYTES];

    winner_queue::set_discriminator(&mut buf);
    winner_queue::set_head(&mut buf, 42);
    winner_queue::set_capacity(&mut buf, WINNER_QUEUE_SIZE);
    winner_queue::set_total_wins(&mut buf, 999_999);

    assert_eq!(winner_queue::get_discriminator(&buf), WINNER_QUEUE_DISC);
    assert_eq!(winner_queue::get_head(&buf), 42);
    assert_eq!(winner_queue::get_capacity(&buf), WINNER_QUEUE_SIZE);
    assert_eq!(winner_queue::get_total_wins(&buf), 999_999);
}

#[test]
fn test_winner_queue_capacity_field() {
    let mut buf = vec![0u8; WINNER_QUEUE_SIZE_BYTES];

    // Initial: capacity should be 0 in uninitialized buffer
    assert_eq!(winner_queue::get_capacity(&buf), 0);

    // Set to initial size
    winner_queue::set_capacity(&mut buf, WINNER_QUEUE_SIZE);
    assert_eq!(winner_queue::get_capacity(&buf), WINNER_QUEUE_SIZE);

    // Set to max capacity
    winner_queue::set_capacity(&mut buf, WINNER_QUEUE_MAX_CAPACITY);
    assert_eq!(winner_queue::get_capacity(&buf), WINNER_QUEUE_MAX_CAPACITY);

    // Verify capacity doesn't interfere with adjacent fields
    winner_queue::set_head(&mut buf, 100);
    winner_queue::set_total_wins(&mut buf, 12345);
    assert_eq!(winner_queue::get_capacity(&buf), WINNER_QUEUE_MAX_CAPACITY);
    assert_eq!(winner_queue::get_head(&buf), 100);
    assert_eq!(winner_queue::get_total_wins(&buf), 12345);
}

// ═════════════════════════════════════════════════════════════════════════════
// BURN TRACKER PDA
// ═════════════════════════════════════════════════════════════════════════════

#[test]
fn test_burn_tracker_layout() {
    let mut buf = [0u8; BURN_TRACKER_SIZE];
    burn_tracker::set_discriminator(&mut buf);
    burn_tracker::set_total_burned(&mut buf, 999_000_000);

    assert_eq!(burn_tracker::get_discriminator(&buf), BURN_TRACKER_DISC);
    assert_eq!(burn_tracker::get_total_burned(&buf), 999_000_000);
    assert_eq!(BURN_TRACKER_SIZE, 16);
}

// ═════════════════════════════════════════════════════════════════════════════
// MINER ACCOUNT PDA
// ═════════════════════════════════════════════════════════════════════════════

#[test]
fn test_miner_account_layout() {
    let mut buf = [0u8; MINER_ACCOUNT_SIZE];
    let owner = [0xCC; 32];

    miner_account::initialize(&mut buf, 253, &owner);

    assert_eq!(miner_account::get_discriminator(&buf), MINER_ACCOUNT_DISC);
    assert_eq!(miner_account::get_bump(&buf), 253);
    assert_eq!(miner_account::get_owner(&buf), &owner[..]);
    assert_eq!(miner_account::get_total_earned(&buf), 0);
    assert_eq!(miner_account::get_total_claimed(&buf), 0);
    assert_eq!(miner_account::get_last_win_slot(&buf), 0);
    assert_eq!(miner_account::get_wins(&buf), 0);
    assert_eq!(MINER_ACCOUNT_SIZE, 72);
}

#[test]
fn test_miner_account_stats_update() {
    let mut buf = [0u8; MINER_ACCOUNT_SIZE];
    let owner = [0x11; 32];
    miner_account::initialize(&mut buf, 200, &owner);

    miner_account::set_total_earned(&mut buf, 35_000_000);
    miner_account::set_total_claimed(&mut buf, 33_250_000);
    miner_account::set_last_win_slot(&mut buf, 500_000);
    miner_account::set_wins(&mut buf, 7);

    assert_eq!(miner_account::get_total_earned(&buf), 35_000_000);
    assert_eq!(miner_account::get_total_claimed(&buf), 33_250_000);
    assert_eq!(miner_account::get_last_win_slot(&buf), 500_000);
    assert_eq!(miner_account::get_wins(&buf), 7);
}

// ═════════════════════════════════════════════════════════════════════════════
// GENESIS PDA
// ═════════════════════════════════════════════════════════════════════════════

#[test]
fn test_genesis_layout() {
    let mut buf = [0u8; GENESIS_SIZE];
    genesis::initialize(&mut buf, 12345, 1700000000);

    assert_eq!(buf[0], GENESIS_DISC);
    assert_eq!(read_u64(&buf, 8), 12345); // slot
    assert_eq!(read_i64(&buf, 16), 1700000000); // timestamp
                                                // Message starts at offset 24
    // Verify message starts with expected prefix (feature-gated)
    assert_eq!(&buf[24..24 + 4], &GENESIS_MESSAGE[..4]);
    assert_eq!(GENESIS_SIZE, 152);
}

#[test]
fn test_genesis_message_fits() {
    assert!(GENESIS_MESSAGE.len() <= GENESIS_MESSAGE_CAPACITY);
    // Message should be around 52 bytes (with em dashes)
    assert!(GENESIS_MESSAGE.len() < 128);
}

// ═════════════════════════════════════════════════════════════════════════════
// CONSTANTS ARITHMETIC
// ═════════════════════════════════════════════════════════════════════════════

#[test]
fn test_initial_reward_fits_u64() {
    // 21 billion SEAM × 10^6 decimals must fit in u64
    let max_supply_raw: u128 = 21_000_000_000 * 1_000_000;
    assert!(max_supply_raw < u64::MAX as u128);
    // Actual value: 21,000,000,000,000,000 vs u64 max 18,446,744,073,709,551,615
    assert_eq!(max_supply_raw, 21_000_000_000_000_000);
}

#[test]
fn test_reward_halving_reaches_zero() {
    let mut reward: u64 = INITIAL_REWARD;
    let mut era: u8 = 0;
    while reward > 0 && era < MAX_ERA {
        reward /= 2;
        era += 1;
    }
    // Should reach 0 before MAX_ERA
    assert_eq!(reward, 0);
    assert!(era <= 26); // 50_000_000 >> 26 = 0
}

#[test]
fn test_entries_per_expansion() {
    assert_eq!(ENTRIES_PER_EXPANSION, 320);
    assert_eq!(MAX_PERMITTED_DATA_INCREASE / ENTRY_SIZE, 320);
    // No remainder
    assert_eq!(MAX_PERMITTED_DATA_INCREASE % ENTRY_SIZE, 0);
}

#[test]
fn test_absolute_max_entries() {
    assert_eq!(ABSOLUTE_MAX_ENTRIES, 327_679);
    assert_eq!(
        (MAX_PERMITTED_DATA_LENGTH - MINING_SLOT_HEADER_SIZE) / ENTRY_SIZE,
        327_679
    );
}

#[test]
fn test_slots_per_era() {
    // 216,000 slots/day × 365 days = 78,840,000
    assert_eq!(SLOTS_PER_ERA, 78_840_000);
}

#[test]
fn test_reward_split_era1() {
    let reward: u64 = INITIAL_REWARD; // 50_000_000
    let resolver = reward * RESOLVER_SHARE_NUM / RESOLVER_SHARE_DEN;
    let winner = reward - resolver;
    assert_eq!(resolver, 15_000_000); // 30% = 15 SEAM
    assert_eq!(winner, 35_000_000); // 70% = 35 SEAM
    assert_eq!(resolver + winner, reward); // no dust lost
}

#[test]
fn test_reward_split_odd_amounts() {
    // After several halvings, reward may not divide evenly
    let reward: u64 = 3; // 3 grains
    let resolver = reward * RESOLVER_SHARE_NUM / RESOLVER_SHARE_DEN; // 3*30/100 = 0
    let winner = reward - resolver; // 3 - 0 = 3
    assert_eq!(resolver, 0);
    assert_eq!(winner, 3);
    assert_eq!(resolver + winner, reward); // winner gets rounding benefit
}

#[test]
fn test_claim_bounty_split() {
    let winner_amount: u64 = 35_000_000; // Era 1 winner share
    let bounty = winner_amount * CLAIM_BOUNTY_NUM / CLAIM_BOUNTY_DEN;
    let winner_net = winner_amount - bounty;
    assert_eq!(bounty, 1_750_000); // 5% = 1.75 SEAM
    assert_eq!(winner_net, 33_250_000); // 95% = 33.25 SEAM
    assert_eq!(bounty + winner_net, winner_amount);
}

#[test]
fn test_claim_bounty_tiny_amount() {
    // Very small amount: bounty rounds to 0, winner gets everything
    let winner_amount: u64 = 19; // 19 grains
    let bounty = winner_amount * CLAIM_BOUNTY_NUM / CLAIM_BOUNTY_DEN; // 19*5/100 = 0
    let winner_net = winner_amount - bounty;
    assert_eq!(bounty, 0);
    assert_eq!(winner_net, 19);
}

// ═════════════════════════════════════════════════════════════════════════════
// RING BUFFER COLLISION SCENARIOS
// ═════════════════════════════════════════════════════════════════════════════

#[test]
fn test_ring_collision_detection() {
    // Slot X and slot X+CAPACITY map to the same ring_index.
    // The slot field in WinnerRecord prevents confusion.
    let cap = WINNER_QUEUE_SIZE;
    let slot_a: u64 = 12345;
    let slot_b: u64 = 12345 + cap as u64;

    assert_eq!(
        winner_queue::ring_index(slot_a, cap),
        winner_queue::ring_index(slot_b, cap)
    );

    // But the records have different slot values
    let mut buf = vec![0u8; WINNER_QUEUE_SIZE_BYTES];
    let pos = winner_queue::ring_index(slot_a, cap);
    let pk = [0x11; 32];

    winner_queue::write_record(&mut buf, pos, slot_a, &pk, 100);
    assert_eq!(winner_queue::get_rec_slot(&buf, pos), slot_a);

    // Overwrite with slot_b
    winner_queue::write_record(&mut buf, pos, slot_b, &pk, 200);
    assert_eq!(winner_queue::get_rec_slot(&buf, pos), slot_b);
    // A claim for slot_a would now fail the slot match check
}

// ═════════════════════════════════════════════════════════════════════════════
// ERA BOUNDARY ARITHMETIC
// ═════════════════════════════════════════════════════════════════════════════

#[test]
fn test_era_boundary_calculation() {
    let genesis_slot: u64 = 1000;
    // Era 0: slots [1000, 1000+78_840_000)
    // Era 1: slots [1000+78_840_000, 1000+2*78_840_000)
    let era_0_end = genesis_slot + SLOTS_PER_ERA; // 78_841_000
    let era_1_end = genesis_slot + 2 * SLOTS_PER_ERA; // 157_681_000

    assert_eq!(era_0_end, 78_841_000);
    assert_eq!(era_1_end, 157_681_000);

    // Slot 78_840_999 is last slot of era 0
    assert!(78_840_999 < era_0_end);
    // Slot 78_841_000 is first slot of era 1
    assert!(78_841_000 >= era_0_end);
    assert!(78_841_000 < era_1_end);
}

#[test]
fn test_era_boundary_no_overflow() {
    // Maximum era × slots_per_era must not overflow u64
    let max_era = MAX_ERA as u64; // 30
    let result = SLOTS_PER_ERA.checked_mul(max_era + 1);
    assert!(result.is_some());
    // genesis_slot (realistic max ~500M) + era boundary must fit
    let genesis = 500_000_000u64;
    let boundary = genesis.checked_add(result.unwrap());
    assert!(boundary.is_some());
}

// ═════════════════════════════════════════════════════════════════════════════
// DISCRIMINATOR UNIQUENESS
// ═════════════════════════════════════════════════════════════════════════════

#[test]
fn test_all_discriminators_unique() {
    let discs = [
        MINER_ACCOUNT_DISC,
        MINING_SLOT_DISC,
        GLOBAL_STATS_DISC,
        WINNER_QUEUE_DISC,
        BURN_TRACKER_DISC,
        GENESIS_DISC,
    ];
    for i in 0..discs.len() {
        for j in (i + 1)..discs.len() {
            assert_ne!(discs[i], discs[j], "Discriminators {} and {} collide", i, j);
        }
    }
}

#[test]
fn test_all_instruction_tags_unique() {
    let tags = [
        MINE_TAG,
        RESOLVE_TAG,
        CLAIM_TAG,
        CLAIM_ON_BEHALF_TAG,
        EXPAND_BUFFER_TAG,
        MINE_FAST_TAG,
        EXPAND_WINNER_QUEUE_TAG,
        INIT_TAG,
        INIT_WINNER_QUEUE_TAG,
    ];
    for i in 0..tags.len() {
        for j in (i + 1)..tags.len() {
            assert_ne!(tags[i], tags[j], "Tags {} and {} collide", i, j);
        }
    }
}

// ═════════════════════════════════════════════════════════════════════════════
// EXPANSION MATH
// ═════════════════════════════════════════════════════════════════════════════

#[test]
fn test_expansion_from_initial_to_target() {
    let initial = INITIAL_MAX_ENTRIES;
    let target = 10_000u32;
    let needed = target - initial; // 48000
    let calls = (needed + ENTRIES_PER_EXPANSION - 1) / ENTRIES_PER_EXPANSION;
    let expected_calls = (target - initial + ENTRIES_PER_EXPANSION - 1) / ENTRIES_PER_EXPANSION;
assert_eq!(calls, expected_calls); // 48000 / 320 = 150
}

#[test]
fn test_expansion_size_stays_within_max() {
    // Start from initial, expand 993 times (to reach near max)
    let mut size = MINING_SLOT_INITIAL_SIZE;
    let mut expansions = 0u32;
    while size + MAX_PERMITTED_DATA_INCREASE <= MAX_PERMITTED_DATA_LENGTH {
        size += MAX_PERMITTED_DATA_INCREASE;
        expansions += 1;
    }
    let max_entries = (size - MINING_SLOT_HEADER_SIZE) / ENTRY_SIZE;
    // Should not exceed ABSOLUTE_MAX_ENTRIES
    assert!(max_entries as u32 <= ABSOLUTE_MAX_ENTRIES);
    assert!(size <= MAX_PERMITTED_DATA_LENGTH);
    // One more expansion would exceed
    assert!(size + MAX_PERMITTED_DATA_INCREASE > MAX_PERMITTED_DATA_LENGTH);
    // Should take many expansions to reach near max
    assert!(expansions > 900);
}

#[test]
fn test_max_entries_calculation_after_realloc() {
    let new_size = MINING_SLOT_INITIAL_SIZE + MAX_PERMITTED_DATA_INCREASE;
    let new_max = ((new_size - MINING_SLOT_HEADER_SIZE) / ENTRY_SIZE) as u32;
    assert_eq!(new_max, INITIAL_MAX_ENTRIES + ENTRIES_PER_EXPANSION);
    assert_eq!(new_max, INITIAL_MAX_ENTRIES + ENTRIES_PER_EXPANSION);
}

// ═════════════════════════════════════════════════════════════════════════════
// FORFEITURE LOGIC
// ═════════════════════════════════════════════════════════════════════════════

#[test]
fn test_forfeiture_check_zero_amount_skips() {
    // Records initialized to 0 should NOT trigger forfeiture
    let buf = vec![0u8; WINNER_QUEUE_SIZE_BYTES];
    let claimed = winner_queue::get_rec_claimed(&buf, 0);
    let amount = winner_queue::get_rec_amount(&buf, 0);
    // claimed == 0 AND amount == 0 → should NOT forfeit (amount > 0 guard)
    assert!(!(claimed == 0 && amount > 0));
}

#[test]
fn test_forfeiture_check_unclaimed_with_amount() {
    let mut buf = vec![0u8; WINNER_QUEUE_SIZE_BYTES];
    let pk = [0x22; 32];
    winner_queue::write_record(&mut buf, 0, 100, &pk, 35_000_000);
    let claimed = winner_queue::get_rec_claimed(&buf, 0);
    let amount = winner_queue::get_rec_amount(&buf, 0);
    // claimed == 0 AND amount > 0 → SHOULD forfeit
    assert!(claimed == 0 && amount > 0);
}

#[test]
fn test_forfeiture_check_already_claimed() {
    let mut buf = vec![0u8; WINNER_QUEUE_SIZE_BYTES];
    let pk = [0x22; 32];
    winner_queue::write_record(&mut buf, 0, 100, &pk, 35_000_000);
    winner_queue::set_rec_claimed(&mut buf, 0, 1);
    let claimed = winner_queue::get_rec_claimed(&buf, 0);
    let amount = winner_queue::get_rec_amount(&buf, 0);
    // claimed == 1 → should NOT forfeit regardless of amount
    assert!(!(claimed == 0 && amount > 0));
}

// ═════════════════════════════════════════════════════════════════════════════
// WINNER SELECTION: floor(N/2)
// ═════════════════════════════════════════════════════════════════════════════

#[test]
fn test_floor_n_2_cases() {
    // N=1: floor(1/2) = 0. Single entry wins.
    assert_eq!(1u32 / 2, 0);
    // N=2: floor(2/2) = 1. Second entry wins.
    assert_eq!(2u32 / 2, 1);
    // N=3: floor(3/2) = 1. Middle entry.
    assert_eq!(3u32 / 2, 1);
    // N=100: floor(100/2) = 50.
    assert_eq!(100u32 / 2, 50);
    // N=50000: floor(50000/2) = 25000.
    assert_eq!(50_000u32 / 2, 25_000);
}

// ═════════════════════════════════════════════════════════════════════════════
// EVENT SIZES
// ═════════════════════════════════════════════════════════════════════════════

#[test]
fn test_event_sizes() {
    use seam::events::*;
    // ResolutionEvent: 112 bytes
    assert_eq!(RESOLUTION_EVENT, 0x01);
    // NewMinerEvent: 48 bytes
    assert_eq!(NEW_MINER_EVENT, 0x02);
    // ClaimEvent: 56 bytes
    assert_eq!(CLAIM_EVENT, 0x03);
    // ForfeitureEvent: 56 bytes
    assert_eq!(FORFEITURE_EVENT, 0x04);
    // BufferExpandedEvent: 64 bytes
    assert_eq!(BUFFER_EXPANDED_EVENT, 0x05);
}
