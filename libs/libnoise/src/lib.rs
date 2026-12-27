//! Encrypted connections between two programs that know each other by keys:
//! `Noise_XX_25519_ChaChaPoly_SHA256` of the Noise Protocol Framework,
//! revision 34 (https://noiseprotocol.org/noise.html).
//!
//! Both sides prove their key, and nobody in between learns the keys or can
//! change a byte. Whether a key belongs to the right one is up to the caller.
//! Rules only: no network and no source of randomness in here.

#![cfg_attr(not(feature = "host"), no_std)]

extern crate alloc;

pub mod password;
pub mod stream;

use alloc::vec::Vec;

use libtls::crypto::{chacha20poly1305 as aead, hkdf, sha256::sha256, x25519};

pub type Key = [u8; 32];

const NAME: &[u8; 32] = b"Noise_XX_25519_ChaChaPoly_SHA256";
/// Longest message of the protocol, and what the proof in it takes.
pub const MESSAGE: usize = 65535;
pub const TAG: usize = 16;

/// The message was changed, came twice or in the wrong order, or is not for
/// us. The connection has to end.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Broken;

/// The key others know somebody by.
pub fn public(secret: &Key) -> Key {
    x25519::x25519_base(secret)
}

/// One direction: a key that never uses the same number twice.
struct Cipher {
    key: Key,
    next: u64,
}

impl Cipher {
    fn nonce(&mut self) -> Result<[u8; 12], Broken> {
        // The last number is reserved.
        if self.next == u64::MAX {
            return Err(Broken);
        }
        let mut nonce = [0; 12];
        nonce[4..].copy_from_slice(&self.next.to_le_bytes());
        self.next += 1;
        Ok(nonce)
    }

    fn seal(&mut self, with: &[u8], plain: &[u8]) -> Result<Vec<u8>, Broken> {
        if plain.len() > MESSAGE - TAG {
            return Err(Broken);
        }
        let nonce = self.nonce()?;
        let mut out = Vec::from(plain);
        let mut tag = [0; TAG];
        aead::encrypt(&self.key, &nonce, with, &mut out, &mut tag);
        out.extend(tag);
        Ok(out)
    }

    fn open(&mut self, with: &[u8], sealed: &[u8]) -> Result<Vec<u8>, Broken> {
        let (text, tag) = sealed.split_last_chunk::<TAG>().ok_or(Broken)?;
        if sealed.len() > MESSAGE {
            return Err(Broken);
        }
        let nonce = self.nonce()?;
        let mut out = Vec::from(text);
        if aead::decrypt(&self.key, &nonce, with, &mut out, tag) { Ok(out) } else { Err(Broken) }
    }
}

/// What both sides have agreed on so far.
struct Agreed {
    chain: Key,
    hash: Key,
    cipher: Option<Cipher>,
}

impl Agreed {
    fn note(&mut self, data: &[u8]) {
        let mut all = Vec::from(self.hash);
        all.extend(data);
        self.hash = sha256(&all);
    }

    fn keys(&self, secret: &[u8]) -> (Key, Key) {
        let mut out = [0; 64];
        hkdf::hkdf_expand_sha256(&hkdf::hkdf_extract_sha256(&self.chain, secret), &[], &mut out);
        let (mut a, mut b) = ([0; 32], [0; 32]);
        a.copy_from_slice(&out[..32]);
        b.copy_from_slice(&out[32..]);
        (a, b)
    }

    fn mix(&mut self, secret: &Key, public: &Key) -> Result<(), Broken> {
        let shared = x25519::x25519(secret, public);
        // Some keys lead to the same result for everybody.
        if shared.iter().fold(0, |all, b| all | b) == 0 {
            return Err(Broken);
        }
        let (chain, key) = self.keys(&shared);
        self.chain = chain;
        self.cipher = Some(Cipher { key, next: 0 });
        Ok(())
    }

    fn seal(&mut self, plain: &[u8]) -> Result<Vec<u8>, Broken> {
        let out = match &mut self.cipher {
            Some(c) => c.seal(&self.hash, plain)?,
            None => Vec::from(plain),
        };
        self.note(&out);
        Ok(out)
    }

    fn open(&mut self, data: &[u8]) -> Result<Vec<u8>, Broken> {
        let out = match &mut self.cipher {
            Some(c) => c.open(&self.hash, data)?,
            None => Vec::from(data),
        };
        self.note(data);
        Ok(out)
    }
}

