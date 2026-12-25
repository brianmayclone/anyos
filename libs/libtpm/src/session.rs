//! Sessions: how a guest proves that it knows a password or meets a policy,
//! and how single parameters travel encrypted. See part 1, 19.
use crate::codes::{handle, rc, Rc};
use crate::crypto::{cfb, digest_size, hmac, kdfa};
use crate::public::Symmetric;
use crate::wire::{Put, Reader};
use alloc::{vec, vec::Vec};

pub(crate) const MAX_ACTIVE: usize = 64;
pub(crate) const MAX_LOADED: usize = 16;

/// Bits that a guest sets for one use of a session.
pub(crate) mod flag {
    pub const CONTINUE: u8 = 1;
    pub const AUDIT_EXCLUSIVE: u8 = 1 << 1;
    pub const AUDIT_RESET: u8 = 1 << 2;
    pub const DECRYPT: u8 = 1 << 5;
    pub const ENCRYPT: u8 = 1 << 6;
    pub const AUDIT: u8 = 1 << 7;
    pub const RESERVED: u8 = 0x18;
}

/// The conditions that a policy has collected so far.
#[derive(Clone, Default, PartialEq, Eq)]
pub(crate) struct Policy {
    pub digest: Vec<u8>,
    pub command: Option<u32>,
    /// Exactly these parameters, these objects or this template.
    pub parameters: Vec<u8>,
    pub names: Vec<u8>,
    pub template: Vec<u8>,
    /// The password belongs into the HMAC or is sent as it is.
    pub auth_value: bool,
    pub password: bool,
    pub locality: u8,
    /// The state of the registers when they were compared.
    pub registers: Option<u32>,
    pub written: Option<bool>,
    /// Milliseconds of the clock at which the session ends, or 0.
    pub expires: u64,
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Session {
    pub policy: Option<Policy>,
    /// Only calculates a digest and opens nothing.
    pub trial: bool,
    pub hash: u16,
    pub symmetric: Symmetric,
    pub nonce: Vec<u8>,
    pub key: Vec<u8>,
    /// Name and password of the entity that the session was made for.
    pub bound: Vec<u8>,
    pub started: u64,
}

impl Session {
    pub fn bind_value(name: &[u8], auth: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        out.sized(name).sized(auth);
        out
    }

    /// Forgets what a policy collected.
    pub fn restart(&mut self) {
        if let Some(policy) = &mut self.policy {
            *policy = Policy { digest: vec![0; digest_size(self.hash)], ..Default::default() };
        }
    }

    pub fn proof(&self, auth: &[u8], digest: &[u8], nonces: &[&[u8]], flags: u8) -> Vec<u8> {
        let key = [&self.key[..], auth].concat();
        let mut parts = vec![digest];
        parts.extend_from_slice(nonces);
        let flags = [flags];
        parts.push(&flags);
        hmac(self.hash, &key, &parts)
    }

    /// Encrypts or decrypts the first parameter of a command or an answer.
    pub fn conceal(&self, encrypt: bool, auth: &[u8], newer: &[u8], older: &[u8], data: &mut [u8]) -> Rc<()> {
        if self.symmetric.bits == 0 {
            return Err(rc::SYMMETRIC);
        }
        let secret = [&self.key[..], auth].concat();
        let size = self.symmetric.bytes();
        let both = kdfa(self.hash, &secret, "CFB", newer, older, (size + 16) * 8);
        cfb(encrypt, &both[..size], &both[size..], data)
    }

    pub fn write(&self, out: &mut Vec<u8>) {
        out.u8(self.trial as u8).u16(self.hash).u16(self.symmetric.bits).sized(&self.nonce);
        out.sized(&self.key).sized(&self.bound).u64(self.started).u8(self.policy.is_some() as u8);
        if let Some(policy) = &self.policy {
            out.sized(&policy.digest).u32(policy.command.unwrap_or(0));
            out.sized(&policy.parameters).sized(&policy.names).sized(&policy.template);
            out.u8(policy.auth_value as u8).u8(policy.password as u8).u8(policy.locality);
            out.u8(policy.registers.is_some() as u8).u32(policy.registers.unwrap_or(0));
            out.u8(policy.written.map_or(2, |written| written as u8)).u64(policy.expires);
        }
    }

