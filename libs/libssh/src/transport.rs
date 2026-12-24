//! Packets and key exchange (RFC 4253, RFC 8731, strict key exchange of
//! OpenSSH).

use crate::cipher::{Cipher, CHACHA, GCM};
use crate::wire::{Put, Reader};
use crate::{keys, wipe, Error, Random};
use alloc::string::String;
use alloc::vec::Vec;
use libtls::crypto::{sha256::sha256, x25519};

const VERSION: &str = "SSH-2.0-anyOS_1";
const KEX: [&str; 2] = ["curve25519-sha256", "curve25519-sha256@libssh.org"];
const STRICT_CLIENT: &str = "kex-strict-c-v00@openssh.com";
const STRICT_SERVER: &str = "kex-strict-s-v00@openssh.com";
const HOST_KEYS: [&str; 4] = [keys::ED25519, keys::ECDSA, "rsa-sha2-512", "rsa-sha2-256"];
/// New keys after this many bytes or packets in one direction.
const REKEY_BYTES: u64 = 1 << 30;
const REKEY_PACKETS: u32 = 1 << 30;

const DISCONNECT: u8 = 1;
const IGNORE: u8 = 2;
const UNIMPLEMENTED: u8 = 3;
const DEBUG: u8 = 4;
const EXT_INFO: u8 = 7;
const KEXINIT: u8 = 20;
const NEWKEYS: u8 = 21;
const ECDH_INIT: u8 = 30;
const ECDH_REPLY: u8 = 31;

struct Direction {
    cipher: Cipher,
    seq: u32,
    bytes: u64,
    packets: u32,
}

impl Direction {
    fn new() -> Self {
        Self { cipher: Cipher::None, seq: 0, bytes: 0, packets: 0 }
    }

    fn count(&mut self, bytes: usize) {
        self.seq = self.seq.wrapping_add(1);
        self.packets += 1;
        self.bytes += bytes as u64;
    }

    fn change(&mut self, cipher: Cipher, strict: bool) {
        *self = Self { cipher, seq: if strict { 0 } else { self.seq }, bytes: 0, packets: 0 };
    }

    fn worn(&self) -> bool {
        self.bytes >= REKEY_BYTES || self.packets >= REKEY_PACKETS
    }
}

/// Methods both sides agreed on.
#[derive(Clone)]
struct Chosen {
    host_key: &'static str,
    cipher_out: &'static str,
    cipher_in: &'static str,
}

enum Kex {
    /// No key exchange is running.
    Idle,
    /// Our KEXINIT is out.
    Started(Vec<u8>),
    /// Our public key is out.
    Waiting { ours: Vec<u8>, theirs: Vec<u8>, private: [u8; 32], chosen: Chosen, skip: bool },
    /// The host key is new and the program has to accept it.
    Asking { out: Cipher, incoming: Cipher },
    /// Our direction uses the new keys, the other one not yet.
    Finishing(Cipher),
}

pub(crate) enum Packet {
    /// The server proved to own this key. It goes on after
    /// [`Transport::accept`].
    HostKey(Vec<u8>),
    Payload(Vec<u8>),
}

pub(crate) struct Transport {
    random: Random,
    host_keys: Vec<&'static str>,
    input: Vec<u8>,
    at: usize,
    pub output: Vec<u8>,
    version: Option<Vec<u8>>,
    preamble: usize,
    out: Direction,
    incoming: Direction,
    kex: Kex,
    /// Other packets wait here while keys are exchanged.
    held: Vec<Vec<u8>>,
    pub session: Option<[u8; 32]>,
    host_key: Vec<u8>,
    strict: bool,
    /// Something else came before the first KEXINIT.
    early: bool,
}

impl Transport {
    /// `known` are the kinds of host keys to ask for first.
    pub fn new(random: Random, known: &[String]) -> Self {
        let mut host_keys = HOST_KEYS.to_vec();
        let first = |method: &&str| {
            let kind = if method.starts_with("rsa-") { keys::RSA } else { *method };
            !known.iter().any(|known| known == kind)
        };
        host_keys.sort_by_key(first);
        let mut output = VERSION.as_bytes().to_vec();
        output.extend_from_slice(b"\r\n");
        Self {
            random,
            host_keys,
            input: Vec::new(),
            at: 0,
            output,
            version: None,
            preamble: 0,
            out: Direction::new(),
            incoming: Direction::new(),
            kex: Kex::Idle,
            held: Vec::new(),
            session: None,
            host_key: Vec::new(),
            strict: false,
            early: false,
        }
    }

