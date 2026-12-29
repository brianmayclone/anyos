// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! IMAP4rev1 client implementation (RFC 3501).

use super::tcp_stream::{ConnError, TcpStream};
use crate::mail::message::{
    MessageSummary, FLAG_ANSWERED, FLAG_DELETED, FLAG_DRAFT, FLAG_FLAGGED, FLAG_SEEN,
};
use crate::mail::mime;
use alloc::string::String;
use alloc::vec::Vec;

// ---------------------------------------------------------------------------
// Types
// ---------------------------------------------------------------------------

#[derive(Debug)]
pub enum ImapError {
    Connection(ConnError),
    AuthFailed(String),
    ServerError(String),
    ParseError(String),
    NotConnected,
}

impl core::fmt::Display for ImapError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            ImapError::Connection(e) => write!(f, "{}", e),
            ImapError::AuthFailed(m) => write!(f, "login rejected: {}", m),
            ImapError::ServerError(m) => write!(f, "server error: {}", m),
            ImapError::ParseError(m) => write!(f, "unexpected server reply: {}", m),
            ImapError::NotConnected => f.write_str("not connected"),
        }
    }
}

impl From<ConnError> for ImapError {
    fn from(e: ConnError) -> Self {
        ImapError::Connection(e)
    }
}

#[derive(Clone)]
pub struct ImapFolder {
    pub name: String,
    pub delimiter: char,
    pub flags: Vec<String>,
    pub has_children: bool,
    pub special_use: SpecialUse,
}

#[derive(Clone, Copy, PartialEq)]
pub enum SpecialUse {
    None,
    Inbox,
    Sent,
    Drafts,
    Trash,
    Spam,
    Archive,
    All,
}

/// What an IDLE wait observed.
#[derive(Clone, Copy, PartialEq)]
pub enum IdleEvent {
    /// Nothing happened within the wait time.
    Timeout,
    /// The mailbox grew (`* n EXISTS`).
    NewMail,
    /// Flags changed or messages were expunged.
    Changed,
}

pub struct FolderStatus {
    pub exists: u32,
    pub recent: u32,
    pub unseen: u32,
    pub uid_validity: u32,
    pub uid_next: u32,
}

// ---------------------------------------------------------------------------
// IMAP Client
// ---------------------------------------------------------------------------

pub struct ImapClient {
    stream: Option<TcpStream>,
    tag_counter: u32,
    pub capabilities: Vec<String>,
    pub selected_folder: Option<String>,
    idle_tag: Option<String>,
}

impl ImapClient {
    pub fn new() -> Self {
        Self {
            stream: None,
            tag_counter: 0,
            capabilities: Vec::new(),
            selected_folder: None,
            idle_tag: None,
        }
    }

    /// Connect to an IMAP server.
    pub fn connect(&mut self, host: &str, port: u16, use_tls: bool) -> Result<(), ImapError> {
        let mut stream = TcpStream::connect(host, port, use_tls)?;

        // Read server greeting
        let greeting = stream.recv_line()?;
        crate::applog::trace(&alloc::format!("IMAP S: {}", greeting));
        if !greeting.starts_with("* OK") {
            return Err(ImapError::ServerError(greeting));
        }

        self.stream = Some(stream);

        // Get capabilities
        self.capability()?;

        Ok(())
    }

    fn upgrade(&mut self) -> Result<Result<(), ConnError>, ImapError> {
        let resp = self.command("STARTTLS")?;
        if !resp.contains("OK") {
            return Err(ImapError::ServerError(resp));
        }
        Ok(self.stream_mut()?.upgrade_to_tls())
    }

    /// STARTTLS upgrade.
    pub fn starttls(&mut self) -> Result<(), ImapError> {
        if let Err(error) = self.upgrade()? {
            let ConnError::Trusted { host, port } = error else { return Err(error.into()) };
            self.connect(&host, port, false)?;
            self.upgrade()??;
        }
        self.capability()?;
        Ok(())
    }

    /// Login with username and password.
    pub fn login(&mut self, user: &str, pass: &str) -> Result<(), ImapError> {
        // Escape password (quote if needed)
        let cmd = alloc::format!("LOGIN \"{}\" \"{}\"", escape_imap(user), escape_imap(pass));
        let resp = self.command(&cmd)?;
        if resp.contains("NO") || resp.contains("BAD") {
            return Err(ImapError::AuthFailed(resp));
        }
        // Update capabilities from login response
        self.capability()?;
        Ok(())
    }

