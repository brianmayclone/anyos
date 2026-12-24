//! Signing in (RFC 4252, RFC 4256) and channels (RFC 4254).

use crate::keys::{self, KeyPair};
use crate::transport::{Packet, Transport};
use crate::wire::{Put, Reader};
use crate::{Error, Random};
use alloc::string::String;
use alloc::vec::Vec;

/// Bytes the server may send ahead in one channel.
const WINDOW: u32 = 2 * 1024 * 1024;
const MAX_DATA: u32 = 32 * 1024;
/// More output than this waits in the program instead.
const MAX_WAITING: usize = 1024 * 1024;

const DISCONNECT: u8 = 1;
const SERVICE_REQUEST: u8 = 5;
const SERVICE_ACCEPT: u8 = 6;
const AUTH_REQUEST: u8 = 50;
const AUTH_FAILURE: u8 = 51;
const AUTH_SUCCESS: u8 = 52;
const AUTH_BANNER: u8 = 53;
const AUTH_SPECIAL: u8 = 60;
const AUTH_ANSWERS: u8 = 61;
const GLOBAL_REQUEST: u8 = 80;
const REQUEST_FAILURE: u8 = 82;
const CHANNEL_OPEN: u8 = 90;
const OPEN_CONFIRMATION: u8 = 91;
const OPEN_FAILURE: u8 = 92;
const WINDOW_ADJUST: u8 = 93;
const DATA: u8 = 94;
const EXTENDED_DATA: u8 = 95;
const EOF: u8 = 96;
const CLOSE: u8 = 97;
const CHANNEL_REQUEST: u8 = 98;
const CHANNEL_SUCCESS: u8 = 99;
const CHANNEL_FAILURE: u8 = 100;

#[derive(Debug, Clone, PartialEq)]
pub struct Prompt {
    pub text: String,
    /// Whether the answer may be seen while it is typed.
    pub echo: bool,
}

/// Texts from the server have no control characters except line ends and tabs.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// Compare this key with `known_hosts`, then call [`Client::accept`].
    /// Nothing secret has been sent yet.
    HostKey(Vec<u8>),
    Banner(String),
    /// The next step to sign in, with the methods the server takes.
    /// `partial`: the last one worked, but another one is needed too.
    SignIn { methods: Vec<String>, partial: bool },
    /// Answer with [`Client::answer`].
    Questions { title: String, text: String, prompts: Vec<Prompt> },
    SignedIn,
    Opened(u32),
    /// The server refused the channel or a request in it.
    Refused(u32),
    /// The server took a request.
    Done(u32),
    Data(u32, Vec<u8>),
    Errors(u32, Vec<u8>),
    /// The program ended with this code.
    Exit(u32, u32),
    /// The program was ended by this signal.
    Signal(u32, String),
    /// The server sends no more data.
    Eof(u32),
    Closed(u32),
}

#[derive(Clone, Copy, PartialEq)]
enum Method {
    None,
    Password,
    Key,
    Interactive,
}

struct Channel {
    id: u32,
    remote: Option<u32>,
    /// Bytes we may send and the largest packet.
    window: u32,
    packet: u32,
    /// Bytes the server may still send.
    credit: u32,
    eof: bool,
    closing: bool,
}

pub struct Client {
    transport: Transport,
    user: String,
    method: Option<Method>,
    signed_in: bool,
    channels: Vec<Channel>,
    next_id: u32,
}

impl Client {
    /// `known`: kinds of the host keys stored for this server.
    pub fn new(user: &str, known: &[String], random: Random) -> Self {
        Self {
            transport: Transport::new(random, known),
            user: user.into(),
            method: None,
            signed_in: false,
            channels: Vec::new(),
            next_id: 0,
        }
    }

    /// Takes bytes from the connection. Call [`Client::next`] afterwards.
    pub fn feed(&mut self, data: &[u8]) {
        self.transport.feed(data);
    }

    /// Bytes for the connection. Remove what was sent.
    pub fn output(&mut self) -> &mut Vec<u8> {
        &mut self.transport.output
    }

    /// The next event, `None` when more input is needed.
    pub fn next(&mut self) -> Result<Option<Event>, Error> {
        loop {
            match self.transport.next()? {
                None => return Ok(None),
                Some(Packet::HostKey(key)) => return Ok(Some(Event::HostKey(key))),
                Some(Packet::Payload(payload)) => {
                    if let Some(event) = self.handle(&payload)? {
                        return Ok(Some(event));
                    }
                }
            }
        }
    }

