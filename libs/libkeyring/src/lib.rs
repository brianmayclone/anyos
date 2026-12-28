#![cfg_attr(not(feature = "host"), no_std)]
extern crate alloc;

use alloc::{format, string::String, vec::Vec};
use core::sync::atomic::{AtomicU32, Ordering};

pub mod records;

const PIPE: &str = "keyringd";
static SEQ: AtomicU32 = AtomicU32::new(1);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Unavailable,
    Denied,
    NotFound,
    Invalid,
    Protocol,
    /// The disk refused to read or change something, perhaps only for now.
    /// Never take this for `NotFound`: a new record would replace the old one.
    Failed,
    /// The record is there, but nobody can ever read it again. A new one may
    /// take its place; the service keeps the damaged one.
    Damaged,
}

pub struct Keyring { req: u32, reply: u32, reply_name: String }

impl Keyring {
    pub fn connect() -> Result<Self, Error> {
        let req = anyos_std::ipc::pipe_open(PIPE);
        if req == 0 || req == u32::MAX { return Err(Error::Unavailable); }
        let tid = current_tid();
        let reply_name = format!("keyring-{}-{}", tid, SEQ.fetch_add(1, Ordering::Relaxed));
        let reply = anyos_std::ipc::pipe_create(&reply_name);
        if reply == 0 || reply == u32::MAX { return Err(Error::Unavailable); }
        Ok(Self { req, reply, reply_name })
    }

    /// `Error::Failed` if the service cannot read its key: then it knows no
    /// password at all.
    pub fn state(&mut self) -> Result<(), Error> {
        let response = self.request("STATE")?;
        if response == "OK" { Ok(()) } else { Err(map_error(&response)) }
    }

    pub fn store(&mut self, name: &str, secret: &[u8]) -> Result<(), Error> {
        validate_name(name)?;
        if secret.len() > 16 * 1024 { return Err(Error::Invalid); }
        let response = self.request(&format!("PUT\t{}\t{}", name, hex(secret)))?;
        if response == "OK" { Ok(()) } else { Err(map_error(&response)) }
    }

    pub fn load(&mut self, name: &str) -> Result<Vec<u8>, Error> {
        validate_name(name)?;
        let response = self.request(&format!("GET\t{}", name))?;
        if let Some(value) = response.strip_prefix("OK\t") { unhex(value) }
        else { Err(map_error(&response)) }
    }

    pub fn delete(&mut self, name: &str) -> Result<(), Error> {
        validate_name(name)?;
        let response = self.request(&format!("DEL\t{}", name))?;
        if response == "OK" || response == "ERR\tnot_found" { Ok(()) }
        else { Err(map_error(&response)) }
    }

    /// The names of this application's records that begin like this, without
    /// that beginning.
    pub fn names(&mut self, prefix: &str) -> Result<Vec<String>, Error> {
        validate_name(prefix)?;
        let response = self.request(&format!("NAMES\t{}", prefix))?;
        let mut fields = response.split('\t');
        if fields.next() != Some("OK") {
            return Err(map_error(&response));
        }
        Ok(fields.map(String::from).collect())
    }

    /// Store a secret in another application's namespace. keyringd permits
    /// this only to callers with the kernel SYSTEM capability.
    pub fn store_for(&mut self, application: &str, name: &str, secret: &[u8]) -> Result<(), Error> {
        validate_name(application)?;
        validate_name(name)?;
        if secret.len() > 16 * 1024 { return Err(Error::Invalid); }
        let response = self.request(&format!("PUT_FOR\t{}\t{}\t{}", application, name, hex(secret)))?;
        if response == "OK" { Ok(()) } else { Err(map_error(&response)) }
    }

    /// Trust one certificate of a server until a time in seconds since 1970, 0
    /// for always. Only the dialog of the system and Settings may do this.
    pub fn trust_certificate(&mut self, host: &str, sha256: &str, until: i64) -> Result<(), Error> {
        self.change(&format!("TRUST\t{}\t{}\t{}", field(host)?, field(sha256)?, until))
    }

    /// Remove every exception of a server.
    pub fn forget_certificate(&mut self, host: &str) -> Result<(), Error> {
        self.change(&format!("UNTRUST\t{}", field(host)?))
    }

    /// All exceptions of this user.
    pub fn trusted_certificates(&mut self) -> Result<Vec<TrustedCertificate>, Error> {
        let response = self.request("TRUSTLIST")?;
        let mut fields = response.split('\t');
        if fields.next() != Some("OK") {
            return Err(map_error(&response));
        }
        fields
            .map(|entry| {
                let mut parts = entry.split(' ');
                Some(TrustedCertificate {
                    host: parts.next()?.into(),
                    sha256: parts.next()?.into(),
                    until: parts.next()?.parse().ok()?,
                })
            })
            .collect::<Option<_>>()
            .ok_or(Error::Protocol)
    }

    /// Trust an authority for this user. `der` comes from `libtls::authority`.
    /// Only the dialog of the system (`certdialog`) may do this.
    pub fn add_authority(&mut self, der: &[u8]) -> Result<(), Error> {
        self.change(&format!("ROOTADD\t{}", hex(der)))
    }

    pub fn remove_authority(&mut self, der: &[u8]) -> Result<(), Error> {
        self.change(&format!("ROOTDEL\t{}", hex(der)))
    }