    /// Authenticate with SASL XOAUTH2 (OAuth2 access token).
    pub fn authenticate_xoauth2(&mut self, user: &str, token: &str) -> Result<(), ImapError> {
        let tag = alloc::format!("A{:04}", self.next_tag());
        let cmd = alloc::format!("AUTHENTICATE XOAUTH2 {}", crate::oauth::xoauth2_response(user, token));
        self.send_tagged(&tag, &cmd)?;
        loop {
            let line = self.stream_mut()?.recv_line()?;
            if line.starts_with('+') {
                // Error challenge (base64 JSON): acknowledge with an empty line.
                self.stream_mut()?.send_line("")?;
                continue;
            }
            if let Some(rest) = line.strip_prefix(tag.as_str()) {
                if rest.trim_start().starts_with("OK") {
                    break;
                }
                return Err(ImapError::AuthFailed(line));
            }
        }
        self.capability()?;
        Ok(())
    }

    /// List folders.
    pub fn list_folders(&mut self) -> Result<Vec<ImapFolder>, ImapError> {
        let mut folders = self.literal_command(r#"LIST "" "*""#, parse_list_response)?;
        folders.sort_by(|a, b| {
            (a.special_use != SpecialUse::Inbox, &a.name)
                .cmp(&(b.special_use != SpecialUse::Inbox, &b.name))
        });
        Ok(folders)
    }

    /// Select a folder (makes it the current folder for operations).
    pub fn select(&mut self, folder: &str) -> Result<FolderStatus, ImapError> {
        let cmd = alloc::format!("SELECT \"{}\"", escape_imap(folder));
        // A new SELECT deselects the previous mailbox even if it fails.
        self.selected_folder = None;
        let untagged = self.command_ok(&cmd)?;

        let mut status = FolderStatus {
            exists: 0,
            recent: 0,
            unseen: 0,
            uid_validity: 0,
            uid_next: 0,
        };

        for line in &untagged {
            let mut fields = line.split_ascii_whitespace();
            let (Some("*"), Some(kind), Some(key)) = (fields.next(), fields.next(), fields.next()) else {
                continue;
            };
            if let Ok(count) = kind.parse::<u32>() {
                if key.eq_ignore_ascii_case("EXISTS") {
                    status.exists = count;
                } else if key.eq_ignore_ascii_case("RECENT") {
                    status.recent = count;
                }
            } else if kind.eq_ignore_ascii_case("OK") {
                // Only bracketed response codes have meaning here. Ignore
                // numbers and keywords in the server's explanatory text.
                let Some(value) = fields.next().and_then(|v| v.strip_suffix(']')?.parse().ok()) else {
                    continue;
                };
                if key.eq_ignore_ascii_case("[UNSEEN") {
                    status.unseen = value;
                } else if key.eq_ignore_ascii_case("[UIDVALIDITY") {
                    status.uid_validity = value;
                } else if key.eq_ignore_ascii_case("[UIDNEXT") {
                    status.uid_next = value;
                }
            }
        }

        self.selected_folder = Some(String::from(folder));
        Ok(status)
    }

    /// Fetch message headers for a range (e.g., "1:*" or "1:50").
    pub fn fetch_headers(&mut self, range: &str) -> Result<Vec<MessageSummary>, ImapError> {
        let cmd = alloc::format!(
            "UID FETCH {} (UID FLAGS RFC822.SIZE BODY.PEEK[HEADER.FIELDS (FROM TO SUBJECT DATE MESSAGE-ID IN-REPLY-TO REFERENCES CONTENT-TYPE CONTENT-DISPOSITION)])",
            range
        );
        self.fetch_literals(&cmd, |line, tail, data| {
            let (prefix, section) = line.rsplit_once("BODY[HEADER.FIELDS ")?;
            if !section.contains(")] ") {
                return None;
            }
            // Only the literal belongs to the MIME parser. Metadata may
            // appear on either side, outside the list of requested headers.
            let meta = fetch_metadata(prefix, tail);
            let uid = meta.uid.filter(|&uid| uid_requested(range, uid))?;
            let mut msg = mime::parse_headers_only(&data);
            msg.uid = uid;
            msg.size = meta.size;
            msg.flags |= meta.flags;
            Some(msg)
        })
    }

    /// Fetch the full body of a message by UID.
    pub fn fetch_body(&mut self, uid: u32) -> Result<Vec<u8>, ImapError> {
        self.fetch_bodies(&alloc::format!("{}", uid))?
            .into_iter()
            .find_map(|(id, body)| (id == uid).then_some(body))
            .ok_or_else(|| ImapError::ParseError(String::from("Missing body for requested UID")))
    }

    /// Fetch the full bodies of several messages with one command.
    /// `uids` is a UID set such as `5,9,12` or `100:120`. Returns the
    /// `(uid, raw message)` pairs the server delivered, in server order.
    /// The messages are not marked as read.
    pub fn fetch_bodies(&mut self, uids: &str) -> Result<Vec<(u32, Vec<u8>)>, ImapError> {
        let cmd = alloc::format!("UID FETCH {} (UID BODY.PEEK[])", uids);
        self.fetch_literals(&cmd, |line, tail, data| {
            let section = line.split_ascii_whitespace().rev().nth(1)?;
            if section.trim_start_matches('(') != "BODY[]" {
                return None;
            }
            let uid = fetch_metadata(line, tail).uid?;
            Some((uid, data))
        })
    }

    /// Both UID FETCH commands request one literal per message. Consume
    /// exactly its declared bytes before reading the rest of the response.
    fn fetch_literals<T>(
        &mut self,
        cmd: &str,
        decode: impl Fn(&str, &str, Vec<u8>) -> Option<T>,
    ) -> Result<Vec<T>, ImapError> {
        self.literal_command(cmd, |stream, line| {
            // Status text can also end in braces. It never frames message bytes.
            let mut fields = line.split_ascii_whitespace();
            if fields.next() != Some("*")
                || !fields.next().is_some_and(|s| s.parse::<u32>().is_ok())
                || !fields.next().is_some_and(|s| s.eq_ignore_ascii_case("FETCH"))
            {
                return Ok(None);
            }
            // An unsolicited flags-only FETCH has no literal.
            if line.trim_end().ends_with(')') {
                return Ok(None);
            }
            let size = fields.next_back().and_then(literal_size)
                .ok_or_else(|| ImapError::ParseError(String::from("Invalid FETCH literal length")))?;
            let data = stream.recv_exact(size)?;
            if data.len() != size {
                return Err(ImapError::ParseError(String::from("Incomplete IMAP body")));
            }
            // Consume the whole literal even for unrelated responses. A UID
            // may precede the body or follow it on the closing line.
            let tail = literal_line(stream)?;
            if !complete_fetch_tail(&tail) {
                return Err(ImapError::ParseError(String::from("Incomplete FETCH response")));
            }
            Ok(decode(&line.to_ascii_uppercase(), &tail.to_ascii_uppercase(), data))
        })
    }

    /// Search for messages matching criteria.
    /// Common criteria: "UNSEEN", "FLAGGED", "ALL", "SUBJECT \"text\"", etc.
    pub fn search(&mut self, criteria: &str) -> Result<Vec<u32>, ImapError> {
        let cmd = alloc::format!("UID SEARCH {}", criteria);
        let mut uids = Vec::new();
        self.checked_command(&cmd, |stream, line, complete| {
            read_search_hits(stream, line, complete, &mut uids)
        })?;
        Ok(uids)
    }

    /// Store flags on a message (by UID).
    /// action: "+FLAGS" to add, "-FLAGS" to remove, "FLAGS" to set.
    pub fn store_flags(&mut self, uid: u32, action: &str, flags: &str) -> Result<(), ImapError> {
        let cmd = alloc::format!("UID STORE {} {} ({})", uid, action, flags);
        let resp = self.command(&cmd)?;
        if resp.contains("NO") || resp.contains("BAD") {
            return Err(ImapError::ServerError(resp));
        }
        Ok(())
    }

    /// Mark a message as seen.
    pub fn mark_seen(&mut self, uid: u32) -> Result<(), ImapError> {
        self.store_flags(uid, "+FLAGS", "\\Seen")
    }

    /// Mark a message as flagged (starred).
    pub fn mark_flagged(&mut self, uid: u32, flagged: bool) -> Result<(), ImapError> {
        let action = if flagged { "+FLAGS" } else { "-FLAGS" };
        self.store_flags(uid, action, "\\Flagged")
    }

    /// Mark a message as deleted.
    pub fn mark_deleted(&mut self, uid: u32) -> Result<(), ImapError> {
        self.store_flags(uid, "+FLAGS", "\\Deleted")
    }

    /// Copy a message to another folder.
    pub fn copy(&mut self, uid: u32, dest_folder: &str) -> Result<(), ImapError> {
        let cmd = alloc::format!("UID COPY {} \"{}\"", uid, escape_imap(dest_folder));
        let resp = self.command(&cmd)?;
        if resp.contains("NO") || resp.contains("BAD") {
            return Err(ImapError::ServerError(resp));
        }
        Ok(())
    }

    /// Move a message to another folder (COPY + STORE \Deleted + EXPUNGE).
    pub fn move_message(&mut self, uid: u32, dest_folder: &str) -> Result<(), ImapError> {
        self.copy(uid, dest_folder)?;
        self.mark_deleted(uid)?;
        self.expunge()?;
        Ok(())
    }

    /// Compact UID set ("1,2,3") for batch commands.
    fn uid_set(uids: &[u32]) -> String {
        let mut s = String::new();
        for (i, u) in uids.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            s.push_str(&alloc::format!("{}", u));
        }
        s
    }

