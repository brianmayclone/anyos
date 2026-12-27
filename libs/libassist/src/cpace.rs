//! CPace, a key agreement for two who share a short secret:
//! `CPACE-RISTR255-SHA512` of draft-irtf-cfrg-cpace-20, initiator and
//! responder. Somebody in between can try one secret for each run and learns
//! nothing that helps to try more on their own.

use alloc::vec::Vec;

use curve25519_dalek::{
    ristretto::{CompressedRistretto, RistrettoPoint},
    scalar::Scalar,
    traits::Identity,
};
use libtls::crypto::sha512::sha512;

const DSI: &[u8] = b"CPaceRistretto255";
const DSI_ISK: &[u8] = b"CPaceRistretto255_ISK";
/// Input block of SHA-512.
const BLOCK: usize = 128;

pub type Share = [u8; 32];
pub type Secret = [u8; 64];

/// The other side sent something that is no usable share.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Invalid;

/// Each part behind its length (LEB128).
fn lengths(parts: &[&[u8]]) -> Vec<u8> {
    let mut out = Vec::new();
    for part in parts {
        let mut n = part.len();
        while n >= 128 {
            out.push(n as u8 | 128);
            n >>= 7;
        }
        out.push(n as u8);
        out.extend_from_slice(part);
    }
    out
}

fn generator(secret: &[u8], parties: &[u8], run: &[u8]) -> RistrettoPoint {
    // Fills the first block, so that the time does not tell the length.
    let used = lengths(&[DSI]).len() + lengths(&[secret]).len();
    let pad = alloc::vec![0; BLOCK.saturating_sub(used + 1)];
    RistrettoPoint::from_uniform_bytes(&sha512(&lengths(&[DSI, secret, &pad, parties, run])))
}

/// One side of one run.
pub struct Run {
    secret: Scalar,
    pub share: Share,
    run: Vec<u8>,
}

impl Run {
    /// `random` has to be new, strong random numbers. `parties` names both
    /// sides and `run` this run, the same on both.
    pub fn new(secret: &[u8], parties: &[u8], run: &[u8], random: &[u8; 64]) -> Self {
        Self::with(secret, parties, run, Scalar::from_bytes_mod_order_wide(random))
    }

    fn with(secret: &[u8], parties: &[u8], run: &[u8], scalar: Scalar) -> Self {
        let share = (generator(secret, parties, run) * scalar).compress().to_bytes();
        Self { secret: scalar, share, run: run.into() }
    }

    /// The same on both sides if both had the same secret. Whether that is so
    /// has to be found out afterwards. `starts` is true on the side that sent
    /// its share first.
    pub fn finish(self, theirs: &Share, starts: bool) -> Result<Secret, Invalid> {
        self.finish_about(theirs, starts, &[], &[])
    }

    fn finish_about(self, theirs: &Share, starts: bool, first: &[u8], second: &[u8]) -> Result<Secret, Invalid> {
        let point = CompressedRistretto(*theirs).decompress().ok_or(Invalid)?;
        let shared = point * self.secret;
        // Otherwise everybody would know the result.
        if shared == RistrettoPoint::identity() {
            return Err(Invalid);
        }
        let shared = shared.compress().to_bytes();
        let (a, b) = if starts { (&self.share, theirs) } else { (theirs, &self.share) };
        Ok(sha512(&lengths(&[DSI_ISK, &self.run, &shared, a, first, b, second])))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(text: &str) -> Vec<u8> {
        (0..text.len()).step_by(2).map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap()).collect()
    }

    /// Appendix B.3 of the draft.
    #[test]
    fn vectors_of_the_draft() {
        let (secret, parties) = (b"Password", hex("0b415f696e69746961746f720b425f726573706f6e646572"));
        let run = hex("7e4b4791d6a8ef019b936c79fb7f2c57");
        let g = generator(secret, &parties, &run).compress().to_bytes();
        assert_eq!(g.to_vec(), hex("222b6b195fe84b1652badb6f6a3ae3d24341e7306967f0b8115b40d5698c7e56"));
        let side = |scalar: &str| {
            let scalar = Scalar::from_bytes_mod_order(hex(scalar).try_into().unwrap());
            Run::with(secret, &parties, &run, scalar)
        };
        let a = side("da3d23700a9e5699258aef94dc060dfda5ebb61f02a5ea77fad53f4ff0976d08");
        let b = side("d2316b454718c35362d83d69df6320f38578ed5984651435e2949762d900b80d");
        assert_eq!(a.share.to_vec(), hex("d6bac480f2c386c394efc7c47adb9925dcd2630b64f240c50f8d0eec482b9157"));
        assert_eq!(b.share.to_vec(), hex("3ea7e0b19560d7c0b0f5734f63b955286dfa8232b5ebe63324e2d9e7433f7258"));
        let (ya, yb) = (a.share, b.share);
        let isk = hex(concat!(
            "b69effbf61b51d56401c0f65601abe428de8206feaaf0e32198896dcae7b35cd",
            "2b38950a39dfd5d4a79164614c2984f7daa460b588c1e80c3fa2068af7900447"
        ));
        assert_eq!(a.finish_about(&yb, true, b"ADa", b"ADb").unwrap().to_vec(), isk);
        assert_eq!(b.finish_about(&ya, false, b"ADa", b"ADb").unwrap().to_vec(), isk);
    }

    #[test]
    fn another_secret_leads_elsewhere() {
        let run = |secret: &[u8], n| Run::new(secret, b"ab", b"1", &[n; 64]);
        let ends = |one: &[u8], two: &[u8]| {
            let (a, b) = (run(one, 1), run(two, 2));
            let (ya, yb) = (a.share, b.share);
            (a.finish(&yb, true).unwrap(), b.finish(&ya, false).unwrap())
        };
        let (a, b) = ends(b"12345678", b"12345678");
        assert_eq!(a, b);
        let (a, b) = ends(b"12345678", b"12345679");
        assert_ne!(a, b);
    }

    #[test]
    fn useless_shares_are_refused() {
        // The neutral element, and bytes that are no element.
        for bad in [[0; 32], [0xff; 32]] {
            assert_eq!(Run::new(b"x", b"", b"", &[3; 64]).finish(&bad, true), Err(Invalid));
        }
    }
}
