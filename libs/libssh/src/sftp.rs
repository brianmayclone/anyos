//! File transfer, version 3 of the protocol (draft-ietf-secsh-filexfer-02),
//! which is the one OpenSSH uses.

use crate::client::readable;
use crate::wire::{Put, Reader};
use crate::{Client, Event};
use alloc::collections::VecDeque;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

const INIT: u8 = 1;
const VERSION: u8 = 2;
const OPEN: u8 = 3;
const CLOSE: u8 = 4;
const READ: u8 = 5;
const WRITE: u8 = 6;
const LSTAT: u8 = 7;
const OPENDIR: u8 = 11;
const READDIR: u8 = 12;
const REMOVE: u8 = 13;
const MKDIR: u8 = 14;
const RMDIR: u8 = 15;
const REALPATH: u8 = 16;
const STAT: u8 = 17;
const RENAME: u8 = 18;
const STATUS: u8 = 101;
const HANDLE: u8 = 102;
const DATA: u8 = 103;
const NAME: u8 = 104;
const ATTRS: u8 = 105;

const END_OF_FILE: u32 = 1;
const FOR_READING: u32 = 0x01;
/// Write, create, empty.
const FOR_WRITING: u32 = 0x02 | 0x08 | 0x10;

/// Bytes of a file in one request, all servers take this many.
const BLOCK: usize = 32 * 1024;
/// Requests on their way at the same time, so that a slow connection is used.
const AHEAD: usize = 32;
/// A server does not send larger packets.
const MAX_PACKET: usize = 1024 * 1024;

/// Connection to a server that is signed in.
pub trait Link {
    fn client(&mut self) -> &mut Client;
    /// Sends what is waiting and returns the next event. Waits only a short
    /// time for it.
    fn poll(&mut self) -> Result<Option<Event>, String>;
}

#[derive(Debug, Clone, PartialEq)]
pub enum Error {
    /// The server refused this step, others are still possible.
    Refused(String),
    /// Reading or writing on this side failed.
    Local(String),
    /// The connection cannot be used any more.
    Broken(String),
}

impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        let (Error::Refused(text) | Error::Local(text) | Error::Broken(text)) = self;
        f.write_str(text)
    }
}

