//! `wasi:random@0.3.0` — Hardware/OS-seeded SHA-256 CSPRNG with forward secrecy.
//!
//! Seeds a spinlock-serialized 256-bit state pool from OS/kernel `platform::random_fill`,
//! architectural hardware RNG (`RDRAND` on `x86_64`, `CNTVCT_EL0` on `aarch64`), and a monotonic
//! counter, then ratchets `(out_block, next_state)` through domain-separated SHA-256 with volatile
//! wipe of transient digest buffers (never leaking stack or heap addresses).

use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use crate::{platform, wasi_p3::pkg::sha256};

const CSPRNG_STATE_LEN: usize = 32;
const MAX_RANDOM_BYTES_PER_CALL: usize = 4096;
const DOMAIN_SEED: &[u8; 16] = b"HRWASM-RNG-SEED1";
const DOMAIN_OUT: &[u8; 16] = b"HRWASM-RNG-OUT01";
const DOMAIN_NEXT: &[u8; 16] = b"HRWASM-RNG-NEXT1";

static RNG_LOCK: AtomicBool = AtomicBool::new(false);
static RNG_SEEDED: AtomicBool = AtomicBool::new(false);
static RNG_COUNTER: AtomicU64 = AtomicU64::new(1);
static mut RNG_STATE: [u8; CSPRNG_STATE_LEN] = [
    0x6a, 0x09, 0xe6, 0x67, 0xbb, 0x67, 0xae, 0x85, 0x3c, 0x6e, 0xf3, 0x72, 0xa5, 0x4f, 0xf5, 0x3a,
    0x51, 0x0e, 0x52, 0x7f, 0x9b, 0x05, 0x68, 0x8c, 0x1f, 0x83, 0xd9, 0xab, 0x5b, 0xe0, 0xcd, 0x19,
];

struct RngLockGuard;

impl RngLockGuard {
    #[inline]
    fn acquire() -> Self {
        loop {
            match RNG_LOCK.compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
            {
                Ok(was_locked) => {
                    debug_assert!(!was_locked);
                    return Self;
                }
                Err(observed) => {
                    if observed {
                        core::hint::spin_loop();
                    }
                }
            }
        }
    }
}

impl Drop for RngLockGuard {
    #[inline]
    fn drop(&mut self) {
        RNG_LOCK.store(false, Ordering::Release);
    }
}

#[inline]
pub(crate) fn wipe_secret_bytes(buf: &mut [u8]) {
    for slot in buf.iter_mut() {
        unsafe {
            core::ptr::write_volatile(slot, 0);
        }
    }
    core::sync::atomic::compiler_fence(Ordering::SeqCst);
}

#[cfg(target_arch = "x86_64")]
fn sample_arch_entropy(out: &mut [u8; 32]) {
    let has_rdrand = (core::arch::x86_64::__cpuid(1).ecx & (1 << 30)) != 0;
    for (idx, chunk) in out.chunks_mut(8).enumerate() {
        let mut word = unsafe { core::arch::x86_64::_rdtsc() }.rotate_left((idx as u32) * 11 + 5);
        if has_rdrand {
            let mut hw = 0u64;
            for _ in 0..8 {
                if unsafe { core::arch::x86_64::_rdrand64_step(&mut hw) } == 1 {
                    word ^= hw;
                    break;
                }
            }
        }
        chunk.copy_from_slice(&word.to_le_bytes());
    }
}

#[cfg(target_arch = "aarch64")]
fn sample_arch_entropy(out: &mut [u8; 32]) {
    for (idx, chunk) in out.chunks_mut(8).enumerate() {
        let cnt: u64;
        let frq: u64;
        unsafe {
            core::arch::asm!(
                "mrs {c}, cntvct_el0",
                "mrs {f}, cntfrq_el0",
                c = out(reg) cnt,
                f = out(reg) frq,
                options(nomem, nostack, preserves_flags),
            );
        }
        let word = cnt
            .rotate_left((idx as u32) * 13 + 7)
            .wrapping_add(frq.rotate_right((idx as u32) * 5 + 3));
        chunk.copy_from_slice(&word.to_le_bytes());
    }
}