    /// The authorities that this user added, as DER.
    pub fn authorities(&mut self) -> Result<Vec<Vec<u8>>, Error> {
        let answer = self.request("ROOTS")?;
        if answer.split('\t').next() != Some("OK") {
            return Err(map_error(&answer));
        }
        answer.split('\t').skip(1).map(unhex).collect()
    }

    fn change(&mut self, command: &str) -> Result<(), Error> {
        let response = self.request(command)?;
        if response == "OK" { Ok(()) } else { Err(map_error(&response)) }
    }

    fn request(&mut self, command: &str) -> Result<String, Error> {
        let tid = current_tid();
        let line = format!("{}\t{}\t{}\n", tid, self.reply_name, command);
        let deadline = anyos_std::sys::uptime_ms().wrapping_add(5_000);
        let mut left = line.as_bytes();
        while !left.is_empty() {
            // Zero: the pipe is full, or somebody is in the middle of a request.
            match anyos_std::ipc::pipe_write(self.req, left) {
                u32::MAX => return Err(Error::Unavailable),
                0 if anyos_std::sys::uptime_ms().wrapping_sub(deadline) < 0x8000_0000 => return Err(Error::Unavailable),
                0 => { anyos_std::process::sleep(2); }
                n => left = left.get(n as usize..).unwrap_or(&[]),
            }
        }
        let mut data = Vec::new();
        loop {
            let mut buf = [0u8; 512];
            let n = anyos_std::ipc::pipe_read(self.reply, &mut buf);
            if n != 0 && n != u32::MAX {
                data.extend_from_slice(&buf[..n as usize]);
                if let Some(pos) = data.iter().position(|b| *b == b'\n') {
                    return core::str::from_utf8(&data[..pos]).map(String::from).map_err(|_| Error::Protocol);
                }
            }
            if anyos_std::sys::uptime_ms().wrapping_sub(deadline) < 0x8000_0000 { return Err(Error::Unavailable); }
            anyos_std::process::sleep(2);
        }
    }
}

impl Drop for Keyring { fn drop(&mut self) { let _ = anyos_std::ipc::pipe_close(self.reply); } }

/// The keyring for `records`. Connected per request: few programs use it, and rarely.
pub struct System;

impl records::Records for System {
    fn names(&mut self, prefix: &str) -> Result<Vec<String>, records::Failed> {
        Keyring::connect().and_then(|mut k| k.names(prefix)).map_err(|_| records::Failed)
    }

    fn number(&mut self) -> u32 {
        let mut number = [0; 4];
        anyos_std::sys::random(&mut number);
        u32::from_le_bytes(number)
    }

    fn load(&mut self, name: &str) -> Result<Option<Vec<u8>>, records::Failed> {
        match Keyring::connect().and_then(|mut k| k.load(name)) {
            Ok(data) => Ok(Some(data)),
            // One damaged record must not lock the others.
            Err(Error::NotFound | Error::Damaged) => Ok(None),
            Err(_) => Err(records::Failed),
        }
    }

    fn store(&mut self, name: &str, data: &[u8]) -> Result<(), records::Failed> {
        Keyring::connect().and_then(|mut k| k.store(name, data)).map_err(|_| records::Failed)
    }

    fn delete(&mut self, name: &str) -> Result<(), records::Failed> {
        Keyring::connect().and_then(|mut k| k.delete(name)).map_err(|_| records::Failed)
    }
}

/// The certificate of a server that the user trusts although the check
/// refused it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrustedCertificate {
    pub host: String,
    pub sha256: String,
    /// Seconds since 1970, 0 for always.
    pub until: i64,
}

fn field(text: &str) -> Result<&str, Error> {
    if text.is_empty() || text.chars().any(char::is_control) { Err(Error::Invalid) } else { Ok(text) }
}

fn validate_name(name: &str) -> Result<(), Error> {
    if name.is_empty() || name.len() > 128 || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-/".contains(&b)) { Err(Error::Invalid) } else { Ok(()) }
}
fn map_error(s: &str) -> Error { if s.contains("not_found") { Error::NotFound } else if s.contains("forbidden") { Error::Denied } else if s == "ERR\tio" { Error::Failed } else if s == "ERR\tdamaged" { Error::Damaged } else { Error::Protocol } }
fn hex(data: &[u8]) -> String { const H: &[u8;16]=b"0123456789abcdef"; let mut s=String::with_capacity(data.len()*2); for &b in data { s.push(H[(b>>4) as usize] as char); s.push(H[(b&15) as usize] as char); } s }
fn unhex(s: &str) -> Result<Vec<u8>, Error> { if s.len()%2 != 0 { return Err(Error::Protocol); } let mut out=Vec::with_capacity(s.len()/2); for p in s.as_bytes().chunks_exact(2) { let h=nyb(p[0])?; let l=nyb(p[1])?; out.push(h<<4|l); } Ok(out) }
fn nyb(b:u8)->Result<u8,Error>{match b{b'0'..=b'9'=>Ok(b-b'0'),b'a'..=b'f'=>Ok(b-b'a'+10),b'A'..=b'F'=>Ok(b-b'A'+10),_=>Err(Error::Protocol)}}
#[cfg(not(feature = "host"))]
fn current_tid() -> u32 { libsyscall::get_tid() }
#[cfg(feature = "host")]
fn current_tid() -> u32 { 1 }