    pub fn read(r: &mut Reader) -> Rc<Self> {
        let mut session = Self {
            trial: r.flag()?,
            hash: r.u16()?,
            symmetric: Symmetric { bits: r.u16()? },
            nonce: r.sized()?.to_vec(),
            key: r.sized()?.to_vec(),
            bound: r.sized()?.to_vec(),
            started: r.u64()?,
            policy: None,
        };
        if r.flag()? {
            let digest = r.sized()?.to_vec();
            let command = Some(r.u32()?).filter(|code| *code != 0);
            let (parameters, names) = (r.sized()?.to_vec(), r.sized()?.to_vec());
            let template = r.sized()?.to_vec();
            let (auth_value, password, locality) = (r.flag()?, r.flag()?, r.u8()?);
            let (known, changes) = (r.flag()?, r.u32()?);
            let written = [Some(false), Some(true)].get(r.u8()? as usize).copied().flatten();
            session.policy = Some(Policy {
                digest,
                command,
                parameters,
                names,
                template,
                auth_value,
                password,
                locality,
                registers: known.then_some(changes),
                written,
                expires: r.u64()?,
            });
        }
        Ok(session)
    }
}

/// One entry of the list of sessions in a command.
pub(crate) struct Use {
    pub handle: u32,
    pub nonce: Vec<u8>,
    pub flags: u8,
    pub proof: Vec<u8>,
    /// The password of the entity that this session opens, if it opens one.
    pub auth: Option<Vec<u8>>,
    /// Whether that password belongs into the HMAC of the answer.
    pub keyed: bool,
}

impl Use {
    /// At most three entries that fill the list completely.
    pub fn read_list(r: &mut Reader) -> Rc<Vec<Self>> {
        let size = r.u32()? as usize;
        let mut list = Reader(r.bytes(size).map_err(|_| rc::AUTHSIZE)?);
        let mut uses: Vec<Self> = Vec::new();
        while !list.0.is_empty() {
            if uses.len() == 3 {
                return Err(rc::AUTHSIZE);
            }
            let entry = Self {
                handle: list.u32()?,
                nonce: list.limited(64)?,
                flags: list.u8()?,
                proof: list.limited(64)?,
                auth: None,
                keyed: false,
            };
            if entry.flags & flag::RESERVED != 0 {
                return Err(rc::ATTRIBUTES);
            }
            let twice = |other: &Self| other.handle == entry.handle;
            if entry.handle != handle::PASSWORD && uses.iter().any(twice) {
                return Err(rc::HANDLE);
            }
            uses.push(entry);
        }
        if uses.is_empty() { Err(rc::AUTHSIZE) } else { Ok(uses) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codes::alg;

    #[test]
    fn sessions_survive_being_saved() {
        let policy = Policy {
            digest: vec![1; 32],
            command: Some(0x15e),
            names: vec![2; 32],
            password: true,
            locality: 3,
            registers: Some(9),
            written: Some(false),
            expires: 77,
            ..Default::default()
        };
        let mut session = Session {
            policy: Some(policy),
            trial: false,
            hash: alg::SHA256,
            symmetric: Symmetric { bits: 128 },
            nonce: vec![3; 32],
            key: vec![4; 32],
            bound: vec![5; 40],
            started: 6,
        };
        let mut bytes = Vec::new();
        session.write(&mut bytes);
        assert!(Session::read(&mut Reader(&bytes)).unwrap() == session);
        for len in 0..bytes.len() {
            assert!(Session::read(&mut Reader(&bytes[..len])).is_err());
        }
        session.restart();
        assert!(session.policy.unwrap() == Policy { digest: vec![0; 32], ..Default::default() });
    }

    #[test]
    fn parameters_can_be_hidden() {
        let session = Session {
            policy: None,
            trial: false,
            hash: alg::SHA256,
            symmetric: Symmetric { bits: 128 },
            nonce: vec![],
            key: vec![1; 32],
            bound: vec![],
            started: 0,
        };
        let mut data = b"password".to_vec();
        session.conceal(true, b"a", b"new", b"old", &mut data).unwrap();
        assert_ne!(data, b"password");
        session.conceal(false, b"a", b"new", b"old", &mut data).unwrap();
        assert_eq!(data, b"password");
    }

    #[test]
    fn broken_lists_are_refused() {
        let one = [&[0x40, 0, 0, 9, 0, 0, 1, 0, 0][..]].concat();
        let list = |entries: &[u8], size: u32| {
            let bytes = [&size.to_be_bytes()[..], entries].concat();
            Use::read_list(&mut Reader(&bytes)).map(|uses| uses.len())
        };
        assert_eq!(list(&one, 9), Ok(1));
        assert_eq!(list(&one.repeat(3), 27), Ok(3));
        assert_eq!(list(&one.repeat(4), 36), Err(rc::AUTHSIZE));
        assert_eq!(list(&one, 10), Err(rc::AUTHSIZE));
        assert_eq!(list(&one, 8), Err(rc::INSUFFICIENT));
        assert_eq!(list(&[], 0), Err(rc::AUTHSIZE));
    }
}
