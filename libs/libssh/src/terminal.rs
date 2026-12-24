//! Connects a program on anyOS to a server and asks in its terminal for all
//! that is needed: a new host key, the password, codes.

use crate::keys::{fingerprint, kind, KeyError, KeyPair};
use crate::known_hosts::{self, Known};
use crate::{Client, Event};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use anyos_std::{env, fs, ipc, net, process, sys, users};

/// Only the owner may read and change it.
const PRIVATE: u16 = 0xF00;
const CONNECT_MS: u32 = 15_000;
/// Wrong passwords before it gives up, as OpenSSH does.
const TRIES: u32 = 3;

pub struct Target {
    pub user: String,
    pub host: String,
    pub port: u16,
    /// Key file chosen by the user.
    pub identity: Option<String>,
}

impl Target {
    /// Reads `[user@]host`.
    pub fn new(text: &str) -> Option<Self> {
        let (user, host) = match text.rsplit_once('@') {
            Some((user, host)) => (user.to_string(), host),
            None => (user(), text),
        };
        let host = host.strip_prefix('[').and_then(|host| host.strip_suffix(']')).unwrap_or(host);
        let valid = !user.is_empty() && !host.is_empty() && !host.starts_with('-') && !host.contains(char::is_whitespace);
        valid.then(|| Self { user, host: host.into(), port: 22, identity: None })
    }
}

fn user() -> String {
    let mut buf = [0; 64];
    match process::getusername(process::getuid(), &mut buf) {
        n @ 1..=64 => String::from_utf8_lossy(&buf[..n as usize]).into(),
        _ => String::new(),
    }
}

/// The folder for keys and `known_hosts`.
pub fn folder() -> String {
    let mut buf = [0; 256];
    let home = match env::get("HOME", &mut buf) {
        n @ 1..=256 => core::str::from_utf8(&buf[..n as usize]).unwrap_or("/"),
        _ => "/",
    };
    format!("{}/.ssh", home.trim_end_matches('/'))
}

/// Writes a file that only its owner may read.
pub fn write_private(path: &str, text: &str) -> bool {
    let folder = folder();
    if fs::stat(&folder, &mut [0; 7]) != 0 {
        fs::mkdir(&folder);
        fs::chmod(&folder, PRIVATE);
    }
    // The rights come before the content.
    fs::write_bytes(path, b"").is_ok() && fs::chmod(path, PRIVATE) == 0 && fs::write_bytes(path, text.as_bytes()).is_ok()
}

fn random(buf: &mut [u8]) -> bool {
    sys::random_strong(buf)
}

/// Shows text on the error output, which stays visible with `ssh … > file`.
pub fn show(text: &str) {
    write_all(2, text.as_bytes());
}

pub fn write_all(fd: u32, mut data: &[u8]) -> bool {
    while !data.is_empty() {
        match fs::write(fd, data) {
            0 | u32::MAX => return false,
            n => data = &data[(n as usize).min(data.len())..],
        }
    }
    true
}

pub fn has_terminal() -> bool {
    let has = ipc::terminal_keys(true).is_some();
    ipc::terminal_keys(false);
    has
}

/// Asks for a line that may be seen.
pub fn ask(prompt: &str) -> Option<String> {
    show(prompt);
    let mut line = Vec::new();
    let mut byte = [0; 1];
    while fs::read(0, &mut byte) == 1 {
        match byte[0] {
            b'\n' | b'\r' => return String::from_utf8(line).ok(),
            byte => line.push(byte),
        }
    }
    // The last line of a file may have no line end.
    String::from_utf8(line).ok().filter(|line| !line.is_empty())
}

pub struct Session {
    pub client: Client,
    socket: u32,
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.client.disconnect();
        self.flush();
        net::tcp_close(self.socket);
    }
}

fn connect(host: &str, port: u16) -> Result<u32, String> {
    use core::net::IpAddr;
    let mut addresses = Vec::new();
    if let Ok(address) = host.parse::<IpAddr>() {
        addresses.push(address);
    } else {
        let (mut v4, mut v6) = ([0; 4], [0; 16]);
        if net::dns(host, &mut v4) == 0 {
            addresses.push(IpAddr::from(v4));
        }
        if net::dns6(host, &mut v6) == 0 {
            addresses.push(IpAddr::from(v6));
        }
        if addresses.is_empty() {
            return Err(format!("unknown host {host}"));
        }
    }
    for address in addresses {
        let socket = match address {
            IpAddr::V4(address) => net::tcp_connect(&address.octets(), port, CONNECT_MS),
            IpAddr::V6(address) => net::tcp_connect_v6(&address.octets(), port, CONNECT_MS),
        };
        if socket != u32::MAX {
            return Ok(socket);
        }
    }
    Err(format!("cannot connect to {host} port {port}"))
}

impl Session {
    /// Connects and signs in.
    pub fn open(target: &Target) -> Result<Self, String> {
        let name = known_hosts::name(&target.host, target.port);
        let file = format!("{}/known_hosts", folder());
        let hosts = fs::read_to_string(&file).unwrap_or_default();
        let socket = connect(&target.host, target.port)?;
        let client = Client::new(&target.user, &known_hosts::kinds(&hosts, &name), random);
        let mut this = Self { client, socket };
        let Event::HostKey(key) = this.wait()? else { return Err("the server did not send its key".into()) };
        check_host(&file, &hosts, &name, &key)?;
        this.client.accept().map_err(|error| error.to_string())?;
        this.sign_in(target)?;
        Ok(this)
    }