/// Fills `dst` from the forward-secret SHA-256 CSPRNG without ever exposing raw pointers or timers.
pub fn fill_csprng_bytes(dst: &mut [u8]) {
    if dst.is_empty() {
        return;
    }
    let mut os_seed = [0u8; 32];
    let os_filled = platform::random_fill(&mut os_seed);
    if os_filled == 0 {
        platform::debug(b"[P3-RNG] platform random_fill returned 0 bytes; mixing arch entropy\n");
    }
    let mut hw_seed = [0u8; 32];
    sample_arch_entropy(&mut hw_seed);
    let mono_ns = platform::clock_monotonic_ns();

    let _guard = RngLockGuard::acquire();
    unsafe {
        let seq0 = RNG_COUNTER.fetch_add(1, Ordering::Relaxed);
        let mut seed_in = [0u8; 16 + 32 + 32 + 32 + 8 + 8];
        seed_in[0..16].copy_from_slice(DOMAIN_SEED);
        seed_in[16..48].copy_from_slice(&*core::ptr::addr_of!(RNG_STATE));
        seed_in[48..80].copy_from_slice(&os_seed);
        seed_in[80..112].copy_from_slice(&hw_seed);
        seed_in[112..120].copy_from_slice(&mono_ns.to_le_bytes());
        seed_in[120..128].copy_from_slice(&seq0.to_le_bytes());
        RNG_STATE = sha256(&seed_in);
        RNG_SEEDED.store(true, Ordering::Release);
        wipe_secret_bytes(&mut seed_in);
        wipe_secret_bytes(&mut os_seed);
        wipe_secret_bytes(&mut hw_seed);

        let mut offset = 0usize;
        while offset < dst.len() {
            let blk_seq = RNG_COUNTER.fetch_add(1, Ordering::Relaxed);
            let mut out_in = [0u8; 16 + 32 + 8];
            out_in[0..16].copy_from_slice(DOMAIN_OUT);
            out_in[16..48].copy_from_slice(&*core::ptr::addr_of!(RNG_STATE));
            out_in[48..56].copy_from_slice(&blk_seq.to_le_bytes());
            let mut block = sha256(&out_in);
            wipe_secret_bytes(&mut out_in);

            let mut next_in = [0u8; 16 + 32 + 32 + 8];
            next_in[0..16].copy_from_slice(DOMAIN_NEXT);
            next_in[16..48].copy_from_slice(&*core::ptr::addr_of!(RNG_STATE));
            next_in[48..80].copy_from_slice(&block);
            next_in[80..88].copy_from_slice(&blk_seq.to_le_bytes());
            RNG_STATE = sha256(&next_in);
            wipe_secret_bytes(&mut next_in);

            let take = (dst.len() - offset).min(CSPRNG_STATE_LEN);
            dst[offset..offset + take].copy_from_slice(&block[..take]);
            wipe_secret_bytes(&mut block);
            offset += take;
        }
    }
}

/// `wasi:random/random@0.3.0`
pub mod crypto_random {
    use super::*;

    /// `get-random-bytes(max-len: u64) -> list<u8>`
    /// Returns up to `max_len` (capped at 4 KiB) cryptographic-quality random bytes.
    pub fn get_random_bytes(max_len: u64) -> Vec<u8> {
        let len = max_len.min(MAX_RANDOM_BYTES_PER_CALL as u64) as usize;
        let mut buf = alloc::vec![0u8; len];
        fill_csprng_bytes(&mut buf);
        buf
    }

    /// `get-random-u64() -> u64`
    pub fn get_random_u64() -> u64 {
        let mut buf = [0u8; 8];
        fill_csprng_bytes(&mut buf);
        let val = u64::from_le_bytes(buf);
        wipe_secret_bytes(&mut buf);
        val
    }
}
pub use crypto_random as random;

/// `wasi:random/insecure@0.3.0`
pub mod insecure {
    use super::*;

    /// `get-insecure-random-bytes(max-len: u64) -> list<u8>`
    pub fn get_insecure_random_bytes(max_len: u64) -> Vec<u8> {
        random::get_random_bytes(max_len)
    }

