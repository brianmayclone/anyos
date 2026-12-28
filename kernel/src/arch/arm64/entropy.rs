//! Random numbers for keys on ARM64. The firmware or the processor
//! gives a seed, and HMAC-SHA256 makes any amount from it. Without a seed
//! nothing is given out, and the callers decide what that means for them.

use crate::arch::hal::cycles;
use crate::crypto::{hmac::hmac_sha256, random::hw_random_u64};
use crate::sync::spinlock::Spinlock;
use core::sync::atomic::Ordering;

pub(crate) const SEED: usize = 32;
type State = [u8; SEED];

/// None until the first seed.
static KEY: Spinlock<Option<State>> = Spinlock::new(None);

/// Mix a secret of full strength into the state.
fn add(key: &mut Option<State>, seed: &State) {
    let mut input = [0; SEED + 8];
    input[..SEED].copy_from_slice(seed);
    input[SEED..].copy_from_slice(&cycles::now().to_le_bytes());
    *key = Some(hmac_sha256(&key.unwrap_or([0; SEED]), &input));
}

fn give(state: &mut State, buf: &mut [u8]) {
    for (number, part) in buf.chunks_mut(SEED).enumerate() {
        let block = hmac_sha256(state, &(number as u64 + 1).to_le_bytes());
        part.copy_from_slice(&block[..part.len()]);
    }
    // Whoever reads the state later cannot compute what was given out.
    *state = hmac_sha256(state, &0u64.to_le_bytes());
}

/// Start with the seed of the firmware, if it has one. Needs the heap.
pub(super) fn init(firmware: Option<State>) {
    if let Some(seed) = &firmware {
        add(&mut KEY.lock(), seed);
    }
    let source = match (firmware.is_some(), processor_seed().is_some()) {
        (true, _) => "firmware",
        (_, true) => "processor",
        _ => "none",
    };
    crate::serial_println!("[ARM64] Random seed: {}", source);
}

/// RNDR, where the processor has it
fn processor_seed() -> Option<State> {
    if !super::cpu_features::HAS_RNG.load(Ordering::Relaxed) {
        return None;
    }
    let mut seed = [0; SEED];
    for part in seed.chunks_exact_mut(8) {
        part.copy_from_slice(&(0..10).find_map(|_| hw_random_u64())?.to_le_bytes());
    }
    Some(seed)
}

/// Fill the whole buffer, or nothing if there was no seed. Returns the length.
pub(crate) fn fill(buf: &mut [u8]) -> usize {
    let mut key = KEY.lock();
    if let Some(seed) = processor_seed() {
        add(&mut key, &seed);
    }
    let Some(state) = key.as_mut() else { return 0 };
    give(state, buf);
    buf.len()
}

/// Nothing repeats, neither within an answer nor from one to the next.
#[cfg(feature = "kunit")]
pub(crate) fn repeats() -> bool {
    let mut key = None;
    add(&mut key, &[7; SEED]);
    let mut state = key.unwrap();
    let (mut first, mut second) = ([0u8; 100], [0u8; 100]);
    give(&mut state, &mut first);
    give(&mut state, &mut second);
    let blocks: alloc::vec::Vec<&[u8]> = first.chunks_exact(20).chain(second.chunks_exact(20)).collect();
    blocks.iter().enumerate().any(|(i, a)| blocks[..i].contains(a))
}