    /// Accepts the host key and starts to sign in.
    pub fn accept(&mut self) -> Result<(), Error> {
        self.transport.accept()?;
        let mut packet = alloc::vec![SERVICE_REQUEST];
        packet.put_string(b"ssh-userauth");
        self.transport.send(packet)
    }

    fn auth(&self, method: &str) -> Vec<u8> {
        let mut packet = alloc::vec![AUTH_REQUEST];
        packet.put_string(self.user.as_bytes());
        packet.put_string(b"ssh-connection");
        packet.put_string(method.as_bytes());
        packet
    }

    pub fn password(&mut self, password: &str) -> Result<(), Error> {
        let mut packet = self.auth("password");
        packet.push(0);
        packet.put_string(password.as_bytes());
        self.method = Some(Method::Password);
        self.transport.send(packet)
    }

    pub fn key(&mut self, key: &KeyPair) -> Result<(), Error> {
        let mut packet = self.auth("publickey");
        packet.push(1);
        packet.put_string(keys::ED25519.as_bytes());
        packet.put_string(&key.public_blob());
        let mut signed = Vec::new();
        signed.put_string(&self.transport.session.unwrap_or_default());
        signed.extend_from_slice(&packet);
        packet.put_string(&key.sign(&signed));
        self.method = Some(Method::Key);
        self.transport.send(packet)
    }

    /// Lets the server ask questions, usually for the password or a code.
    pub fn interactive(&mut self) -> Result<(), Error> {
        let mut packet = self.auth("keyboard-interactive");
        packet.put_string(b"");
        packet.put_string(b"");
        self.method = Some(Method::Interactive);
        self.transport.send(packet)
    }

    pub fn answer(&mut self, answers: &[String]) -> Result<(), Error> {
        let mut packet = alloc::vec![AUTH_ANSWERS];
        packet.put_u32(answers.len() as u32);
        answers.iter().for_each(|answer| packet.put_string(answer.as_bytes()));
        self.transport.send(packet)
    }

    /// Opens a channel for a shell, a program or a subsystem.
    pub fn open(&mut self) -> Result<u32, Error> {
        let id = self.next_id;
        self.next_id += 1;
        let mut packet = alloc::vec![CHANNEL_OPEN];
        packet.put_string(b"session");
        packet.put_u32(id);
        packet.put_u32(WINDOW);
        packet.put_u32(MAX_DATA);
        self.channels.push(Channel { id, remote: None, window: 0, packet: 0, credit: WINDOW, eof: false, closing: false });
        self.transport.send(packet)?;
        Ok(id)
    }

    fn channel(&mut self, id: u32) -> Option<&mut Channel> {
        self.channels.iter_mut().find(|channel| channel.id == id)
    }

    fn request(&mut self, id: u32, kind: &str, reply: bool, rest: &[u8]) -> Result<(), Error> {
        let Some(remote) = self.channel(id).filter(|channel| !channel.closing).and_then(|channel| channel.remote) else {
            return Ok(());
        };
        let mut packet = alloc::vec![CHANNEL_REQUEST];
        packet.put_u32(remote);
        packet.put_string(kind.as_bytes());
        packet.push(reply as u8);
        packet.extend_from_slice(rest);
        self.transport.send(packet)
    }

    /// Asks for a terminal, before [`Client::shell`] or [`Client::exec`].
    pub fn terminal(&mut self, id: u32, name: &str, columns: u32, rows: u32) -> Result<(), Error> {
        let mut rest = Vec::new();
        rest.put_string(name.as_bytes());
        [columns, rows, 0, 0].iter().for_each(|n| rest.put_u32(*n));
        rest.put_string(&[0]);
        self.request(id, "pty-req", true, &rest)
    }

    pub fn resize(&mut self, id: u32, columns: u32, rows: u32) -> Result<(), Error> {
        let mut rest = Vec::new();
        [columns, rows, 0, 0].iter().for_each(|n| rest.put_u32(*n));
        self.request(id, "window-change", false, &rest)
    }

    pub fn shell(&mut self, id: u32) -> Result<(), Error> {
        self.request(id, "shell", true, &[])
    }

    pub fn exec(&mut self, id: u32, command: &str) -> Result<(), Error> {
        let mut rest = Vec::new();
        rest.put_string(command.as_bytes());
        self.request(id, "exec", true, &rest)
    }

