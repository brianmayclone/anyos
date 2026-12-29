//! The way in. Both sides prove their keys, the guest shows that it knows the
//! password, and only then the game hears of it. Handles bytes only.

use alloc::string::String;
use alloc::vec::Vec;

use libnoise::password;
use libnoise::stream::{Stream, Wrong};

use super::access::{Access, Ip, Key, No};
use super::rules::Secret;

/// Said by both sides at first, with the version. Changes of the gate itself
/// take another letter at the end.
const GREETING: &[u8; 6] = b"FORG\x00A";
/// Seconds to get through the gate.
const PATIENCE: f32 = 12.0;
const NAME: usize = 20;
const TITLE: usize = 40;

fn greeting(version: u16) -> Vec<u8> {
    let mut out = Vec::from(GREETING);
    out.extend(version.to_le_bytes());
    out
}

/// Keep the two version bytes together, even across a TCP read boundary.
/// The stream reports the first differing byte, but the update message
/// needs the complete number. Always pass the original bytes to the stream.
#[derive(Default)]
struct Greeting {
    heard: Vec<u8>,
}

impl Greeting {
    fn receive(&mut self, stream: &mut Stream, bytes: &[u8], version: u16) -> Result<Vec<u8>, Failed> {
        let needed = GREETING.len() + 2 - self.heard.len();
        if needed == 0 {
            return stream.receive(bytes).map_err(|_| Failed::Broken);
        }
        let take = needed.min(bytes.len());
        self.heard.extend_from_slice(&bytes[..take]);
        if !self.heard.starts_with(GREETING) && !GREETING.starts_with(&self.heard) {
            return Err(Failed::Stranger);
        }
        if take < needed {
            return Ok(Vec::new());
        }
        let peer = u16::from_le_bytes([self.heard[GREETING.len()], self.heard[GREETING.len() + 1]]);
        stream.receive(&self.heard).map_err(|wrong| match wrong {
            Wrong::Stranger => Failed::Version { older: peer < version },
            Wrong::Broken => Failed::Broken,
        })?;
        stream.receive(&bytes[take..]).map_err(|_| Failed::Broken)
    }
}

/// A name without anything that could deceive others.
pub fn tidy(name: &str) -> String {
    let kept: String = name.chars().filter(|c| c.is_alphanumeric() || c.is_whitespace() || matches!(c, '-' | '_' | '.')).collect();
    let mut out = String::new();
    for word in kept.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    while out.len() > NAME {
        out.pop();
    }
    String::from(out.trim_end())
}

fn text(out: &mut Vec<u8>, s: &str, most: usize) {
    let mut end = s.len().min(most);
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    out.push(end as u8);
    out.extend(&s.as_bytes()[..end]);
}

/// A frame with its length, as the game has them.
fn frame(body: &[u8]) -> Vec<u8> {
    let mut out = Vec::from((body.len() as u16).to_le_bytes());
    out.extend(body);
    out
}

/// The first whole frame, taken off the front.
fn first(input: &mut Vec<u8>, most: usize) -> Result<Option<Vec<u8>>, ()> {
    let Some(head) = input.first_chunk::<2>() else { return Ok(None) };
    let n = u16::from_le_bytes(*head) as usize;
    if n > most {
        return Err(());
    }
    if input.len() < 2 + n {
        return Ok(None);
    }
    let rest = input.split_off(2 + n);
    let whole = core::mem::replace(input, rest);
    Ok(Some(Vec::from(&whole[2..])))
}

/// What the server tells before anybody is let in.
#[derive(Clone, Debug, PartialEq)]
pub struct Sign {
    pub title: String,
    pub secret: Option<([u8; 16], u32)>,
}

impl Sign {
    fn write(&self) -> Vec<u8> {
        let mut out = Vec::from([1]);
        text(&mut out, &self.title, TITLE);
        match &self.secret {
            Some((salt, rounds)) => {
                out.push(1);
                out.extend(salt);
                out.extend(rounds.to_le_bytes());
            }
            None => out.push(0),
        }
        frame(&out)
    }

    fn read(body: &[u8]) -> Option<Self> {
        let (n, rest) = body.split_first()?;
        let (title, rest) = rest.split_at_checked(*n as usize)?;
        let title = core::str::from_utf8(title).ok().filter(|t| t.len() <= TITLE && !t.chars().any(char::is_control))?;
        let secret = match rest.split_first()? {
            (0, []) => None,
            (1, rest) => {
                let (salt, rounds) = rest.split_first_chunk::<16>()?;
                Some((*salt, u32::from_le_bytes(rounds.try_into().ok()?)))
            }
            _ => return None,
        };
        Some(Self { title: String::from(title), secret })
    }
}

