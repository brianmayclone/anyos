// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! iCalendar invitations in mail (iTIP, RFC 5546): reading a `text/calendar`
//! part and building the REPLY that accepts, tentatively accepts or declines.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

/// The parts of an invitation anyMail shows and answers.
#[derive(Clone, Default, Debug)]
pub struct Invite {
    /// `REQUEST`, `CANCEL`, `REPLY`, ... (empty when the part has none).
    pub method: String,
    pub uid: String,
    pub summary: String,
    pub location: String,
    pub organizer: String,
    pub organizer_name: String,
    /// Complete `DTSTART...` / `DTEND...` content lines (for the reply).
    pub dtstart_line: String,
    pub dtend_line: String,
    pub sequence: u32,
    /// Readable start and end, `YYYY-MM-DD HH:MM` or `YYYY-MM-DD` for all-day.
    pub start: String,
    pub end: String,
    pub utc: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Accept,
    Tentative,
    Decline,
}

impl Answer {
    pub fn partstat(self) -> &'static str {
        match self {
            Answer::Accept => "ACCEPTED",
            Answer::Tentative => "TENTATIVE",
            Answer::Decline => "DECLINED",
        }
    }
    /// Prefix of the reply subject.
    pub fn subject_prefix(self) -> &'static str {
        match self {
            Answer::Accept => "Accepted",
            Answer::Tentative => "Tentative",
            Answer::Decline => "Declined",
        }
    }
}

fn unfold(text: &str) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for raw in text.split('\n') {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        if (line.starts_with(' ') || line.starts_with('\t')) && !lines.is_empty() {
            lines.last_mut().unwrap().push_str(&line[1..]);
        } else {
            lines.push(String::from(line));
        }
    }
    lines
}

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c == '\\' {
            match it.next() {
                Some('n') | Some('N') => out.push('\n'),
                Some(o) => out.push(o),
                None => {}
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            ';' => out.push_str("\\;"),
            ',' => out.push_str("\\,"),
            '\n' => out.push_str("\\n"),
            '\r' => {}
            _ => out.push(c),
        }
    }
    out
}

/// `NAME;PARAMS:value` -> (NAME, PARAMS, value). The colon inside a quoted
/// parameter value does not count.
fn split_line(line: &str) -> Option<(String, &str, &str)> {
    let mut in_q = false;
    let mut colon = None;
    for (i, c) in line.char_indices() {
        match c {
            '"' => in_q = !in_q,
            ':' if !in_q => {
                colon = Some(i);
                break;
            }
            _ => {}
        }
    }
    let colon = colon?;
    let head = &line[..colon];
    let value = &line[colon + 1..];
    let (name, params) = match head.find(';') {
        Some(i) => (&head[..i], &head[i + 1..]),
        None => (head, ""),
    };
    Some((name.to_ascii_uppercase(), params, value))
}

fn param<'a>(params: &'a str, key: &str) -> Option<&'a str> {
    for p in params.split(';') {
        if let Some((k, v)) = p.split_once('=') {
            if k.eq_ignore_ascii_case(key) {
                return Some(v.trim_matches('"'));
            }
        }
    }
    None
}

fn mailto_of(value: &str) -> String {
    let v = value.trim();
    let v = if v.len() >= 7 && v[..7].eq_ignore_ascii_case("mailto:") { &v[7..] } else { v };
    String::from(v)
}

/// `20261224T093000Z` / `20261224` -> (`2026-12-24 09:30`, utc).
fn readable(value: &str) -> (String, bool) {
    let v = value.trim();
    let b = v.as_bytes();
    if b.len() < 8 || !b[..8].iter().all(|c| c.is_ascii_digit()) {
        return (String::from(v), false);
    }
    let mut s = format!("{}-{}-{}", &v[0..4], &v[4..6], &v[6..8]);
    let mut utc = false;
    if b.len() >= 13 && b[8] == b'T' && b[9..13].iter().all(|c| c.is_ascii_digit()) {
        s.push_str(&format!(" {}:{}", &v[9..11], &v[11..13]));
        utc = v.ends_with('Z');
    }
    (s, utc)
}