    /// `get-insecure-random-u64() -> u64`
    pub fn get_insecure_random_u64() -> u64 {
        random::get_random_u64()
    }
}

/// `wasi:random/insecure-seed@0.3.0`
pub mod insecure_seed {
    use super::*;

    /// `get-insecure-seed() -> (u64, u64)`
    /// Returns a pair of u64 values for hash-map DoS protection seeding.
    pub fn get_insecure_seed() -> (u64, u64) {
        (random::get_random_u64(), random::get_random_u64())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // ── Random byte generation ──────────────────────────────────────────

    #[test]
    fn test_get_random_bytes_returns_requested_length() {
        let bytes = random::get_random_bytes(16);
        assert_eq!(bytes.len(), 16);
    }

    #[test]
    fn test_get_random_bytes_zero_length() {
        let bytes = random::get_random_bytes(0);
        assert!(bytes.is_empty());
    }

    #[test]
    fn test_get_random_bytes_one_byte() {
        let bytes = random::get_random_bytes(1);
        assert_eq!(bytes.len(), 1);
    }

    #[test]
    fn test_get_random_bytes_max_cap_at_4096() {
        // Requesting more than 4096 should be capped at 4096.
        let bytes = random::get_random_bytes(8192);
        assert_eq!(bytes.len(), 4096);
    }

    #[test]
    fn test_get_random_bytes_exactly_4096() {
        let bytes = random::get_random_bytes(4096);
        assert_eq!(bytes.len(), 4096);
    }

    #[test]
    fn test_get_random_u64_returns_value() {
        // Just verify it doesn't panic.
        let _val = random::get_random_u64();
    }

    // ── Multiple random byte generation calls ───────────────────────────

    #[test]
    fn test_multiple_random_bytes_calls_return_correct_lengths() {
        let b1 = random::get_random_bytes(8);
        let b2 = random::get_random_bytes(32);
        let b3 = random::get_random_bytes(64);
        assert_eq!(b1.len(), 8);
        assert_eq!(b2.len(), 32);
        assert_eq!(b3.len(), 64);
    }

    #[test]
    fn test_multiple_random_u64_calls_dont_panic() {
        // Multiple calls should succeed without panic.
        for _ in 0..10 {
            let _val = random::get_random_u64();
        }
    }

    // ── Insecure random variants ────────────────────────────────────────

    #[test]
    fn test_insecure_random_bytes_returns_requested_length() {
        let bytes = insecure::get_insecure_random_bytes(32);
        assert_eq!(bytes.len(), 32);
    }

    #[test]
    fn test_insecure_random_bytes_cap() {
        let bytes = insecure::get_insecure_random_bytes(10000);
        assert_eq!(bytes.len(), 4096);
    }

    #[test]
    fn test_insecure_random_u64_returns_value() {
        let _val = insecure::get_insecure_random_u64();
    }

    // ── Entropy pool simulation ─────────────────────────────────────────

    #[test]
    fn test_entropy_pool_fill_multiple_buffers() {
        // Simulate filling an entropy pool from multiple random calls.
        let mut pool: Vec<u8> = Vec::new();
        for _ in 0..4 {
            pool.extend_from_slice(&random::get_random_bytes(256));
        }
        assert_eq!(pool.len(), 1024);
    }

    #[test]
    fn test_entropy_pool_u64_accumulation() {
        // Simulate accumulating u64 values into a seed pool.
        let mut seeds = Vec::new();
        for _ in 0..8 {
            seeds.push(random::get_random_u64());
        }
        assert_eq!(seeds.len(), 8);
    }

    // ── Seed generation ─────────────────────────────────────────────────

    #[test]
    fn test_insecure_seed_returns_pair() {
        let (a, b) = insecure_seed::get_insecure_seed();
        assert!(
            a != 0 || b != 0,
            "CSPRNG insecure seed pair must produce non-zero entropy"
        );
    }

    #[test]
    fn test_insecure_seed_multiple_calls() {
        // Multiple seed generations should succeed.
        for _ in 0..5 {
            let (_a, _b) = insecure_seed::get_insecure_seed();
        }
    }
}
