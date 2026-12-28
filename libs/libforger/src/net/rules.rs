//! The settings of a server: a text file with one `name = value` per line.
//! Reading and writing of the text only, no files.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use super::access::Limits;

/// Where games are found if nobody says otherwise.
pub const PORT: u16 = 25733;
/// More than this the connections and the world do not carry.
pub const PLAYERS: usize = 32;

/// A password as it is kept: salt, rounds and a hash of the proof.
#[derive(Clone, Debug, PartialEq)]
pub struct Secret {
    pub salt: [u8; 16],
    pub rounds: u32,
    pub kept: [u8; 32],
}

#[derive(Clone, Debug, PartialEq)]
pub struct Rules {
    pub title: String,
    pub world: String,
    pub port: u16,
    /// Answer calls from outside the local network.
    pub internet: bool,
    /// Be shown to those who look for games in the local network.
    pub shown: bool,
    /// Let anybody in from the internet, without a password.
    pub open: bool,
    /// Typed by the owner; `secret` takes its place at the first start.
    pub password: Option<String>,
    pub secret: Option<Secret>,
    pub limits: Limits,
    pub survival: bool,
    /// Whether a new world gets the campaign.
    pub story: bool,
    /// Seconds of a day in the game, and between two saves.
    pub day: u32,
    pub save: u32,
    /// Percent of the players who have to sleep for the night to pass.
    pub sleepers: u32,
    pub chat: bool,
    pub greeting: String,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            title: String::from("Forger"),
            world: String::from("Server"),
            port: PORT,
            internet: false,
            shown: true,
            open: false,
            password: None,
            secret: None,
            limits: Limits::default(),
            survival: true,
            story: false,
            day: 600,
            save: 60,
            sleepers: 100,
            chat: true,
            greeting: String::new(),
        }
    }
}

/// A line that cannot be used, by its number from 1.
#[derive(Clone, Debug, PartialEq)]
pub struct Fault {
    pub line: usize,
    pub what: &'static str,
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{:02x}", b)).collect()
}

pub fn unhex<const N: usize>(text: &str) -> Option<[u8; N]> {
    let text = text.as_bytes();
    if text.len() != N * 2 {
        return None;
    }
    let digit = |b: u8| (b as char).to_digit(16).map(|d| d as u8);
    let mut out = [0; N];
    for (o, pair) in out.iter_mut().zip(text.chunks_exact(2)) {
        *o = digit(pair[0])? << 4 | digit(pair[1])?;
    }
    Some(out)
}

fn yes(text: &str) -> Option<bool> {
    match text {
        "yes" | "true" | "on" | "1" => Some(true),
        "no" | "false" | "off" | "0" => Some(false),
        _ => None,
    }
}

fn within<T: core::str::FromStr + PartialOrd>(text: &str, least: T, most: T) -> Option<T> {
    text.parse().ok().filter(|v| *v >= least && *v <= most)
}

fn words(text: &str, most: usize) -> Option<String> {
    (text.len() <= most && !text.chars().any(char::is_control)).then(|| String::from(text))
}

impl Secret {
    fn text(&self) -> String {
        format!("{}:{}:{}", self.rounds, hex(&self.salt), hex(&self.kept))
    }

    fn read(text: &str) -> Option<Self> {
        let mut parts = text.split(':');
        let secret = Self { rounds: parts.next()?.parse().ok()?, salt: unhex(parts.next()?)?, kept: unhex(parts.next()?)? };
        parts.next().is_none().then_some(secret)
    }
}

impl Rules {
    /// Everything wrong is told, nothing is guessed: a server that starts
    /// with other rules than its owner wrote down is not safe.
    pub fn read(text: &str) -> Result<Self, Vec<Fault>> {
        let mut r = Self::default();
        let mut faults = Vec::new();
        let mut seen: Vec<&str> = Vec::new();
        for (i, line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let mut fault = |what| faults.push(Fault { line: i + 1, what });
            let Some((name, value)) = line.split_once('=').map(|(n, v)| (n.trim(), v.trim())) else {
                fault("This is no setting. Write: name = value");
                continue;
            };
            if seen.contains(&name) {
                fault("This setting stands here twice.");
                continue;
            }
            seen.push(name);
            match r.set(name, value) {
                None => fault("There is no such setting."),
                Some(None) => fault("This value cannot be used here."),
                Some(Some(())) => {}
            }
        }
        if faults.is_empty() { Ok(r) } else { Err(faults) }
    }