fn broken(what: &str) -> Error {
    Error::Broken(format!("the server broke the file transfer protocol: {what}"))
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    File,
    Folder,
    Link,
    /// A device, a pipe or something else without usual content.
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Attributes {
    pub kind: Kind,
    pub size: u64,
    /// Rights as in Unix, 0 if unknown.
    pub mode: u32,
    /// Seconds since 1970, 0 if unknown.
    pub modified: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub name: String,
    pub attributes: Attributes,
}

fn attributes(reader: &mut Reader) -> Option<Attributes> {
    let flags = reader.u32()?;
    let size = if flags & 1 != 0 { reader.u64()? } else { 0 };
    if flags & 2 != 0 {
        reader.u64()?; // user and group
    }
    let mode = if flags & 4 != 0 { reader.u32()? } else { 0 };
    let modified = if flags & 8 != 0 { (reader.u32()?, reader.u32()?).1 } else { 0 };
    if flags & 0x8000_0000 != 0 {
        for _ in 0..reader.u32()? {
            (reader.string()?, reader.string()?);
        }
    }
    let kind = match mode & 0o170000 {
        // Some servers send only the rights.
        0 | 0o100000 => Kind::File,
        0o040000 => Kind::Folder,
        0o120000 => Kind::Link,
        _ => Kind::Other,
    };
    Some(Attributes { kind, size, mode: mode & 0o7777, modified })
}

/// Names come from the server, so they must not lead out of the folder.
fn safe_name(name: &str) -> bool {
    !matches!(name, "" | "." | "..") && !name.contains(['/', '\\']) && !name.chars().any(char::is_control)
}

/// Splits `[user@]host:path`. A name with a `/` before the `:` is a file here.
pub fn split_remote(text: &str) -> Option<(&str, &str)> {
    let host = text.find('@').map_or(0, |at| at + 1);
    let colon = match text[host..].starts_with('[') {
        true => host + text[host..].find("]:")? + 1,
        false => text.find(':')?,
    };
    let (host, path) = (&text[..colon], &text[colon + 1..]);
    if host.is_empty() || host.contains('/') {
        return None;
    }
    // Paths start in the folder of the user.
    let path = path.strip_prefix("~/").unwrap_or(path);
    Some((host, if matches!(path, "" | "~") { "." } else { path }))
}

struct Reply {
    kind: u8,
    id: u32,
    data: Vec<u8>,
}

impl Reply {
    fn status(&self) -> Option<(u32, String)> {
        let mut reader = Reader(&self.data);
        let code = reader.u32()?;
        let text = reader.string().map(readable).unwrap_or_default();
        Some((code, text))
    }

    /// The error in an answer that is not the expected one.
    fn error(&self) -> Error {
        let Some((code, text)) = self.status().filter(|_| self.kind == STATUS) else { return broken("unexpected answer") };
        Error::Refused(match code {
            2 => "no such file or folder".into(),
            3 => "permission denied".into(),
            8 => "not supported by the server".into(),
            _ if text.is_empty() => format!("the server reports error {code}"),
            _ => text,
        })
    }

    fn done(&self) -> Result<(), Error> {
        match self.status() {
            Some((0, _)) if self.kind == STATUS => Ok(()),
            _ => Err(self.error()),
        }
    }
}

/// One request for a part of a file.
struct Block {
    id: u32,
    offset: u64,
    length: u32,
    reply: Option<Reply>,
}

pub struct Sftp<L: Link> {
    pub link: L,
    channel: u32,
    next_id: u32,
    /// Received bytes, those before `start` are used up.
    input: Vec<u8>,
    start: usize,
}

impl<L: Link> Sftp<L> {
    pub fn open(link: L) -> Result<Self, Error> {
        let mut this = Self { link, channel: 0, next_id: 0, input: Vec::new(), start: 0 };
        let protocol = |error: crate::Error| Error::Broken(format!("{error}"));
        this.channel = this.link.client().open().map_err(protocol)?;
        loop {
            match this.link.poll().map_err(Error::Broken)? {
                Some(Event::Opened(id)) => this.link.client().subsystem(id, "sftp").map_err(protocol)?,
                Some(Event::Done(_)) => break,
                Some(Event::Refused(_) | Event::Closed(_)) => {
                    return Err(Error::Broken("the server offers no file transfer".into()));
                }
                _ => {}
            }
        }
        this.send(&[INIT, 0, 0, 0, 3])?;
        let hello = this.packet()?;
        match (hello.first(), Reader(hello.get(1..).unwrap_or(&[])).u32()) {
            (Some(&VERSION), Some(3..)) => Ok(this),
            _ => Err(broken("unknown version")),
        }
    }

    /// Takes one event of the connection.
    fn pump(&mut self) -> Result<(), Error> {
        match self.link.poll().map_err(Error::Broken)? {
            Some(Event::Data(_, data)) => {
                self.input.drain(..core::mem::take(&mut self.start));
                self.input.extend_from_slice(&data);
            }
            Some(Event::Eof(_) | Event::Closed(_)) => return Err(Error::Broken("the server ended the file transfer".into())),
            _ => {}
        }
        Ok(())
    }

    fn send(&mut self, packet: &[u8]) -> Result<(), Error> {
        let mut data = Vec::with_capacity(packet.len() + 4);
        data.put_string(packet);
        let mut rest = &data[..];
        loop {
            let channel = self.channel;
            let count = self.link.client().write(channel, rest).map_err(|error| Error::Broken(format!("{error}")))?;
            rest = &rest[count..];
            if rest.is_empty() {
                return Ok(());
            }
            // The server has to take something first.
            self.pump()?;
        }
    }

    fn packet(&mut self) -> Result<Vec<u8>, Error> {
        loop {
            let mut reader = Reader(&self.input[self.start..]);
            if let Some(length) = reader.u32() {
                let length = length as usize;
                if length == 0 || length > MAX_PACKET {
                    return Err(broken("wrong length"));
                }
                if let Some(packet) = reader.bytes(length) {
                    let packet = packet.to_vec();
                    self.start += 4 + length;
                    return Ok(packet);
                }
            }
            self.pump()?;
        }
    }

    fn reply(&mut self) -> Result<Reply, Error> {
        let packet = self.packet()?;
        let mut reader = Reader(&packet);
        let (Some(kind), Some(id)) = (reader.u8(), reader.u32()) else { return Err(broken("packet too short")) };
        Ok(Reply { kind, id, data: reader.0.to_vec() })
    }

    /// Sends a request with these fields and returns its number.
    fn request(&mut self, kind: u8, fields: impl FnOnce(&mut Vec<u8>)) -> Result<u32, Error> {
        let id = self.next_id;
        self.next_id = id.wrapping_add(1);
        let mut packet = alloc::vec![kind];
        packet.put_u32(id);
        fields(&mut packet);
        self.send(&packet)?;
        Ok(id)
    }

    fn call(&mut self, kind: u8, fields: impl FnOnce(&mut Vec<u8>)) -> Result<Reply, Error> {
        let id = self.request(kind, fields)?;
        let reply = self.reply()?;
        if reply.id != id { Err(broken("wrong number")) } else { Ok(reply) }
    }

    fn handle(&mut self, kind: u8, fields: impl FnOnce(&mut Vec<u8>)) -> Result<Vec<u8>, Error> {
        let reply = self.call(kind, fields)?;
        match Reader(&reply.data).string().filter(|_| reply.kind == HANDLE) {
            Some(handle) => Ok(handle.to_vec()),
            None => Err(reply.error()),
        }
    }

    fn close(&mut self, handle: &[u8]) -> Result<(), Error> {
        self.call(CLOSE, |packet| packet.put_string(handle))?.done()
    }

    fn step(&mut self, kind: u8, path: &str) -> Result<Reply, Error> {
        self.call(kind, |packet| packet.put_string(path.as_bytes()))
    }

    /// The full path. `.` is the folder of the user.
    pub fn real_path(&mut self, path: &str) -> Result<String, Error> {
        let reply = self.step(REALPATH, path)?;
        let mut reader = Reader(&reply.data);
        match (reply.kind, reader.u32(), reader.text()) {
            (NAME, Some(1), Some(path)) => Ok(path.into()),
            _ => Err(reply.error()),
        }
    }

    /// What the path leads to, also through links.
    pub fn attributes(&mut self, path: &str) -> Result<Attributes, Error> {
        self.read_attributes(STAT, path)
    }

    /// The same, but of a link itself.
    pub fn link_attributes(&mut self, path: &str) -> Result<Attributes, Error> {
        self.read_attributes(LSTAT, path)
    }

    fn read_attributes(&mut self, kind: u8, path: &str) -> Result<Attributes, Error> {
        let reply = self.step(kind, path)?;
        attributes(&mut Reader(&reply.data)).filter(|_| reply.kind == ATTRS).ok_or_else(|| reply.error())
    }

    /// Content of a folder, sorted by name. The number says how many entries
    /// are left out because their names cannot be used here.
    pub fn list(&mut self, path: &str) -> Result<(Vec<Entry>, usize), Error> {
        let handle = self.handle(OPENDIR, |packet| packet.put_string(path.as_bytes()))?;
        let (mut entries, mut left_out) = (Vec::new(), 0);
        let result = loop {
            let reply = self.call(READDIR, |packet| packet.put_string(&handle))?;
            if reply.kind != NAME {
                break match reply.status() {
                    Some((END_OF_FILE, _)) if reply.kind == STATUS => Ok(()),
                    _ => Err(reply.error()),
                };
            }
            let mut reader = Reader(&reply.data);
            for _ in 0..reader.u32().ok_or_else(|| broken("folder"))? {
                let (name, _long, attributes) = (|| Some((reader.string()?, reader.string()?, attributes(&mut reader)?)))()
                    .ok_or_else(|| broken("folder"))?;
                match core::str::from_utf8(name) {
                    Ok("." | "..") => {}
                    Ok(name) if safe_name(name) => entries.push(Entry { name: name.into(), attributes }),
                    _ => left_out += 1,
                }
            }
        };
        self.close(&handle)?;
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        result.map(|()| (entries, left_out))
    }

    pub fn make_folder(&mut self, path: &str) -> Result<(), Error> {
        self.call(MKDIR, |packet| {
            packet.put_string(path.as_bytes());
            packet.put_u32(0);
        })?
        .done()
    }

    pub fn remove_folder(&mut self, path: &str) -> Result<(), Error> {
        self.step(RMDIR, path)?.done()
    }

    pub fn remove(&mut self, path: &str) -> Result<(), Error> {
        self.step(REMOVE, path)?.done()
    }

    pub fn rename(&mut self, from: &str, to: &str) -> Result<(), Error> {
        self.call(RENAME, |packet| {
            packet.put_string(from.as_bytes());
            packet.put_string(to.as_bytes());
        })?
        .done()
    }

    fn open_file(&mut self, path: &str, how: u32) -> Result<Vec<u8>, Error> {
        self.handle(OPEN, |packet| {
            packet.put_string(path.as_bytes());
            packet.put_u32(how);
            packet.put_u32(0);
        })
    }

    /// Reads a file and passes its bytes on in their order.
    pub fn read(&mut self, path: &str, mut sink: impl FnMut(&[u8]) -> Result<(), String>) -> Result<(), Error> {
        let handle = self.open_file(path, FOR_READING)?;
        let result = self.read_blocks(&handle, &mut sink);
        if let Err(Error::Broken(_)) = result {
            return result;
        }
        let closed = self.close(&handle);
        result.and(closed)
    }

    fn read_blocks(&mut self, handle: &[u8], sink: &mut dyn FnMut(&[u8]) -> Result<(), String>) -> Result<(), Error> {
        let mut blocks: VecDeque<Block> = VecDeque::new();
        let mut offset = 0;
        // Set at the end of the file or after an error: only wait for the
        // answers that are still on their way.
        let mut end = None;
        // A small file needs no more than two requests.
        let mut ahead = 2;
        loop {
            while end.is_none() && blocks.len() < ahead {
                let id = self.ask_block(handle, offset, BLOCK as u32)?;
                blocks.push_back(Block { id, offset, length: BLOCK as u32, reply: None });
                offset += BLOCK as u64;
            }
            if blocks.is_empty() {
                return end.unwrap_or(Ok(()));
            }
            let reply = self.reply()?;
            let block = blocks.iter_mut().find(|block| block.id == reply.id && block.reply.is_none());
            block.ok_or_else(|| broken("wrong number"))?.reply = Some(reply);
            while let Some(reply) = blocks.front_mut().and_then(|block| block.reply.take()) {
                let Some(block) = blocks.pop_front() else { break };
                if end.is_some() {
                    continue;
                }
                if reply.kind != DATA {
                    end = Some(match reply.status() {
                        Some((END_OF_FILE, _)) if reply.kind == STATUS => Ok(()),
                        _ => Err(reply.error()),
                    });
                    continue;
                }
                let data = Reader(&reply.data).string().filter(|data| !data.is_empty() && data.len() <= block.length as usize);
                let data = data.ok_or_else(|| broken("wrong amount of data"))?;
                if let Err(error) = sink(data) {
                    end = Some(Err(Error::Local(error)));
                    continue;
                }
                ahead = (ahead * 2).min(AHEAD);
                let count = data.len() as u32;
                if count < block.length {
                    // The rest comes before the blocks that follow.
                    let (offset, length) = (block.offset + count as u64, block.length - count);
                    let id = self.ask_block(handle, offset, length)?;
                    blocks.push_front(Block { id, offset, length, reply: None });
                }
            }
        }
    }

    fn ask_block(&mut self, handle: &[u8], offset: u64, length: u32) -> Result<u32, Error> {
        self.request(READ, |packet| {
            packet.put_string(handle);
            packet.put_u64(offset);
            packet.put_u32(length);
        })
    }

    /// Writes a file. `source` fills the buffer and returns how much it has,
    /// 0 at the end.
    pub fn write(&mut self, path: &str, mut source: impl FnMut(&mut [u8]) -> Result<usize, String>) -> Result<(), Error> {
        let handle = self.open_file(path, FOR_WRITING)?;
        let mut waiting: Vec<u32> = Vec::new();
        let (mut offset, mut result, mut end) = (0u64, Ok(()), false);
        let mut buf = alloc::vec![0; BLOCK];
        loop {
            while !end && waiting.len() < AHEAD {
                match source(&mut buf) {
                    Ok(0) => end = true,
                    Ok(count) => {
                        waiting.push(self.request(WRITE, |packet| {
                            packet.put_string(&handle);
                            packet.put_u64(offset);
                            packet.put_string(&buf[..count]);
                        })?);
                        offset += count as u64;
                    }
                    Err(error) => {
                        result = Err(Error::Local(error));
                        end = true;
                    }
                }
            }
            if waiting.is_empty() {
                break;
            }
            let reply = self.reply()?;
            let index = waiting.iter().position(|id| *id == reply.id).ok_or_else(|| broken("wrong number"))?;
            waiting.swap_remove(index);
            if let Err(error) = reply.done() {
                result = result.and(Err(error));
                end = true;
            }
        }
        // A full disk may show up only here.
        let closed = self.close(&handle);
        result.and(closed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_stay_in_their_folder() {
        for name in ["", ".", "..", "../x", "/etc/passwd", "a/b", "a\\b", "a\nb", "\u{1b}[2J"] {
            assert!(!safe_name(name), "{name:?}");
        }
        assert!(safe_name("...") && safe_name("Grüße & mehr.txt"));
    }

    #[test]
    fn places() {
        assert_eq!(split_remote("me@host:a/b"), Some(("me@host", "a/b")));
        assert_eq!(split_remote("host:"), Some(("host", ".")));
        assert_eq!(split_remote("host:~/a:b"), Some(("host", "a:b")));
        assert_eq!(split_remote("me@[::1]:/x"), Some(("me@[::1]", "/x")));
        for local in ["file", "/a:b", "./a:b", ":x", "a/b@c:d"] {
            assert_eq!(split_remote(local), None, "{local}");
        }
    }

    #[test]
    fn attributes_with_everything() {
        let mut data = Vec::new();
        data.put_u32(0x8000_000f);
        data.put_u64(5_000_000_000);
        data.put_u64(0);
        data.put_u32(0o040755);
        data.put_u32(1);
        data.put_u32(2);
        data.put_u32(1);
        data.put_string(b"name");
        data.put_string(b"value");
        let expected = Attributes { kind: Kind::Folder, size: 5_000_000_000, mode: 0o755, modified: 2 };
        assert_eq!(attributes(&mut Reader(&data)), Some(expected));
        assert_eq!(attributes(&mut Reader(&data[..data.len() - 1])), None);
    }
}