    /// STORE flags on many messages with one command.
    pub fn store_flags_many(
        &mut self,
        uids: &[u32],
        action: &str,
        flags: &str,
    ) -> Result<(), ImapError> {
        if uids.is_empty() {
            return Ok(());
        }
        let cmd = alloc::format!("UID STORE {} {} ({})", Self::uid_set(uids), action, flags);
        let resp = self.command(&cmd)?;
        if resp.contains("NO") || resp.contains("BAD") {
            return Err(ImapError::ServerError(resp));
        }
        Ok(())
    }

    /// Move many messages: UID MOVE (RFC 6851) when offered, otherwise
    /// COPY + \Deleted + EXPUNGE, each as a single batched command.
    pub fn move_messages(&mut self, uids: &[u32], dest_folder: &str) -> Result<(), ImapError> {
        if uids.is_empty() {
            return Ok(());
        }
        let set = Self::uid_set(uids);
        if self.capabilities.iter().any(|c| c.eq_ignore_ascii_case("MOVE")) {
            let cmd = alloc::format!("UID MOVE {} \"{}\"", set, escape_imap(dest_folder));
            let resp = self.command(&cmd)?;
            if resp.contains("NO") || resp.contains("BAD") {
                return Err(ImapError::ServerError(resp));
            }
            return Ok(());
        }
        let cmd = alloc::format!("UID COPY {} \"{}\"", set, escape_imap(dest_folder));
        let resp = self.command(&cmd)?;
        if resp.contains("NO") || resp.contains("BAD") {
            return Err(ImapError::ServerError(resp));
        }
        self.store_flags_many(uids, "+FLAGS", "\\Deleted")?;
        self.expunge()
    }