    pub fn subsystem(&mut self, id: u32, name: &str) -> Result<(), Error> {
        let mut rest = Vec::new();
        rest.put_string(name.as_bytes());
        self.request(id, "subsystem", true, &rest)
    }

    /// Sends data to the program and returns how much was taken. The rest has
    /// to wait until the server or the connection took more.
    pub fn write(&mut self, id: u32, data: &[u8]) -> Result<usize, Error> {
        let mut sent = 0;
        while sent < data.len() && self.transport.waiting() < MAX_WAITING {
            let Some(channel) = self.channel(id).filter(|channel| !channel.eof && !channel.closing) else { break };
            let Some(remote) = channel.remote else { break };
            let count = (data.len() - sent).min(channel.window.min(channel.packet) as usize);
            if count == 0 {
                break;
            }
            channel.window -= count as u32;
            let mut packet = Vec::with_capacity(count + 9);
            packet.push(DATA);
            packet.put_u32(remote);
            packet.put_string(&data[sent..sent + count]);
            self.transport.send(packet)?;
            sent += count;
        }
        Ok(sent)
    }

    fn simple(&mut self, kind: u8, remote: u32) -> Result<(), Error> {
        let mut packet = alloc::vec![kind];
        packet.put_u32(remote);
        self.transport.send(packet)
    }

    /// Tells the program that its input ended.
    pub fn eof(&mut self, id: u32) -> Result<(), Error> {
        let Some(channel) = self.channel(id).filter(|channel| !channel.eof && !channel.closing) else { return Ok(()) };
        let Some(remote) = channel.remote else { return Ok(()) };
        channel.eof = true;
        self.simple(EOF, remote)
    }

    pub fn close(&mut self, id: u32) -> Result<(), Error> {
        let Some(channel) = self.channel(id).filter(|channel| !channel.closing) else { return Ok(()) };
        let Some(remote) = channel.remote else { return Ok(()) };
        channel.closing = true;
        self.simple(CLOSE, remote)
    }

    /// Says goodbye. Send the output, then close the connection.
    pub fn disconnect(&mut self) -> Result<(), Error> {
        let mut packet = alloc::vec![DISCONNECT];
        packet.put_u32(11);
        packet.put_string(b"");
        packet.put_string(b"");
        self.transport.send(packet)
    }

    #[doc(hidden)]
    pub fn rekey(&mut self) -> Result<(), Error> {
        self.transport.rekey()
    }

    fn handle(&mut self, payload: &[u8]) -> Result<Option<Event>, Error> {
        let kind = payload[0];
        let mut reader = Reader(&payload[1..]);
        let event = if kind < GLOBAL_REQUEST {
            self.handle_auth(kind, &mut reader)?
        } else if self.signed_in {
            self.handle_channel(kind, &mut reader)?
        } else {
            return Err(Error::Protocol("channel before signing in"));
        };
        event.ok_or(Error::Protocol("packet too short"))
    }

    /// The outer `Option` is `None` for a packet that is too short.
    fn handle_auth(&mut self, kind: u8, reader: &mut Reader) -> Result<Option<Option<Event>>, Error> {
        if self.signed_in {
            // Late answers have no meaning any more.
            return Ok(Some(None));
        }
        Ok(match kind {
            SERVICE_ACCEPT if self.method.is_none() => {
                // Without a method, the server names those it takes.
                self.method = Some(Method::None);
                let packet = self.auth("none");
                self.transport.send(packet)?;
                Some(None)
            }
            AUTH_FAILURE if self.method.is_some() => (|| {
                let methods = reader.text()?.split(',').filter(|method| !method.is_empty()).map(String::from).collect();
                Some(Some(Event::SignIn { methods, partial: reader.bool()? }))
            })(),
            AUTH_SUCCESS if self.method.is_some() => {
                self.signed_in = true;
                Some(Some(Event::SignedIn))
            }
            AUTH_BANNER => reader.string().map(|text| Some(Event::Banner(readable(text)))),
            AUTH_SPECIAL if self.method == Some(Method::Interactive) => questions(reader).map(Some),
            // The password expired. Changing it needs another program.
            AUTH_SPECIAL if self.method == Some(Method::Password) => {
                return Err(Error::Disconnected("the password has expired and must be changed".into()));
            }
            _ => return Err(Error::Protocol("packet while signing in")),
        })
    }