/// Read the first VEVENT of an iCalendar text.
pub fn parse(text: &str) -> Option<Invite> {
    let mut inv = Invite::default();
    let mut in_event = false;
    let mut seen = false;
    for line in unfold(text) {
        let Some((name, params, value)) = split_line(&line) else { continue };
        match name.as_str() {
            "METHOD" if !in_event => inv.method = value.trim().to_ascii_uppercase(),
            "BEGIN" if value.trim().eq_ignore_ascii_case("VEVENT") => {
                if seen {
                    break;
                }
                in_event = true;
                seen = true;
            }
            "END" if value.trim().eq_ignore_ascii_case("VEVENT") => in_event = false,
            _ if !in_event => {}
            "UID" => inv.uid = String::from(value.trim()),
            "SUMMARY" => inv.summary = unescape(value),
            "LOCATION" => inv.location = unescape(value),
            "SEQUENCE" => inv.sequence = value.trim().parse().unwrap_or(0),
            "ORGANIZER" => {
                inv.organizer = mailto_of(value);
                inv.organizer_name = String::from(param(params, "CN").unwrap_or(""));
            }
            "DTSTART" => {
                let (r, utc) = readable(value);
                inv.start = r;
                inv.utc = utc;
                inv.dtstart_line = line.clone();
            }
            "DTEND" => {
                inv.end = readable(value).0;
                inv.dtend_line = line.clone();
            }
            _ => {}
        }
    }
    if !seen || inv.uid.is_empty() {
        return None;
    }
    Some(inv)
}

impl Invite {
    /// One line "2026-12-24 09:30 - 10:30 (UTC)" for the banner.
    pub fn when_text(&self) -> String {
        let mut s = self.start.clone();
        if !self.end.is_empty() {
            let end = if self.end.len() > 10 && self.end[..10] == self.start[..self.start.len().min(10)] {
                &self.end[11..]
            } else {
                &self.end[..]
            };
            s.push_str(" - ");
            s.push_str(end);
        }
        if self.utc {
            s.push_str(" (UTC)");
        }
        s
    }

    /// Organizers cancel with METHOD:CANCEL; those need no answer.
    pub fn needs_answer(&self) -> bool {
        self.method.is_empty() || self.method == "REQUEST"
    }
}

/// The iCalendar object of the answer (`METHOD:REPLY`).
pub fn build_reply(inv: &Invite, attendee: &str, attendee_name: &str, answer: Answer, stamp: &str) -> String {
    let mut s = String::new();
    s.push_str("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//anyOS//anyMail//EN\r\nMETHOD:REPLY\r\nBEGIN:VEVENT\r\n");
    s.push_str(&format!("UID:{}\r\n", inv.uid));
    s.push_str(&format!("DTSTAMP:{}\r\n", stamp));
    s.push_str(&format!("SEQUENCE:{}\r\n", inv.sequence));
    if !inv.dtstart_line.is_empty() {
        s.push_str(&inv.dtstart_line);
        s.push_str("\r\n");
    }
    if !inv.dtend_line.is_empty() {
        s.push_str(&inv.dtend_line);
        s.push_str("\r\n");
    }
    if !inv.summary.is_empty() {
        s.push_str(&format!("SUMMARY:{}\r\n", escape(&inv.summary)));
    }
    if inv.organizer_name.is_empty() {
        s.push_str(&format!("ORGANIZER:mailto:{}\r\n", inv.organizer));
    } else {
        s.push_str(&format!("ORGANIZER;CN=\"{}\":mailto:{}\r\n", inv.organizer_name.replace('"', ""), inv.organizer));
    }
    if attendee_name.is_empty() {
        s.push_str(&format!("ATTENDEE;PARTSTAT={}:mailto:{}\r\n", answer.partstat(), attendee));
    } else {
        s.push_str(&format!(
            "ATTENDEE;CN=\"{}\";PARTSTAT={}:mailto:{}\r\n",
            attendee_name.replace('"', ""),
            answer.partstat(),
            attendee
        ));
    }
    s.push_str("END:VEVENT\r\nEND:VCALENDAR\r\n");
    s
}