const REFUSED: u8 = 2;
const WELCOME: u8 = 3;

/// The gate as one connection to the server sees it.
pub struct Keeper {
    greeting: Greeting,
    version: u16,
    stream: Stream,
    pub ip: Ip,
    sign: bool,
    inside: Option<(String, Key)>,
    input: Vec<u8>,
    age: f32,
}

/// Something for the game to do.
#[derive(Debug, PartialEq)]
pub enum Passed {
    /// Nothing yet, or bytes of somebody who is in.
    Bytes(Vec<u8>),
    /// Somebody came in under this name; whoever had it before has to go.
    In { name: String, key: Key, rest: Vec<u8> },
    /// Hang up, after the last words went out.
    Out(&'static str),
}

impl Keeper {
    pub fn new(ip: Ip, own: Key, once: Key, version: u16) -> Self {
        Self { greeting: Greeting::default(), version, stream: Stream::new(false, own, once, &greeting(version)), ip, sign: false, inside: None, input: Vec::new(), age: 0.0 }
    }

    /// Bytes for the network.
    pub fn out(&mut self) -> &mut Vec<u8> {
        &mut self.stream.out
    }

    pub fn name(&self) -> Option<&str> {
        self.inside.as_ref().map(|(name, _)| name.as_str())
    }

    /// True once somebody takes too long.
    pub fn wait(&mut self, dt: f32) -> bool {
        self.age += dt;
        self.inside.is_none() && self.age > PATIENCE
    }

    pub fn send(&mut self, bytes: &mut Vec<u8>) {
        if !bytes.is_empty() {
            let _ = self.stream.send(bytes);
            bytes.clear();
        }
    }

    pub fn receive(&mut self, bytes: &[u8], title: &str, secret: Option<&Secret>, access: &mut Access, playing: usize, now: u64) -> Passed {
        let plain = match self.greeting.receive(&mut self.stream, bytes, self.version) {
            Ok(plain) => plain,
            Err(Failed::Version { older: true }) => return Passed::Out("older client, please update Forger on the client"),
            Err(Failed::Version { older: false }) => return Passed::Out("newer client, please update Forger on the server"),
            Err(Failed::Stranger) => return Passed::Out("another version or no game"),
            Err(_) => return Passed::Out("broken data"),
        };
        if self.inside.is_some() {
            return Passed::Bytes(plain);
        }
        let Some(&key) = self.stream.theirs() else { return Passed::Bytes(Vec::new()) };
        if !core::mem::replace(&mut self.sign, true) {
            let sign = Sign { title: String::from(title), secret: secret.map(|s| (s.salt, s.rounds)) };
            let _ = self.stream.send(&sign.write());
        }
        self.input.extend(plain);
        let knock = match first(&mut self.input, 64) {
            Ok(None) => return Passed::Bytes(Vec::new()),
            Ok(Some(body)) => body,
            Err(()) => return Passed::Out("broken data"),
        };
        let read = || {
            let (n, rest) = knock.split_first()?;
            let (name, proof) = rest.split_at_checked(*n as usize)?;
            let proof: Option<Key> = if proof.is_empty() { None } else { Some(proof.try_into().ok()?) };
            Some((tidy(core::str::from_utf8(name).ok()?), proof))
        };
        let Some((name, proof)) = read() else { return Passed::Out("broken data") };
        if name.is_empty() {
            return self.refuse("A name is missing.", "no name");
        }
        let right = secret.is_none_or(|s| proof.is_some_and(|p| password::fits(&s.kept, &p)));
        match access.enter(self.ip, key, &name, right, playing, now) {
            Ok(()) => {
                let _ = self.stream.send(&frame(&[WELCOME]));
                self.inside = Some((name.clone(), key));
                Passed::In { name, key, rest: core::mem::take(&mut self.input) }
            }
            Err(no) => self.refuse(no.text(), log(no)),
        }
    }

    fn refuse(&mut self, why: &str, log: &'static str) -> Passed {
        let mut out = Vec::from([REFUSED]);
        text(&mut out, why, 120);
        let _ = self.stream.send(&frame(&out));
        Passed::Out(log)
    }
}

fn log(no: No) -> &'static str {
    match no {
        No::Full => "full",
        No::TooMany => "too many connections",
        No::Wait => "has to wait",
        No::Password => "wrong password",
        No::Taken => "name of somebody else",
        No::Closed => "not known here",
        No::Banned => "banned",
    }
}

