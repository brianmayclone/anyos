//! Check a packed part before decompression. Only a fresh, verified read
//! may recover a failed attempt. Recomputing a digest is diagnostic only.
use super::{println, Vec};

pub(super) fn difference(a: &[u8], b: &[u8]) -> Option<usize> {
    a.iter()
        .zip(b)
        .position(|(x, y)| x != y)
        .or_else(|| (a.len() != b.len()).then_some(a.len().min(b.len())))
}

/// Retain at most one extra byte to identify an overlong part. On an
/// error the vector ends at the last successful read, even at the EOF probe.
pub(super) fn bounded<E>(
    out: &mut Vec<u8>,
    length: usize,
    mut read: impl FnMut(&mut [u8]) -> Result<usize, E>,
) -> Result<(), E> {
    loop {
        let start = out.len();
        let probe = start == length;
        let size = if probe {
            1
        } else {
            (length - start).min(128 * 1024)
        };
        out.resize(start + size, 0);
        let count = match read(&mut out[start..]) {
            Ok(n) => n,
            Err(error) => {
                out.truncate(start);
                return Err(error);
            }
        };
        out.truncate(start + count);
        if count == 0 || probe {
            return Ok(());
        }
    }
}

pub(super) fn verified(
    name: &str,
    length: u64,
    expected: [u8; 32],
    mut read: impl FnMut(&mut Vec<u8>, usize) -> bool,
    mut digest: impl FnMut(&[u8]) -> [u8; 32],
) -> Option<Vec<u8>> {
    let Some(capacity) = usize::try_from(length).ok().and_then(|n| n.checked_add(1)) else {
        println!("AXE_UNPACK_SIZE {name} invalid length={length}");
        return None;
    };
    let mut first = Vec::new();
    for attempt in 1..=2 {
        let mut bytes = Vec::new();
        if bytes.try_reserve_exact(capacity).is_err() {
            println!("AXE_UNPACK_MEMORY {name} attempt={attempt} capacity={capacity}");
            return None;
        }
        let complete = read(&mut bytes, capacity - 1);
        let len = bytes.len();
        let valid = if !complete || len as u64 != length {
            println!("AXE_UNPACK_DAMAGED {name} attempt={attempt} expected={length} received={len} complete={complete}");
            false
        } else {
            let sum = digest(&bytes);
            if sum == expected {
                if attempt == 2 {
                    println!("AXE_NEW_BUFFER {name} length={len} digest={sum:02x?} verified=true");
                }
                true
            } else {
                // Use the same allocation again before doing any more I/O.
                let again = digest(core::hint::black_box(bytes.as_slice()));
                println!(
                    "AXE_UNPACK_DAMAGED {name} attempt={attempt} length={len} digest={sum:02x?}"
                );
                println!("AXE_SAME_BUFFER {name} attempt={attempt} length={len} digest={again:02x?} verified={}", again == expected);
                false
            }
        };
        if attempt == 2 {
            let offset = difference(&first, &bytes);
            println!("AXE_UNPACK_RECHECK {name} first_len={} second_len={len} first_difference={offset:?} verified={valid}", first.len());
            return valid.then_some(bytes);
        }
        if valid {
            return Some(bytes);
        }
        println!("AXE_UNPACK_RETRY {name}");
        first = bytes;
    }
    None
}