    pub fn feed(&mut self, data: &[u8]) {
        self.input.extend_from_slice(data);
    }

    /// Whether the first keys are in use.
    pub fn ready(&self) -> bool {
        !matches!(self.out.cipher, Cipher::None)
    }

    pub fn send(&mut self, payload: Vec<u8>) -> Result<(), Error> {
        if !matches!(self.kex, Kex::Idle | Kex::Finishing(_)) || !self.ready() {
            self.held.push(payload);
            return Ok(());
        }
        self.seal(&payload)?;
        if self.out.worn() && matches!(self.kex, Kex::Idle) {
            self.start()?;
        }
        Ok(())
    }

    fn seal(&mut self, payload: &[u8]) -> Result<(), Error> {
        let before = self.output.len();
        self.out.cipher.seal(self.out.seq, payload, self.random, &mut self.output)?;
        self.out.count(self.output.len() - before);
        Ok(())
    }

    /// The next packet for the layers above, `None` if more input is needed.
    pub fn next(&mut self) -> Result<Option<Packet>, Error> {
        if self.version.is_none() && !self.read_version()? {
            return Ok(None);
        }
        loop {
            if matches!(self.kex, Kex::Asking { .. }) {
                return Ok(None);
            }
            let opened = self.incoming.cipher.open(self.incoming.seq, &mut self.input[self.at..])?;
            let Some((payload, used)) = opened else {
                self.input.drain(..self.at);
                self.at = 0;
                return Ok(None);
            };
            self.at += used;
            self.incoming.count(used);
            if let Some(packet) = self.handle(payload)? {
                return Ok(Some(packet));
            }
            if self.incoming.worn() && matches!(self.kex, Kex::Idle) {
                self.start()?;
            }
        }
    }

    fn read_version(&mut self) -> Result<bool, Error> {
        // A server may send other lines first.
        while let Some(end) = self.input[self.at..].iter().position(|byte| *byte == b'\n') {
            let line = &self.input[self.at..self.at + end];
            let line = line.strip_suffix(b"\r").unwrap_or(line).to_vec();
            self.at += end + 1;
            self.preamble += end + 1;
            if line.starts_with(b"SSH-") {
                if !line.starts_with(b"SSH-2.0-") && !line.starts_with(b"SSH-1.99-") {
                    return Err(Error::NoCommon("protocol version"));
                }
                if line.len() > 253 {
                    return Err(Error::Protocol("version line"));
                }
                self.version = Some(line);
                return Ok(true);
            }
        }
        if self.preamble + self.input.len() - self.at > 16 * 1024 {
            return Err(Error::Protocol("no SSH server"));
        }
        Ok(false)
    }

    fn handle(&mut self, payload: Vec<u8>) -> Result<Option<Packet>, Error> {
        let kind = *payload.first().ok_or(Error::Protocol("empty packet"))?;
        let first = self.session.is_none();
        if kind == DISCONNECT {
            let mut reader = Reader(&payload[1..]);
            reader.u32();
            return Err(Error::Disconnected(crate::client::readable(reader.string().unwrap_or(b""))));
        }
        if first && self.strict && !matches!(kind, ECDH_REPLY | NEWKEYS) {
            return Err(Error::Protocol("packet during the key exchange"));
        }
        match kind {
            IGNORE | UNIMPLEMENTED | DEBUG => {
                self.early |= first;
                Ok(None)
            }
            EXT_INFO if !first => Ok(None),
            KEXINIT => {
                self.agree(payload)?;
                Ok(None)
            }
            ECDH_REPLY => self.reply(&payload),
            NEWKEYS => {
                let Kex::Finishing(cipher) = core::mem::replace(&mut self.kex, Kex::Idle) else {
                    return Err(Error::Protocol("new keys without a key exchange"));
                };
                self.incoming.change(cipher, self.strict);
                Ok(None)
            }
            0..=5 | 7..=49 => Err(Error::Protocol("unknown packet")),
            // Before the first keys nothing may be taken as genuine.
            _ if matches!(self.incoming.cipher, Cipher::None) => Err(Error::Protocol("packet before the keys")),
            // The server finishes its key exchange before it sends more.
            _ if !matches!(self.kex, Kex::Idle | Kex::Started(_)) => Err(Error::Protocol("packet during the key exchange")),
            _ => Ok(Some(Packet::Payload(payload))),
        }
    }