/// Why somebody did not get in, for the picture.
#[derive(Clone, Debug, PartialEq)]
pub enum Failed {
    /// Something else answers there.
    Stranger,
    /// The game runs there in another version, an older one or a newer one.
    Version { older: bool },
    Broken,
    /// Not the server it was the last time, or not the invited one.
    Changed,
    /// A password is needed and there was none.
    Password,
    Refused(String),
}

/// The gate as the guest sees it.
pub struct Caller {
    stream: Stream,
    name: String,
    password: String,
    expected: Option<Key>,
    input: Vec<u8>,
    /// Words of the game, until it is in.
    early: Vec<u8>,
    knocked: bool,
    pub inside: bool,
    pub sign: Option<Sign>,
    version: u16,
    greeting: Greeting,
}

impl Caller {
    /// `expected` is the key of the server, if it is known already.
    pub fn new(own: Key, once: Key, version: u16, name: &str, password: &str, expected: Option<Key>) -> Self {
        Self {
            stream: Stream::new(true, own, once, &greeting(version)),
            name: tidy(name),
            password: String::from(password),
            expected,
            input: Vec::new(),
            early: Vec::new(),
            knocked: false,
            inside: false,
            sign: None,
            version,
            greeting: Greeting::default(),
        }
    }

    pub fn out(&mut self) -> &mut Vec<u8> {
        &mut self.stream.out
    }

    /// The key of the server, to know it again.
    pub fn server(&self) -> Option<Key> {
        self.stream.theirs().copied()
    }

    /// Words of the game.
    pub fn send(&mut self, bytes: &mut Vec<u8>) {
        if self.inside {
            let _ = self.stream.send(bytes);
        } else {
            self.early.extend(bytes.iter());
        }
        bytes.clear();
    }

    /// Bytes from the network, those of the game come out.
    pub fn receive(&mut self, bytes: &[u8]) -> Result<Vec<u8>, Failed> {
        let plain = self.greeting.receive(&mut self.stream, bytes, self.version)?;
        if self.inside {
            return Ok(plain);
        }
        // Nothing about the player goes to a server that is not the right one.
        if self.stream.theirs().is_some_and(|k| self.expected.is_some_and(|e| e != *k)) {
            return Err(Failed::Changed);
        }
        self.input.extend(plain);
        while let Some(body) = first(&mut self.input, 256).map_err(|_| Failed::Broken)? {
            match body.split_first() {
                Some((1, rest)) if !self.knocked => {
                    let sign = Sign::read(rest).ok_or(Failed::Broken)?;
                    self.knock(&sign)?;
                    self.sign = Some(sign);
                }
                Some((&REFUSED, rest)) => {
                    let why = rest.split_first().and_then(|(_, why)| core::str::from_utf8(why).ok()).unwrap_or("");
                    return Err(Failed::Refused(why.chars().filter(|c| !c.is_control()).collect()));
                }
                Some((&WELCOME, [])) if self.knocked => {
                    self.inside = true;
                    let mut early = core::mem::take(&mut self.early);
                    self.send(&mut early);
                    return Ok(core::mem::take(&mut self.input));
                }
                _ => return Err(Failed::Broken),
            }
        }
        Ok(Vec::new())
    }

    fn knock(&mut self, sign: &Sign) -> Result<(), Failed> {
        let mut out = Vec::new();
        text(&mut out, &self.name, NAME);
        if let Some((salt, rounds)) = &sign.secret {
            if self.password.is_empty() {
                return Err(Failed::Password);
            }
            out.extend(password::prove(&self.password, salt, *rounds).ok_or(Failed::Broken)?);
        }
        self.password = String::new();
        self.knocked = true;
        self.stream.send(&frame(&out)).map_err(|_| Failed::Broken)
    }
}

/// Hash a password for the settings of a server.
pub fn hash(password: &str, salt: [u8; 16]) -> Secret {
    let proof = password::slow(password.as_bytes(), &salt, password::ROUNDS);
    Secret { salt, rounds: password::ROUNDS, kept: password::keep(&proof) }
}

/// An address with the key of the server behind it: `name:port#key`.
pub fn invite(address: &str, server: &Key) -> String {
    let mut out = String::from(address);
    out.push('#');
    for b in server {
        out.push_str(&alloc::format!("{:02x}", b));
    }
    out
}

/// Address and key of an invitation. The key is missing in a plain address;
/// `None` if it is there but damaged.
pub fn invited(text: &str) -> Option<(&str, Option<Key>)> {
    match text.trim().split_once('#') {
        None => Some((text.trim(), None)),
        Some((address, key)) => super::rules::unhex(key.trim()).map(|k| (address.trim(), Some(k))),
    }
}