    /// Delete many messages permanently (\Deleted + EXPUNGE).
    pub fn delete_messages(&mut self, uids: &[u32]) -> Result<(), ImapError> {
        self.store_flags_many(uids, "+FLAGS", "\\Deleted")?;
        self.expunge()
    }

    /// True when the server offers IDLE (RFC 2177).
    pub fn supports_idle(&self) -> bool {
        self.capabilities.iter().any(|c| c.eq_ignore_ascii_case("IDLE"))
    }

    /// Enter IDLE. The server answers with a `+` continuation; untagged
    /// updates follow until `idle_done`.
    pub fn idle_begin(&mut self) -> Result<(), ImapError> {
        let tag = self.next_tag();
        let tag_str = alloc::format!("A{:04}", tag);
        self.send_tagged(&tag_str, "IDLE")?;
        self.idle_tag = Some(tag_str);
        loop {
            let line = self.stream_mut()?.recv_line()?;
            crate::applog::trace(&alloc::format!("IMAP S: {}", line));
            if line.starts_with('+') {
                return Ok(());
            }
            if self.idle_tag.as_deref().map_or(false, |t| line.starts_with(t)) {
                self.idle_tag = None;
                return Err(ImapError::ServerError(line));
            }
        }
    }

    /// Wait up to `timeout_ms` for a server push while idling.
    pub fn idle_wait(&mut self, timeout_ms: u32) -> Result<IdleEvent, ImapError> {
        if !self.stream_mut()?.wait_readable(timeout_ms)? {
            return Ok(IdleEvent::Timeout);
        }
        let mut event = IdleEvent::Timeout;
        // Drain everything that arrived together.
        loop {
            let line = self.stream_mut()?.recv_line()?;
            crate::applog::trace(&alloc::format!("IMAP S: {}", line));
            if line.starts_with("* BYE") {
                return Err(ImapError::ServerError(line));
            }
            if line.starts_with('*') {
                let up = line.to_ascii_uppercase();
                if up.contains(" EXISTS") {
                    event = IdleEvent::NewMail;
                } else if event == IdleEvent::Timeout
                    && (up.contains(" EXPUNGE") || up.contains(" FETCH"))
                {
                    event = IdleEvent::Changed;
                }
            }
            if !self.stream_mut()?.wait_readable(0)? {
                return Ok(event);
            }
        }
    }

    /// Leave IDLE (`DONE`) and consume the tagged completion.
    pub fn idle_done(&mut self) -> Result<(), ImapError> {
        let Some(tag) = self.idle_tag.take() else {
            return Ok(());
        };
        self.stream_mut()?.send_line("DONE")?;
        crate::applog::trace("IMAP C: DONE");
        loop {
            let line = self.stream_mut()?.recv_line()?;
            if line.starts_with(&tag) {
                return Ok(());
            }
        }
    }