    /// Sends our list of methods.
    fn start(&mut self) -> Result<(), Error> {
        self.start_with(&[CHACHA, GCM])
    }

    fn start_with(&mut self, ciphers: &[&str]) -> Result<(), Error> {
        let mut init = alloc::vec![KEXINIT];
        init.resize(17, 0);
        if !(self.random)(&mut init[1..]) {
            return Err(Error::Random);
        }
        let mut kex = KEX.to_vec();
        if self.session.is_none() {
            kex.push(STRICT_CLIENT);
        }
        let ciphers = ciphers.join(",");
        let macs = "hmac-sha2-256";
        for list in [&kex.join(",")[..], &self.host_keys.join(","), &ciphers, &ciphers, macs, macs, "none", "none", "", ""] {
            init.put_string(list.as_bytes());
        }
        init.push(0);
        init.put_u32(0);
        self.seal(&init)?;
        self.kex = Kex::Started(init);
        Ok(())
    }

    /// Takes the server's list of methods and sends our public key.
    fn agree(&mut self, theirs: Vec<u8>) -> Result<(), Error> {
        let broken = Error::Protocol("list of methods");
        let mut reader = Reader(&theirs[1..]);
        reader.bytes(16).ok_or(broken.clone())?;
        let mut lists = [""; 10];
        for list in &mut lists {
            *list = reader.text().ok_or(broken.clone())?;
        }
        let guessed = reader.bool().ok_or(broken)?;
        let has = |list: &str, method: &str| list.split(',').any(|entry| entry == method);

        if self.session.is_none() && matches!(self.kex, Kex::Idle) {
            self.strict = has(lists[0], STRICT_SERVER);
            if self.strict && self.early {
                return Err(Error::Protocol("packet before the key exchange"));
            }
        }
        if matches!(self.kex, Kex::Idle) {
            // Without the strict key exchange, someone on the way could remove
            // the first packets of ChaCha20-Poly1305 unnoticed.
            let safe = self.strict || !has(lists[2], GCM) || !has(lists[3], GCM);
            self.start_with(if safe { &[CHACHA, GCM] } else { &[GCM] })?;
        }
        let Kex::Started(ours) = core::mem::replace(&mut self.kex, Kex::Idle) else {
            return Err(Error::Protocol("second list of methods"));
        };
        let offered = |index: usize| {
            let mut reader = Reader(&ours[17..]);
            for _ in 0..index {
                reader.string();
            }
            reader.text().unwrap_or("")
        };
        let choose = |index: usize, all: &[&'static str], what| {
            offered(index)
                .split(',')
                .find(|method| has(lists[index], method) && all.contains(method))
                .and_then(|method| all.iter().find(|entry| **entry == method))
                .copied()
                .ok_or(Error::NoCommon(what))
        };
        choose(0, &KEX, "key exchange")?;
        let chosen = Chosen {
            host_key: choose(1, &HOST_KEYS, "host key")?,
            cipher_out: choose(2, &[CHACHA, GCM], "encryption")?,
            cipher_in: choose(3, &[CHACHA, GCM], "encryption")?,
        };
        if !has(lists[6], "none") || !has(lists[7], "none") {
            return Err(Error::NoCommon("no compression"));
        }
        let start = |list: &str| -> String { list.split(',').next().unwrap_or("").into() };
        let skip = guessed && (0..2).any(|index| start(lists[index]) != start(offered(index)));

        let mut private = [0; 32];
        if !(self.random)(&mut private) {
            return Err(Error::Random);
        }
        let mut init = alloc::vec![ECDH_INIT];
        init.put_string(&x25519::x25519_base(&private));
        self.seal(&init)?;
        self.kex = Kex::Waiting { ours, theirs, private, chosen, skip };
        Ok(())
    }

