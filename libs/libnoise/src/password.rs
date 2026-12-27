//! Passwords over a connection. The password itself never leaves the machine
//! it is typed on: what goes out is a proof that is slow to compute, and the
//! other side only keeps a hash of that proof. A stolen file or a false
//! server still leaves every guess as slow as the proof.

use libtls::crypto::{hmac::hmac_sha256, sha256::sha256};

use crate::Key;

pub type Salt = [u8; 16];

/// Rounds of a new password.
pub const ROUNDS: u32 = 210_000;
/// What a server may ask for: fewer are too easy to guess, more would only
/// keep the caller busy.
pub const LEAST: u32 = 100_000;
pub const MOST: u32 = 2_000_000;

/// PBKDF2 with HMAC-SHA256 (RFC 8018), one block.
pub fn slow(password: &[u8], salt: &[u8], rounds: u32) -> Key {
    let mut first = alloc::vec::Vec::from(salt);
    first.extend(1u32.to_be_bytes());
    let mut last = hmac_sha256(password, &first);
    let mut out = last;
    for _ in 1..rounds {
        last = hmac_sha256(password, &last);
        out.iter_mut().zip(last).for_each(|(o, l)| *o ^= l);
    }
    out
}

/// What somebody shows who knows the password. `None` if the other side asks
/// for a number of rounds nobody should agree to.
pub fn prove(password: &str, salt: &Salt, rounds: u32) -> Option<Key> {
    (LEAST..=MOST).contains(&rounds).then(|| slow(password.as_bytes(), salt, rounds))
}

/// What to keep of a password. Whoever reads it cannot show the proof.
pub fn keep(proof: &Key) -> Key {
    sha256(proof)
}

/// Takes the same time whatever is wrong.
pub fn fits(kept: &Key, proof: &Key) -> bool {
    kept.iter().zip(keep(proof)).fold(0, |all, (a, b)| all | (a ^ b)) == 0
}