    /// `None` for an unknown name, `Some(None)` for a value that does not fit.
    fn set(&mut self, name: &str, v: &str) -> Option<Option<()>> {
        fn put<T>(to: &mut T, v: Option<T>) -> Option<()> {
            v.map(|v| *to = v)
        }
        Some(match name {
            "title" => put(&mut self.title, words(v, 40).filter(|t| !t.is_empty())),
            "world" => put(&mut self.world, words(v, 40).filter(|t| !t.is_empty())),
            "port" => put(&mut self.port, within(v, 1, u16::MAX)),
            "internet" => put(&mut self.internet, yes(v)),
            "shown" => put(&mut self.shown, yes(v)),
            "open" => put(&mut self.open, yes(v)),
            "password" => put(&mut self.password, words(v, 128).map(|p| Some(p).filter(|p| !p.is_empty()))),
            "password-hash" => put(&mut self.secret, Secret::read(v).map(Some)),
            "players" => put(&mut self.limits.players, within(v, 1, PLAYERS)),
            "players-per-address" => put(&mut self.limits.per_address, within(v, 1, PLAYERS)),
            "tries" => put(&mut self.limits.tries, within(v, 1, 100)),
            "wait" => put(&mut self.limits.wait, within(v, 1, 86_400)),
            "calls-per-minute" => put(&mut self.limits.calls, within(v, 1, 1000)),
            "new-players" => put(&mut self.limits.newcomers, yes(v)),
            "survival" => put(&mut self.survival, yes(v)),
            "story" => put(&mut self.story, yes(v)),
            "day" => put(&mut self.day, within(v, 60, 86_400)),
            "save" => put(&mut self.save, within(v, 10, 3600)),
            "sleepers" => put(&mut self.sleepers, within(v, 1, 100)),
            "chat" => put(&mut self.chat, yes(v)),
            "greeting" => put(&mut self.greeting, words(v, 120)),
            _ => return None,
        })
    }

    /// Why a server must not start like this.
    pub fn unsafe_because(&self) -> Option<&'static str> {
        (self.internet && !self.open && self.password.is_none() && self.secret.is_none())
            .then_some("Set a password before you open the server to the internet, or write open = yes to let anybody in.")
    }

    pub fn write(&self) -> String {
        let on = |b: bool| if b { "yes" } else { "no" };
        let l = &self.limits;
        let mut out = String::from("# Settings of this Forger server. Restart it after a change.\n");
        let mut put = |about: &str, name: &str, value: &str| {
            out.push_str(&format!("\n# {}\n{} = {}\n", about, name, value));
        };
        put("Name of the server, as players see it.", "title", &self.title);
        put("World that is played. It is made if there is none of this name.", "world", &self.world);
        put("Port to listen on (TCP, and UDP for the local network).", "port", &format!("{}", self.port));
        put("Answer players from the internet, not only from the local network.\n# The port has to be forwarded to this machine in the router.", "internet", on(self.internet));
        put("Show the server to those who look for games in the local network.", "shown", on(self.shown));
        put("Let anybody in from the internet without a password.", "open", on(self.open));
        match (&self.password, &self.secret) {
            (Some(p), _) => put("Password. It is replaced by a hash at the next start.", "password", p),
            (None, Some(s)) => put("The password, as a hash. For a new one, replace this line by: password = ...", "password-hash", &s.text()),
            _ => put("Password that players have to know. It is replaced by a hash at the next start.", "password", ""),
        }
        put("Players at the same time, up to 32.", "players", &format!("{}", l.players));
        put("Connections from one address at the same time.", "players-per-address", &format!("{}", l.per_address));
        put("Wrong passwords before an address has to wait, and the seconds of the first wait.\n# Every further one takes twice as long.", "tries", &format!("{}", l.tries));
        put("", "wait", &format!("{}", l.wait));
        put("New connections from one address per minute.", "calls-per-minute", &format!("{}", l.calls));
        put("Whether players who were never here may come.", "new-players", on(l.newcomers));
        put("Survival, or building without limits. Counts for a new world.", "survival", on(self.survival));
        put("Play the campaign together. Counts for a new world, which is one of survival then.", "story", on(self.story));
        put("Seconds of a day in the game.", "day", &format!("{}", self.day));
        put("Seconds between two saves.", "save", &format!("{}", self.save));
        put("Percent of the players who have to lie in bed for the night to pass.", "sleepers", &format!("{}", self.sleepers));
        put("Whether players may write to each other.", "chat", on(self.chat));
        put("A line everybody reads who comes in.", "greeting", &self.greeting);
        out.replace("\n# \n", "\n")
    }
}

/// The list of names, one per line: key, a mark for a ban or for trust, and the name.
pub fn members(text: &str) -> Vec<super::access::Member> {
    text.lines()
        .filter_map(|line| {
            let mut parts = line.trim().splitn(3, ' ');
            let (key, mark, name) = (unhex(parts.next()?)?, parts.next()?, parts.next()?);
            Some(super::access::Member { name: String::from(name), key, banned: mark.starts_with("banned"), trusted: mark.ends_with("trusted") })
        })
        .collect()
}

pub fn write_members(all: &[super::access::Member]) -> String {
    all.iter().map(|m| format!("{} {} {}\n", hex(&m.key), ["-", "trusted", "banned", "banned-trusted"][m.banned as usize * 2 + m.trusted as usize], m.name)).collect()
}