    fn handle_channel(&mut self, kind: u8, reader: &mut Reader) -> Result<Option<Option<Event>>, Error> {
        if kind == GLOBAL_REQUEST {
            // Nothing is supported, but the server may use it as a sign of life.
            let (Some(_), Some(reply)) = (reader.string(), reader.bool()) else { return Ok(None) };
            if reply {
                self.transport.send(alloc::vec![REQUEST_FAILURE])?;
            }
            return Ok(Some(None));
        }
        if kind == CHANNEL_OPEN {
            // The server must not open channels, there are no forwarded ports.
            let (Some(_), Some(remote)) = (reader.string(), reader.u32()) else { return Ok(None) };
            let mut packet = alloc::vec![OPEN_FAILURE];
            packet.put_u32(remote);
            packet.put_u32(1);
            packet.put_string(b"");
            packet.put_string(b"");
            self.transport.send(packet)?;
            return Ok(Some(None));
        }
        let Some(id) = reader.u32() else { return Ok(None) };
        let Some(channel) = self.channels.iter_mut().find(|channel| channel.id == id) else {
            return Err(Error::Protocol("unknown channel"));
        };
        let Some(remote) = channel.remote else {
            return Ok(match kind {
                OPEN_CONFIRMATION => (|| {
                    channel.remote = Some(reader.u32()?);
                    channel.window = reader.u32()?;
                    channel.packet = reader.u32()?.min(MAX_DATA);
                    Some(Some(Event::Opened(id)))
                })(),
                OPEN_FAILURE => {
                    self.channels.retain(|channel| channel.id != id);
                    Some(Some(Event::Refused(id)))
                }
                _ => return Err(Error::Protocol("channel is not open")),
            });
        };
        let event = match kind {
            WINDOW_ADJUST => {
                let Some(count) = reader.u32() else { return Ok(None) };
                channel.window = channel.window.checked_add(count).ok_or(Error::Protocol("window"))?;
                None
            }
            DATA | EXTENDED_DATA => {
                let stream = if kind == DATA { Some(0) } else { reader.u32() };
                let (Some(stream), Some(data)) = (stream, reader.string()) else { return Ok(None) };
                channel.credit = channel.credit.checked_sub(data.len() as u32).ok_or(Error::Protocol("window"))?;
                if channel.credit < WINDOW / 2 && !channel.closing {
                    let mut packet = alloc::vec![WINDOW_ADJUST];
                    packet.put_u32(remote);
                    packet.put_u32(WINDOW - channel.credit);
                    channel.credit = WINDOW;
                    self.transport.send(packet)?;
                }
                match stream {
                    0 => Some(Event::Data(id, data.to_vec())),
                    1 => Some(Event::Errors(id, data.to_vec())),
                    _ => None,
                }
            }
            EOF => Some(Event::Eof(id)),
            CLOSE => {
                let closing = channel.closing;
                self.channels.retain(|channel| channel.id != id);
                if !closing {
                    self.simple(CLOSE, remote)?;
                }
                Some(Event::Closed(id))
            }
            CHANNEL_SUCCESS => Some(Event::Done(id)),
            CHANNEL_FAILURE => Some(Event::Refused(id)),
            CHANNEL_REQUEST => {
                let closing = channel.closing;
                let (Some(name), Some(reply)) = (reader.text(), reader.bool()) else { return Ok(None) };
                if reply && !closing {
                    self.simple(CHANNEL_FAILURE, remote)?;
                }
                match name {
                    "exit-status" => {
                        let Some(code) = reader.u32() else { return Ok(None) };
                        Some(Event::Exit(id, code))
                    }
                    "exit-signal" => {
                        let Some(signal) = reader.string() else { return Ok(None) };
                        Some(Event::Signal(id, readable(signal)))
                    }
                    _ => None,
                }
            }
            _ => return Err(Error::Protocol("unknown packet")),
        };
        Ok(Some(event))
    }
}

fn questions(reader: &mut Reader) -> Option<Event> {
    let title = readable(reader.string()?);
    let text = readable(reader.string()?);
    let _language = reader.string()?;
    let count = reader.u32()?;
    // Each question has at least 5 bytes, so a wrong count ends early.
    let mut prompts = Vec::new();
    for _ in 0..count {
        prompts.push(Prompt { text: readable(reader.string()?), echo: reader.bool()? });
    }
    Some(Event::Questions { title, text, prompts })
}

/// Text of the server without control characters, which could change what the
/// terminal shows.
pub(crate) fn readable(text: &[u8]) -> String {
    String::from_utf8_lossy(text).chars().filter(|c| matches!(c, '\n' | '\t') || !c.is_control()).collect()
}