/// The three messages at the beginning: the caller writes, reads and writes,
/// the other side reads, writes and reads.
pub struct Handshake {
    agreed: Agreed,
    calls: bool,
    step: u8,
    own: Key,
    /// Only for this connection, so old ones stay secret if a key gets lost.
    once: Key,
    their_once: Key,
    theirs: Option<Key>,
}

impl Handshake {
    /// `once` has to be new, strong random numbers for every connection.
    /// `about` is something both sides have to agree on, like a version.
    pub fn new(calls: bool, own: Key, once: Key, about: &[u8]) -> Self {
        let mut agreed = Agreed { chain: *NAME, hash: *NAME, cipher: None };
        agreed.note(about);
        Self { agreed, calls, step: 0, own, once, their_once: [0; 32], theirs: None }
    }

    /// Whether the next message has to be written by this side.
    pub fn writes(&self) -> bool {
        self.step < 3 && (self.step % 2 == 0) == self.calls
    }

    pub fn done(&self) -> bool {
        self.step == 3
    }

    /// The proven key of the other side, once it is known.
    pub fn theirs(&self) -> Option<&Key> {
        self.theirs.as_ref()
    }

    pub fn write(&mut self, payload: &[u8]) -> Result<Vec<u8>, Broken> {
        if !self.writes() {
            return Err(Broken);
        }
        let mut out = Vec::new();
        if self.step < 2 {
            let once = public(&self.once);
            self.agreed.note(&once);
            out.extend(once);
        }
        if self.step == 1 {
            self.agreed.mix(&self.once, &self.their_once)?;
        }
        if self.step > 0 {
            out.extend(self.agreed.seal(&public(&self.own))?);
            self.agreed.mix(&self.own, &self.their_once)?;
        }
        out.extend(self.agreed.seal(payload)?);
        self.step += 1;
        Ok(out)
    }

    pub fn read(&mut self, mut message: &[u8]) -> Result<Vec<u8>, Broken> {
        if self.writes() || self.done() || message.len() > MESSAGE {
            return Err(Broken);
        }
        let out = self.take(&mut message);
        // After a bad message nothing counts any more.
        self.step = if out.is_ok() { self.step + 1 } else { u8::MAX };
        out
    }

    fn take(&mut self, message: &mut &[u8]) -> Result<Vec<u8>, Broken> {
        if self.step < 2 {
            let (once, rest) = message.split_first_chunk::<32>().ok_or(Broken)?;
            *message = rest;
            self.their_once = *once;
            self.agreed.note(once);
        }
        if self.step == 1 {
            self.agreed.mix(&self.once, &self.their_once)?;
        }
        if self.step > 0 {
            let (key, rest) = message.split_at_checked(32 + TAG).ok_or(Broken)?;
            *message = rest;
            let key: Key = self.agreed.open(key)?.try_into().map_err(|_| Broken)?;
            self.agreed.mix(&self.once, &key)?;
            self.theirs = Some(key);
        }
        self.agreed.open(message)
    }

    /// The connection, after the third message.
    pub fn finish(self) -> Result<Channel, Broken> {
        let theirs = self.theirs.filter(|_| self.step == 3).ok_or(Broken)?;
        let (first, second) = self.agreed.keys(&[]);
        let (out, into) = if self.calls { (first, second) } else { (second, first) };
        Ok(Channel { out: Cipher { key: out, next: 0 }, into: Cipher { key: into, next: 0 }, theirs, hash: self.agreed.hash })
    }
}

/// Both directions of a connection whose sides know each other.
pub struct Channel {
    out: Cipher,
    into: Cipher,
    theirs: Key,
    hash: Key,
}

impl Channel {
    pub fn seal(&mut self, plain: &[u8]) -> Result<Vec<u8>, Broken> {
        self.out.seal(&[], plain)
    }

    /// Messages have to come in their order, each once.
    pub fn open(&mut self, sealed: &[u8]) -> Result<Vec<u8>, Broken> {
        self.into.open(&[], sealed)
    }

    pub fn theirs(&self) -> &Key {
        &self.theirs
    }

    /// The same on both sides and in no other connection.
    pub fn hash(&self) -> &Key {
        &self.hash
    }
}