    /// Sends what is waiting. `false` if the connection is gone.
    pub fn flush(&mut self) -> bool {
        let output = core::mem::take(self.client.output());
        let mut rest = &output[..];
        while !rest.is_empty() {
            match net::tcp_send(self.socket, &rest[..rest.len().min(32 * 1024)]) {
                0 | u32::MAX => return false,
                n => rest = &rest[(n as usize).min(rest.len())..],
            }
        }
        true
    }

    /// The next event if there is one, without waiting for the server.
    pub fn poll(&mut self) -> Result<Option<Event>, String> {
        loop {
            let event = self.client.next().map_err(|error| error.to_string());
            // Also after an error: the reason for the server may be in there.
            let sent = self.flush();
            if let Some(event) = event? {
                return Ok(Some(event));
            }
            let gone = || Err("the connection was closed".into());
            let mut buf = [0; 16 * 1024];
            match net::tcp_recv_available(self.socket) {
                0 if sent => return Ok(None),
                0 | 0xffff_fffe.. => return gone(),
                _ => match net::tcp_recv(self.socket, &mut buf) {
                    0 | u32::MAX => return gone(),
                    n => self.client.feed(&buf[..n as usize]),
                },
            }
        }
    }

    pub fn wait(&mut self) -> Result<Event, String> {
        loop {
            if let Some(event) = self.poll()? {
                return Ok(event);
            }
            process::sleep(5);
        }
    }

    fn sign_in(&mut self, target: &Target) -> Result<(), String> {
        let mut key_tried = false;
        let mut tries = 0;
        let terminal = has_terminal();
        loop {
            let done = match self.wait()? {
                Event::SignedIn => return Ok(()),
                Event::Banner(text) => {
                    show(&text);
                    continue;
                }
                Event::Questions { title, text, prompts } => {
                    for line in [title, text] {
                        if !line.is_empty() {
                            show(&format!("{line}\n"));
                        }
                    }
                    let mut answers = Vec::new();
                    for prompt in &prompts {
                        let text = format!("({}@{}) {}", target.user, target.host, prompt.text);
                        let answer = if prompt.echo { ask(&text) } else { users::read_password(&text) };
                        answers.push(answer.ok_or("cancelled")?);
                    }
                    self.client.answer(&answers)
                }
                Event::SignIn { methods, .. } => {
                    let has = |name: &str| methods.iter().any(|method| method == name);
                    if has("publickey") && !key_tried {
                        key_tried = true;
                        if let Some(key) = load_key(target, terminal)? {
                            self.client.key(&key).map_err(|error| error.to_string())?;
                            continue;
                        }
                    }
                    if !has("password") && !has("keyboard-interactive") {
                        return Err(format!("sign-in refused, the server takes: {}", methods.join(", ")));
                    }
                    if !terminal {
                        return Err("the server asks for a password, but there is no terminal".into());
                    }
                    if tries == TRIES {
                        return Err("sign-in refused".into());
                    }
                    if tries > 0 {
                        show("Sign-in refused, please try again.\n");
                    }
                    tries += 1;
                    if has("password") {
                        let password = users::read_password(&format!("Password for {}@{}: ", target.user, target.host));
                        self.client.password(&password.ok_or("cancelled")?)
                    } else {
                        self.client.interactive()
                    }
                }
                _ => return Err("unexpected answer while signing in".into()),
            };
            done.map_err(|error| error.to_string())?;
        }
    }
}

fn check_host(file: &str, hosts: &str, name: &str, key: &[u8]) -> Result<(), String> {
    let print = fingerprint(key);
    match known_hosts::find(hosts, name, key) {
        Known::Yes => return Ok(()),
        Known::Changed => {
            return Err(format!(
                "the key of {name} has CHANGED.\nSomeone may be reading the connection, or the server was set up again.\n\
                 New key: {print} ({})\nIf the change is expected, remove the old entry from {file}.",
                kind(key)
            ));
        }
        Known::No => {}
    }
    let question = format!("{name} is not known yet.\nIts key is {print} ({}).\nConnect and remember it? (yes/no) ", kind(key));
    if !has_terminal() {
        return Err(format!("{name} is not known yet and there is no terminal to ask in. Its key is {print}."));
    }
    loop {
        match ask(&question).as_deref().map(str::trim) {
            Some("yes") => break,
            Some("no") | None => return Err("the key was not accepted".into()),
            // The printed fingerprint may be pasted instead.
            Some(text) if text == print => break,
            Some(_) => show("Please type yes or no.\n"),
        }
    }
    let mut text = String::from(hosts);
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str(&known_hosts::line(name, key));
    if !write_private(file, &text) {
        show(&format!("The key could not be saved in {file}.\n"));
    }
    Ok(())
}

/// The chosen key, or the usual one if there is one.
fn load_key(target: &Target, terminal: bool) -> Result<Option<KeyPair>, String> {
    let usual = format!("{}/id_ed25519", folder());
    let path = target.identity.as_deref().unwrap_or(&usual);
    let Ok(text) = fs::read_to_string(path) else {
        return if target.identity.is_some() { Err(format!("cannot read {path}")) } else { Ok(None) };
    };
    let mut passphrase = String::new();
    for _ in 0..=TRIES {
        match KeyPair::from_file(&text, &passphrase) {
            Ok(key) => return Ok(Some(key)),
            Err(KeyError::Passphrase) if terminal => {
                passphrase = users::read_password(&format!("Passphrase for {path}: ")).ok_or("cancelled")?;
            }
            Err(error) => {
                let why = match error {
                    KeyError::Format => "is no private key",
                    KeyError::Unsupported => "is not supported, only Ed25519 keys are",
                    KeyError::Passphrase => "needs a passphrase",
                };
                show(&format!("{path} {why}.\n"));
                break;
            }
        }
    }
    Ok(None)
}