    /// Checks the server's answer and derives the keys.
    fn reply(&mut self, payload: &[u8]) -> Result<Option<Packet>, Error> {
        let (ours, theirs, mut private, chosen) = match core::mem::replace(&mut self.kex, Kex::Idle) {
            Kex::Waiting { ours, theirs, private, chosen, skip: true } => {
                self.kex = Kex::Waiting { ours, theirs, private, chosen, skip: false };
                return Ok(None);
            }
            Kex::Waiting { ours, theirs, private, chosen, .. } => (ours, theirs, private, chosen),
            _ => return Err(Error::Protocol("answer without a key exchange")),
        };
        let mut reader = Reader(&payload[1..]);
        let mut field = || reader.string().ok_or(Error::Protocol("answer to the key exchange"));
        let (host_key, their_public, signature) = (field()?, field()?, field()?);
        let point: &[u8; 32] = their_public.try_into().map_err(|_| Error::Protocol("public key"))?;
        let public = x25519::x25519_base(&private);
        let mut shared = x25519::x25519(&private, point);
        wipe(&mut private);
        if shared.iter().fold(0, |all, byte| all | byte) == 0 {
            return Err(Error::Protocol("public key"));
        }
        let mut secret = Vec::with_capacity(40);
        secret.put_mpint(&shared);
        wipe(&mut shared);

        let mut text = Vec::new();
        text.put_string(VERSION.as_bytes());
        text.put_string(self.version.as_deref().unwrap_or(b""));
        text.put_string(&ours);
        text.put_string(&theirs);
        text.put_string(host_key);
        text.put_string(&public);
        text.put_string(their_public);
        text.extend_from_slice(&secret);
        let hash = sha256(&text);
        wipe(&mut text);
        if !keys::verify(chosen.host_key, host_key, &hash, signature) {
            return Err(Error::HostKey);
        }
        let first = self.session.is_none();
        if !first && self.host_key != host_key {
            return Err(Error::HostKey);
        }
        let session = *self.session.get_or_insert(hash);
        let cipher = |name: &'static str, letters: [u8; 2]| {
            let (key, nonce) = Cipher::sizes(name);
            let mut key = derive(&secret, &hash, letters[0], &session, key);
            let nonce = derive(&secret, &hash, letters[1], &session, nonce);
            let cipher = Cipher::new(name, &key, &nonce);
            wipe(&mut key);
            cipher.ok_or(Error::Protocol("key length"))
        };
        let out = cipher(chosen.cipher_out, [b'C', b'A'])?;
        let incoming = cipher(chosen.cipher_in, [b'D', b'B'])?;
        wipe(&mut secret);
        self.kex = Kex::Asking { out, incoming };
        if first {
            self.host_key = host_key.to_vec();
            return Ok(Some(Packet::HostKey(host_key.to_vec())));
        }
        self.accept()?;
        Ok(None)
    }

    /// Uses the new keys.
    pub fn accept(&mut self) -> Result<(), Error> {
        let Kex::Asking { out, incoming } = core::mem::replace(&mut self.kex, Kex::Idle) else {
            return Ok(());
        };
        self.seal(&[NEWKEYS])?;
        self.out.change(out, self.strict);
        self.kex = Kex::Finishing(incoming);
        for payload in core::mem::take(&mut self.held) {
            self.seal(&payload)?;
        }
        Ok(())
    }

    /// Asks for new keys before they are worn, for tests.
    #[doc(hidden)]
    pub fn rekey(&mut self) -> Result<(), Error> {
        if matches!(self.kex, Kex::Idle) && self.ready() { self.start() } else { Ok(()) }
    }

    pub fn waiting(&self) -> usize {
        self.output.len() + self.held.iter().map(Vec::len).sum::<usize>()
    }
}

fn derive(secret: &[u8], hash: &[u8], letter: u8, session: &[u8], length: usize) -> Vec<u8> {
    let mut key: Vec<u8> = Vec::with_capacity(96);
    while key.len() < length {
        let mut text = [secret, hash].concat();
        if key.is_empty() {
            text.push(letter);
            text.extend_from_slice(session);
        } else {
            text.extend_from_slice(&key);
        }
        key.extend_from_slice(&sha256(&text));
        wipe(&mut text);
    }
    key.truncate(length);
    key
}