    /// Expunge deleted messages from the current folder.
    pub fn expunge(&mut self) -> Result<(), ImapError> {
        let resp = self.command("EXPUNGE")?;
        if resp.contains("BAD") {
            return Err(ImapError::ServerError(resp));
        }
        Ok(())
    }

    /// Create a new folder.
    pub fn create_folder(&mut self, folder: &str) -> Result<(), ImapError> {
        let cmd = alloc::format!("CREATE \"{}\"", escape_imap(folder));
        let resp = self.command(&cmd)?;
        if resp.contains("NO") || resp.contains("BAD") {
            return Err(ImapError::ServerError(resp));
        }
        Ok(())
    }

    /// Delete a folder.
    pub fn delete_folder(&mut self, folder: &str) -> Result<(), ImapError> {
        let cmd = alloc::format!("DELETE \"{}\"", escape_imap(folder));
        let resp = self.command(&cmd)?;
        if resp.contains("NO") || resp.contains("BAD") {
            return Err(ImapError::ServerError(resp));
        }
        Ok(())
    }

    /// Rename a folder.
    pub fn rename_folder(&mut self, old_name: &str, new_name: &str) -> Result<(), ImapError> {
        let cmd = alloc::format!(
            "RENAME \"{}\" \"{}\"",
            escape_imap(old_name),
            escape_imap(new_name)
        );
        let resp = self.command(&cmd)?;
        if resp.contains("NO") || resp.contains("BAD") {
            return Err(ImapError::ServerError(resp));
        }
        Ok(())
    }

    /// Append a message to a folder (e.g., save to Sent or Drafts).
    pub fn append(&mut self, folder: &str, flags: &str, message: &[u8]) -> Result<(), ImapError> {
        let cmd = alloc::format!(
            "APPEND \"{}\" ({}) {{{}}}",
            escape_imap(folder),
            flags,
            message.len()
        );
        let tag = self.next_tag();
        let tag_str = alloc::format!("A{:04}", tag);

        self.send_tagged(&tag_str, &cmd)?;

        // Server sends continuation request "+"
        let cont = self.stream_mut()?.recv_line()?;
        if !cont.starts_with('+') {
            return Err(ImapError::ServerError(cont));
        }

        // Send literal message data
        self.stream_mut()?.send_all(message)?;
        self.stream_mut()?.send_line("")?;

        // Read tagged response
        let resp = self.read_tagged_response(&tag_str)?;
        if resp.contains("NO") || resp.contains("BAD") {
            return Err(ImapError::ServerError(resp));
        }

        Ok(())
    }

    /// Get CAPABILITY.
    pub fn capability(&mut self) -> Result<(), ImapError> {
        let (untagged, _) = self.command_full("CAPABILITY")?;
        self.capabilities.clear();
        for line in &untagged {
            if line.contains("CAPABILITY") {
                for cap in line.split_whitespace() {
                    if cap != "*" && cap != "CAPABILITY" {
                        self.capabilities.push(String::from(cap));
                    }
                }
            }
        }
        Ok(())
    }

    /// NOOP (keep-alive, also gets new message notifications).
    pub fn noop(&mut self) -> Result<Vec<String>, ImapError> {
        let (untagged, _) = self.command_full("NOOP")?;
        Ok(untagged)
    }

    /// Logout and disconnect.
    pub fn logout(&mut self) {
        if self.stream.is_some() {
            let _ = self.command("LOGOUT");
            if let Some(mut s) = self.stream.take() {
                s.close();
            }
        }
    }

    /// Check if connected.
    pub fn is_connected(&self) -> bool {
        self.stream.is_some()
    }

    // --- Internal helpers ---

    fn stream_mut(&mut self) -> Result<&mut TcpStream, ImapError> {
        self.stream.as_mut().ok_or(ImapError::NotConnected)
    }

    fn next_tag(&mut self) -> u32 {
        self.tag_counter += 1;
        self.tag_counter
    }

    fn send_tagged(&mut self, tag: &str, cmd: &str) -> Result<(), ImapError> {
        let line = alloc::format!("{} {}", tag, cmd);
        if cmd.starts_with("LOGIN") || cmd.starts_with("AUTHENTICATE") {
            let verb = cmd.split_whitespace().next().unwrap_or("");
            crate::applog::trace(&alloc::format!("IMAP C: {} {} ***", tag, verb));
        } else {
            crate::applog::trace(&alloc::format!("IMAP C: {}", line));
        }
        self.stream_mut()?.send_line(&line)?;
        Ok(())
    }

    /// Send a command and return tagged response.
    fn command(&mut self, cmd: &str) -> Result<String, ImapError> {
        let (_, tagged) = self.command_full(cmd)?;
        Ok(tagged)
    }

    /// Discard partial data if the server did not complete the command.
    fn command_ok(&mut self, cmd: &str) -> Result<Vec<String>, ImapError> {
        let (lines, tagged) = self.command_full(cmd)?;
        require_ok(tagged)?;
        Ok(lines)
    }

    /// Send a command and return (untagged_lines, tagged_response).
    fn command_full(&mut self, cmd: &str) -> Result<(Vec<String>, String), ImapError> {
        let mut lines = Vec::new();
        let tagged = self.command_each(cmd, |stream| Ok((stream.recv_line()?, true)),
            |_, line, _| {
                lines.push(line);
                Ok(())
            })?;
        Ok((lines, tagged))
    }

    fn literal_command<T>(
        &mut self,
        cmd: &str,
        read: impl Fn(&mut TcpStream, String) -> Result<Option<T>, ImapError>,
    ) -> Result<Vec<T>, ImapError> {
        let mut items = Vec::new();
        self.checked_command(cmd, |stream, line, complete| {
            if let Some(item) = read(stream, require_line(line, complete)?)? {
                items.push(item);
            }
            Ok(())
        })?;
        Ok(items)
    }

    /// Drop a stream that may still hold part of a response. A completed
    /// NO or BAD leaves the stream at a response boundary.
    fn checked_command(
        &mut self,
        cmd: &str,
        read: impl FnMut(&mut TcpStream, String, bool) -> Result<(), ImapError>,
    ) -> Result<(), ImapError> {
        let tagged = self.command_each(cmd, TcpStream::recv_line_with_end, read).inspect_err(|_| {
            self.stream = None;
            self.selected_folder = None;
        })?;
        require_ok(tagged)
    }

    /// The callback consumes any remaining line fragments or literal bytes
    /// before the next response is checked for the completion tag.
    fn command_each(
        &mut self,
        cmd: &str,
        read_line: fn(&mut TcpStream) -> Result<(String, bool), ConnError>,
        mut read: impl FnMut(&mut TcpStream, String, bool) -> Result<(), ImapError>,
    ) -> Result<String, ImapError> {
        let tag = self.next_tag();
        let tag_str = alloc::format!("A{:04}", tag);

        self.send_tagged(&tag_str, cmd)?;

        loop {
            let (line, complete) = read_line(self.stream_mut()?)?;
            if line.split_ascii_whitespace().next() == Some(tag_str.as_str()) {
                crate::applog::trace(&alloc::format!("IMAP S: {}", line));
                return require_line(line, complete);
            }
            read(self.stream_mut()?, line, complete)?;
        }
    }

    fn read_tagged_response(&mut self, tag: &str) -> Result<String, ImapError> {
        loop {
            let line = self.stream_mut()?.recv_line()?;
            if line.starts_with(tag) {
                crate::applog::trace(&alloc::format!("IMAP S: {}", line));
                return Ok(line);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Parsing helpers
// ---------------------------------------------------------------------------

/// SEARCH can exceed the socket line limit. Keep only the current number
/// between chunks, and never interpret a continuation as a response tag.
fn read_search_hits(
    stream: &mut TcpStream,
    mut line: String,
    mut complete: bool,
    uids: &mut Vec<u32>,
) -> Result<(), ImapError> {
    let response = line.trim_start().strip_prefix("* ").unwrap_or("").trim_start();
    let (kind, hits) = response.split_once(|c: char| c.is_ascii_whitespace())
        .unwrap_or((response, ""));
    if !kind.eq_ignore_ascii_case("SEARCH") {
        while !complete {
            (_, complete) = stream.recv_line_with_end()?;
        }
        return Ok(());
    }
    let mut data = hits.as_bytes();
    let mut uid = Some(0u32);
    loop {
        for &b in data {
            if b.is_ascii_whitespace() {
                uids.extend(uid.filter(|&n| n != 0));
                uid = Some(0);
            } else if b.is_ascii_digit() {
                uid = uid.and_then(|n| n.checked_mul(10)?.checked_add((b - b'0') as u32));
            } else {
                uid = None;
            }
        }
        if complete {
            uids.extend(uid.filter(|&n| n != 0));
            return Ok(());
        }
        (line, complete) = stream.recv_line_with_end()?;
        data = line.as_bytes();
    }
}

fn literal_line(stream: &mut TcpStream) -> Result<String, ImapError> {
    let (line, complete) = stream.recv_line_with_end()?;
    require_line(line, complete)
}

fn require_line(line: String, complete: bool) -> Result<String, ImapError> {
    if !complete {
        return Err(ImapError::ParseError(String::from("Incomplete IMAP line")));
    }
    Ok(line)
}

fn require_ok(tagged: String) -> Result<(), ImapError> {
    if tagged.split_ascii_whitespace().nth(1).is_some_and(|s| s.eq_ignore_ascii_case("OK")) {
        Ok(())
    } else {
        Err(ImapError::ServerError(tagged))
    }
}

/// Read one quoted field, leaving any subsequent LIST extension data alone.
fn quoted_field(input: &str) -> Option<(String, &str)> {
    let mut value = String::new();
    let mut chars = input.strip_prefix('"')?.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => return Some((value, chars.as_str())),
            '\\' => match chars.next()? {
                escaped @ ('"' | '\\') => value.push(escaped),
                _ => return None,
            },
            _ => value.push(c),
        }
    }
    None
}

fn list_fields(line: &str) -> Option<(Vec<String>, Option<char>, &str)> {
    let (kind, fields) = line.strip_prefix("* ")?.split_once(' ')?;
    if !kind.eq_ignore_ascii_case("LIST") {
        return None;
    }
    let (attributes, rest) = fields.trim_start().strip_prefix('(')?.split_once(')')?;
    let flags: Vec<String> = attributes.split_ascii_whitespace().map(String::from).collect();

    // The delimiter can be quoted even when the mailbox name is an atom.
    let rest = rest.trim_start();
    let (delimiter, name_field) = if rest.starts_with('"') {
        let (separator, tail) = quoted_field(rest)?;
        let mut chars = separator.chars();
        let delimiter = chars.next()?;
        if chars.next().is_some() {
            return None;
        }
        (Some(delimiter), tail.strip_prefix(' ')?)
    } else {
        let (nil, tail) = rest.split_once(' ')?;
        if !nil.eq_ignore_ascii_case("NIL") {
            return None;
        }
        (None, tail)
    };
    Some((flags, delimiter, name_field.trim_start()))
}

/// Check the rest of an open FETCH list or LIST extension. Parentheses
/// inside quoted strings (for instance an old name) do not affect nesting.
fn after_list(mut rest: &str) -> Option<&str> {
    let mut depth = 1;
    while let Some(c) = rest.chars().next() {
        if c == '"' {
            let (_, next) = quoted_field(rest)?;
            rest = next;
            continue;
        }
        rest = &rest[c.len_utf8()..];
        if c == '(' {
            depth += 1;
        } else if c == ')' {
            depth -= 1;
            if depth == 0 {
                return Some(rest);
            }
        }
    }
    None
}

// Any attributes following a literal must be name/value pairs. A value
// may itself contain spaces, as in FLAGS (\Seen \Flagged).
fn complete_fetch_tail(mut rest: &str) -> bool {
    while let Some(field) = rest.strip_prefix(' ') {
        let Some((name, value)) = field.split_once(' ') else { return false };
        if name.is_empty() || name.contains(['(', ')']) {
            return false;
        }
        let next = if let Some(list) = value.strip_prefix('(') {
            after_list(list)
        } else if value.starts_with('"') {
            quoted_field(value).map(|(_, next)| next)
        } else {
            value.find([' ', ')']).filter(|&i| i > 0 && !value[..i].contains('('))
                .map(|i| &value[i..])
        };
        let Some(next) = next else { return false };
        rest = next;
    }
    rest.trim_end() == ")"
}

fn parse_list_response(stream: &mut TcpStream, line: String) -> Result<Option<ImapFolder>, ImapError> {
    let Some((flags, delimiter, field)) = list_fields(&line) else { return Ok(None) };
    let name = if field.starts_with('{') {
        // Keep the same size bound as the line reader for quoted names.
        let size = literal_size(field).filter(|&n| n <= 65536)
            .ok_or_else(|| ImapError::ParseError(String::from("Invalid LIST name length")))?;
        let bytes = stream.recv_exact(size)?;
        if bytes.len() != size {
            return Err(ImapError::ParseError(String::from("Incomplete LIST name")));
        }
        // The remainder may contain LIST extensions such as OLDNAME.
        let tail = literal_line(stream)?;
        let complete = tail.is_empty() || tail.strip_prefix(" (")
            .and_then(after_list).is_some_and(|rest| rest.trim().is_empty());
        if !complete || bytes.iter().any(|b| matches!(b, b'\r' | b'\n' | 0)) {
            return Err(ImapError::ParseError(String::from("Unexpected data after LIST name")));
        }
        String::from_utf8(bytes)
            .map_err(|_| ImapError::ParseError(String::from("Invalid LIST name encoding")))?
    } else if field.starts_with('"') {
        let Some((name, _)) = quoted_field(field) else { return Ok(None) };
        name
    } else {
        let Some(atom) = field.split_ascii_whitespace().next() else { return Ok(None) };
        String::from(atom)
    };
    let has_children = flags.iter().any(|f| f.eq_ignore_ascii_case("\\HasChildren"));
    let special_use = detect_special_use(&name, delimiter, &flags);
    let delimiter = delimiter.unwrap_or('/');
    Ok(Some(ImapFolder { name, delimiter, flags, has_children, special_use }))
}

fn detect_special_use(name: &str, delimiter: Option<char>, flags: &[String]) -> SpecialUse {
    // Check flags first (RFC 6154)
    for f in flags {
        match f.to_ascii_lowercase().as_str() {
            "\\sent" => return SpecialUse::Sent,
            "\\drafts" => return SpecialUse::Drafts,
            "\\trash" => return SpecialUse::Trash,
            "\\junk" => return SpecialUse::Spam,
            "\\archive" | "\\all" => return SpecialUse::Archive,
            _ => {}
        }
    }

    // INBOX is special only as a complete mailbox name. For other roles
    // use a known final component, never a substring or an ancestor.
    if name.eq_ignore_ascii_case("INBOX") {
        return SpecialUse::Inbox;
    }
    let leaf = delimiter.and_then(|sep| name.rsplit_once(sep))
        .map_or(name, |(_, leaf)| leaf);
    match leaf.to_ascii_lowercase().as_str() {
        "sent" | "sent items" | "sent mail" | "sent messages" => SpecialUse::Sent,
        "draft" | "drafts" | "entwurf" | "entwürfe" => SpecialUse::Drafts,
        "trash" | "papierkorb" | "deleted" | "deleted items" | "deleted messages" => SpecialUse::Trash,
        "spam" | "junk" | "junk mail" | "junk e-mail" | "junk email" => SpecialUse::Spam,
        "archive" | "archives" | "archiv" => SpecialUse::Archive,
        _ => SpecialUse::None,
    }
}

#[derive(Default)]
struct FetchMetadata {
    uid: Option<u32>,
    size: u64,
    flags: u32,
}

/// Only top-level fields identify a message. User-defined flag names may
/// themselves be UID or RFC822.SIZE followed by a numeric keyword.
fn fetch_metadata(prefix: &str, tail: &str) -> FetchMetadata {
    let mut meta = FetchMetadata::default();
    for line in [prefix, tail] {
        let mut fields = line.split_ascii_whitespace();
        while let Some(field) = fields.next() {
            match field.trim_start_matches('(') {
                "UID" => {
                    meta.uid = fields.next().and_then(|v| v.trim_end_matches(')').parse().ok())
                        .filter(|&uid| uid != 0);
                }
                "RFC822.SIZE" => {
                    meta.size = fields.next().and_then(|v| v.trim_end_matches(')').parse().ok())
                        .unwrap_or(0);
                }
                "FLAGS" => {
                    for flag in fields.by_ref() {
                        meta.flags |= match flag.trim_matches(['(', ')']) {
                            "\\SEEN" => FLAG_SEEN,
                            "\\ANSWERED" => FLAG_ANSWERED,
                            "\\FLAGGED" => FLAG_FLAGGED,
                            "\\DELETED" => FLAG_DELETED,
                            "\\DRAFT" => FLAG_DRAFT,
                            _ => 0,
                        };
                        if flag.ends_with(')') {
                            break;
                        }
                    }
                }
                _ => {}
            }
        }
    }
    meta
}

/// Callers request individual UIDs, comma lists, or inclusive ranges.
/// The server resolves the highest UID (*) in an open range.
fn uid_requested(set: &str, uid: u32) -> bool {
    set.split(',').any(|part| {
        if let Some((a, b)) = part.split_once(':') {
            let bound = |v: &str| if v == "*" { Some(u32::MAX) } else { v.parse().ok() };
            matches!((bound(a), bound(b)), (Some(x), Some(y)) if (x.min(y)..=x.max(y)).contains(&uid))
        } else {
            part == "*" || part.parse::<u32>() == Ok(uid)
        }
    })
}

fn literal_size(field: &str) -> Option<usize> {
    let digits = field.strip_prefix('{')?.strip_suffix('}')?;
    if !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

fn escape_imap(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if c == '"' || c == '\\' {
            out.push('\\');
        }
        out.push(c);
    }
    out
}
