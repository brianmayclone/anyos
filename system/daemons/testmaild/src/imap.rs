// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! IMAP4rev1 subset spoken by anyMail (LOGIN, LIST, SELECT, UID FETCH/SEARCH/
//! STORE/COPY, EXPUNGE, APPEND, CREATE/DELETE/RENAME, STATUS, NOOP, LOGOUT).

use anyos_std::{format, String, Vec};

use crate::store::*;

pub struct ImapSession {
    pub authed: bool,
    pub selected: Option<usize>,
    /// Waiting for the literal of an APPEND.
    pub literal: Option<Literal>,
    pub close: bool,
}

pub struct Literal {
    pub tag: String,
    pub folder: String,
    pub flags: u32,
    pub remaining: usize,
    pub data: Vec<u8>,
}

impl ImapSession {
    pub fn new() -> Self {
        Self { authed: false, selected: None, literal: None, close: false }
    }
}

pub fn greeting() -> &'static str {
    "* OK [CAPABILITY IMAP4rev1 UIDPLUS CHILDREN] anyOS test mail server ready\r\n"
}

/// Split an IMAP argument string into tokens. Quoted strings lose their
/// quotes; parenthesised groups are kept whole (including parentheses).
fn tokens(s: &str) -> Vec<String> {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b' ' => i += 1,
            b'"' => {
                i += 1;
                let mut t = Vec::new();
                while i < b.len() && b[i] != b'"' {
                    if b[i] == b'\\' && i + 1 < b.len() {
                        i += 1;
                    }
                    t.push(b[i]);
                    i += 1;
                }
                i += 1;
                out.push(String::from_utf8_lossy(&t).into_owned());
            }
            b'(' => {
                let start = i;
                let mut depth = 0;
                let mut quoted = false;
                while i < b.len() {
                    match b[i] {
                        b'"' => quoted = !quoted,
                        b'(' if !quoted => depth += 1,
                        b')' if !quoted => {
                            depth -= 1;
                            if depth == 0 {
                                i += 1;
                                break;
                            }
                        }
                        _ => {}
                    }
                    i += 1;
                }
                out.push(String::from_utf8_lossy(&b[start..i.min(b.len())]).into_owned());
            }
            _ => {
                let start = i;
                // Atoms may contain [...] sections with spaces/parentheses.
                let mut bracket = 0;
                while i < b.len() && (b[i] != b' ' || bracket > 0) {
                    if b[i] == b'[' {
                        bracket += 1;
                    } else if b[i] == b']' && bracket > 0 {
                        bracket -= 1;
                    }
                    i += 1;
                }
                out.push(String::from_utf8_lossy(&b[start..i]).into_owned());
            }
        }
    }
    out
}

fn flags_to_str(f: u32) -> String {
    let mut v: Vec<&str> = Vec::new();
    if f & F_SEEN != 0 { v.push("\\Seen"); }
    if f & F_ANSWERED != 0 { v.push("\\Answered"); }
    if f & F_FLAGGED != 0 { v.push("\\Flagged"); }
    if f & F_DELETED != 0 { v.push("\\Deleted"); }
    if f & F_DRAFT != 0 { v.push("\\Draft"); }
    let mut s = String::from("(");
    for (i, x) in v.iter().enumerate() {
        if i > 0 { s.push(' '); }
        s.push_str(x);
    }
    s.push(')');
    s
}

fn parse_flags(s: &str) -> u32 {
    let mut f = 0;
    for w in s.trim_matches(|c| c == '(' || c == ')').split_whitespace() {
        match w.to_ascii_lowercase().as_str() {
            "\\seen" => f |= F_SEEN,
            "\\answered" => f |= F_ANSWERED,
            "\\flagged" => f |= F_FLAGGED,
            "\\deleted" => f |= F_DELETED,
            "\\draft" => f |= F_DRAFT,
            _ => {}
        }
    }
    f
}

/// Does `uid` match a UID set like `1:*`, `5`, `2,4:6`?
fn in_set(set: &str, uid: u32, max: u32) -> bool {
    for part in set.split(',') {
        let num = |x: &str| if x == "*" { Some(max) } else { x.parse::<u32>().ok() };
        if let Some((a, b)) = part.split_once(':') {
            if let (Some(a), Some(b)) = (num(a), num(b)) {
                let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
                if uid >= lo && uid <= hi { return true; }
            }
        } else if num(part) == Some(uid) {
            return true;
        }
    }
    false
}

/// Header block (without the empty separator line) and the byte offset of the body.
pub fn split_message(data: &[u8]) -> (&[u8], usize) {
    for i in 0..data.len().saturating_sub(3) {
        if &data[i..i + 4] == b"\r\n\r\n" {
            return (&data[..i + 2], i + 4);
        }
    }
    (data, data.len())
}

/// Value of header `name` (unfolded), if present.
pub fn header_value(hdr: &[u8], name: &str) -> Option<String> {
    let text = String::from_utf8_lossy(hdr).into_owned();
    let mut cur: Option<String> = None;
    for line in text.split("\r\n") {
        if line.starts_with(' ') || line.starts_with('\t') {
            if let Some(c) = cur.as_mut() {
                c.push(' ');
                c.push_str(line.trim());
            }
            continue;
        }
        if let Some(c) = cur.take() {
            return Some(c);
        }
        if let Some((k, v)) = line.split_once(':') {
            if k.eq_ignore_ascii_case(name) {
                cur = Some(String::from(v.trim()));
            }
        }
    }
    cur
}

/// Selected header fields in original order, with continuation lines.
fn filter_headers(hdr: &[u8], wanted: &[String]) -> Vec<u8> {
    let text = String::from_utf8_lossy(hdr).into_owned();
    let mut out = Vec::new();
    let mut keep = false;
    for line in text.split("\r\n") {
        if line.is_empty() {
            continue;
        }
        if line.starts_with(' ') || line.starts_with('\t') {
            if keep {
                out.extend_from_slice(line.as_bytes());
                out.extend_from_slice(b"\r\n");
            }
            continue;
        }
        keep = line
            .split_once(':')
            .map(|(k, _)| wanted.iter().any(|w| w.eq_ignore_ascii_case(k)))
            .unwrap_or(false);
        if keep {
            out.extend_from_slice(line.as_bytes());
            out.extend_from_slice(b"\r\n");
        }
    }
    out
}

fn contains_ci(hay: &[u8], needle: &str) -> bool {
    let h = String::from_utf8_lossy(hay).to_ascii_lowercase();
    h.contains(&needle.to_ascii_lowercase())
}

fn search_match(m: &Msg, seq: usize, max_uid: u32, crit: &[String]) -> bool {
    let (hdr, body_off) = split_message(&m.data);
    let mut i = 0;
    while i < crit.len() {
        let c = crit[i].to_ascii_uppercase();
        let arg = |n: usize| crit.get(i + n).map(|s| s.as_str()).unwrap_or("");
        let ok = match c.as_str() {
            "ALL" => true,
            "SEEN" => m.flags & F_SEEN != 0,
            "UNSEEN" => m.flags & F_SEEN == 0,
            "FLAGGED" => m.flags & F_FLAGGED != 0,
            "UNFLAGGED" => m.flags & F_FLAGGED == 0,
            "DELETED" => m.flags & F_DELETED != 0,
            "UNDELETED" => m.flags & F_DELETED == 0,
            "ANSWERED" => m.flags & F_ANSWERED != 0,
            "UNANSWERED" => m.flags & F_ANSWERED == 0,
            "DRAFT" => m.flags & F_DRAFT != 0,
            "UID" => { let r = in_set(arg(1), m.uid, max_uid); i += 1; r }
            "SUBJECT" | "FROM" | "TO" | "CC" => {
                let v = header_value(hdr, &c).unwrap_or_default();
                let r = v.to_ascii_lowercase().contains(&arg(1).to_ascii_lowercase());
                i += 1;
                r
            }
            "HEADER" => {
                let v = header_value(hdr, arg(1)).unwrap_or_default();
                let r = v.to_ascii_lowercase().contains(&arg(2).to_ascii_lowercase());
                i += 2;
                r
            }
            "BODY" => { let r = contains_ci(&m.data[body_off..], arg(1)); i += 1; r }
            "TEXT" => { let r = contains_ci(&m.data, arg(1)); i += 1; r }
            _ => {
                // Sequence set (e.g. "1:*") or unknown key: be permissive.
                if c.chars().next().map(|x| x.is_ascii_digit() || x == '*').unwrap_or(false) {
                    in_set(&c, seq as u32, max_uid)
                } else {
                    true
                }
            }
        };
        if !ok {
            return false;
        }
        i += 1;
    }
    true
}

fn status_line(f: &Folder) -> (u32, u32) {
    let unseen = f.msgs.iter().filter(|m| m.flags & F_SEEN == 0).count() as u32;
    (f.msgs.len() as u32, unseen)
}

/// Build the FETCH response for one message.
fn fetch_one(seq: usize, m: &Msg, items: &str, out: &mut Vec<u8>) {
    let up = items.to_ascii_uppercase();
    let mut head = format!("* {} FETCH (UID {}", seq, m.uid);
    if up.contains("FLAGS") {
        head.push_str(&format!(" FLAGS {}", flags_to_str(m.flags)));
    }
    if up.contains("RFC822.SIZE") {
        head.push_str(&format!(" RFC822.SIZE {}", m.data.len()));
    }
    let (hdr, body_off) = split_message(&m.data);
    let payload: Option<(String, Vec<u8>)> = if let Some(p) = up.find("HEADER.FIELDS") {
        let rest = &items[p..];
        let wanted: Vec<String> = match (rest.find('('), rest.find(')')) {
            (Some(a), Some(b)) if a < b => rest[a + 1..b].split_whitespace().map(String::from).collect(),
            _ => Vec::new(),
        };
        let mut d = filter_headers(hdr, &wanted);
        d.extend_from_slice(b"\r\n");
        let list = wanted.join(" ");
        Some((format!("BODY[HEADER.FIELDS ({})]", list), d))
    } else if up.contains("BODY[HEADER]") || up.contains("BODY.PEEK[HEADER]") {
        Some((String::from("BODY[HEADER]"), m.data[..body_off].to_vec()))
    } else if up.contains("BODY[TEXT]") || up.contains("BODY.PEEK[TEXT]") {
        Some((String::from("BODY[TEXT]"), m.data[body_off..].to_vec()))
    } else if up.contains("BODY[]") || up.contains("BODY.PEEK[]") || up.contains("RFC822") && !up.contains("RFC822.SIZE") {
        Some((String::from("BODY[]"), m.data.clone()))
    } else {
        None
    };
    match payload {
        Some((label, data)) => {
            head.push_str(&format!(" {} {{{}}}\r\n", label, data.len()));
            out.extend_from_slice(head.as_bytes());
            out.extend_from_slice(&data);
            out.extend_from_slice(b")\r\n");
        }
        None => {
            head.push_str(")\r\n");
            out.extend_from_slice(head.as_bytes());
        }
    }
}

/// Handle one complete command line. Appends the reply bytes to `out`.
pub fn handle_line(sess: &mut ImapSession, store: &mut Store, line: &str, out: &mut Vec<u8>) {
    let line = line.trim_end_matches(|c| c == '\r' || c == '\n');
    let (tag, rest) = match line.split_once(' ') {
        Some((t, r)) => (t, r),
        None => (line, ""),
    };
    let (cmd, args) = match rest.split_once(' ') {
        Some((c, a)) => (c.to_ascii_uppercase(), a),
        None => (rest.to_ascii_uppercase(), ""),
    };
    let mut reply = |s: &str, out: &mut Vec<u8>| out.extend_from_slice(s.as_bytes());

    match cmd.as_str() {
        "CAPABILITY" => {
            reply("* CAPABILITY IMAP4rev1 UIDPLUS CHILDREN\r\n", out);
            reply(&format!("{} OK done\r\n", tag), out);
        }
        "NOOP" | "CHECK" => reply(&format!("{} OK done\r\n", tag), out),
        "LOGOUT" => {
            reply("* BYE anyOS test mail server signing off\r\n", out);
            reply(&format!("{} OK done\r\n", tag), out);
            sess.close = true;
        }
        "LOGIN" => {
            let t = tokens(args);
            let user = t.get(0).map(|s| s.as_str()).unwrap_or("");
            let pass = t.get(1).map(|s| s.as_str()).unwrap_or("");
            if (user.eq_ignore_ascii_case(ACCOUNT_USER) || user == "test") && pass == ACCOUNT_PASS {
                sess.authed = true;
                reply(&format!("{} OK [CAPABILITY IMAP4rev1 UIDPLUS CHILDREN] logged in\r\n", tag), out);
            } else {
                reply(&format!("{} NO LOGIN failed: wrong user or password\r\n", tag), out);
            }
        }
        _ if !sess.authed => {
            reply(&format!("{} BAD authenticate first\r\n", tag), out);
        }
        "LIST" | "LSUB" => {
            let t = tokens(args);
            let pattern = t.get(1).map(|s| s.as_str()).unwrap_or("*");
            for f in &store.folders {
                if pattern != "*" && pattern != "%" && !f.name.eq_ignore_ascii_case(pattern) {
                    continue;
                }
                let flags = if f.special.is_empty() {
                    String::from("\\HasNoChildren")
                } else {
                    format!("\\HasNoChildren {}", f.special)
                };
                reply(&format!("* {} ({}) \"/\" \"{}\"\r\n", cmd, flags, f.name), out);
            }
            reply(&format!("{} OK done\r\n", tag), out);
        }
        "SUBSCRIBE" | "UNSUBSCRIBE" => reply(&format!("{} OK done\r\n", tag), out),
        "STATUS" => {
            let t = tokens(args);
            match t.get(0).and_then(|n| store.find(n)) {
                Some(i) => {
                    let f = &store.folders[i];
                    let (n, unseen) = status_line(f);
                    reply(
                        &format!(
                            "* STATUS \"{}\" (MESSAGES {} UIDNEXT {} UNSEEN {})\r\n{} OK done\r\n",
                            f.name, n, f.uidnext, unseen, tag
                        ),
                        out,
                    );
                }
                None => reply(&format!("{} NO no such mailbox\r\n", tag), out),
            }
        }
        "SELECT" | "EXAMINE" => {
            let t = tokens(args);
            match t.get(0).and_then(|n| store.find(n)) {
                Some(i) => {
                    sess.selected = Some(i);
                    let f = &store.folders[i];
                    reply("* FLAGS (\\Seen \\Answered \\Flagged \\Deleted \\Draft)\r\n", out);
                    reply(&format!("* {} EXISTS\r\n* 0 RECENT\r\n", f.msgs.len()), out);
                    reply("* OK [PERMANENTFLAGS (\\Seen \\Answered \\Flagged \\Deleted \\Draft \\*)] flags\r\n", out);
                    reply("* OK [UIDVALIDITY 1] valid\r\n", out);
                    reply(&format!("* OK [UIDNEXT {}] next\r\n", f.uidnext), out);
                    reply(&format!("{} OK [READ-WRITE] done\r\n", tag), out);
                }
                None => {
                    sess.selected = None;
                    reply(&format!("{} NO no such mailbox\r\n", tag), out);
                }
            }
        }
        "CREATE" => {
            let t = tokens(args);
            let name = t.get(0).map(|s| s.as_str()).unwrap_or("");
            if store.create(name) {
                reply(&format!("{} OK done\r\n", tag), out);
            } else {
                reply(&format!("{} NO cannot create mailbox\r\n", tag), out);
            }
        }
        "DELETE" => {
            let t = tokens(args);
            match t.get(0).and_then(|n| store.find(n)) {
                Some(i) if i > 0 => {
                    store.folders.remove(i);
                    sess.selected = None;
                    reply(&format!("{} OK done\r\n", tag), out);
                }
                _ => reply(&format!("{} NO cannot delete mailbox\r\n", tag), out),
            }
        }
        "RENAME" => {
            let t = tokens(args);
            let (from, to) = (t.get(0), t.get(1));
            match (from.and_then(|n| store.find(n)), to) {
                (Some(i), Some(to)) if i > 0 && store.find(to).is_none() => {
                    store.folders[i].name = to.clone();
                    reply(&format!("{} OK done\r\n", tag), out);
                }
                _ => reply(&format!("{} NO cannot rename mailbox\r\n", tag), out),
            }
        }
        "APPEND" => {
            // APPEND "folder" [(flags)] [date] {N}
            let t = tokens(args);
            let lit = t.last().and_then(|l| {
                l.trim_start_matches('{').trim_end_matches('}').trim_end_matches('+').parse::<usize>().ok()
            });
            let folder = t.get(0).cloned().unwrap_or_default();
            let flags = t.iter().find(|x| x.starts_with('(')).map(|x| parse_flags(x)).unwrap_or(0);
            match (lit, store.find(&folder)) {
                (Some(n), Some(_)) => {
                    sess.literal = Some(Literal { tag: String::from(tag), folder, flags, remaining: n, data: Vec::new() });
                    reply("+ Ready for literal data\r\n", out);
                }
                (_, None) => reply(&format!("{} NO [TRYCREATE] no such mailbox\r\n", tag), out),
                _ => reply(&format!("{} BAD invalid APPEND\r\n", tag), out),
            }
        }
        "CLOSE" => {
            if let Some(i) = sess.selected.take() {
                store.folders[i].msgs.retain(|m| m.flags & F_DELETED == 0);
            }
            reply(&format!("{} OK done\r\n", tag), out);
        }
        "EXPUNGE" => match sess.selected {
            Some(i) => {
                let f = &mut store.folders[i];
                let mut seq = 1;
                let mut idx = 0;
                while idx < f.msgs.len() {
                    if f.msgs[idx].flags & F_DELETED != 0 {
                        f.msgs.remove(idx);
                        reply(&format!("* {} EXPUNGE\r\n", seq), out);
                    } else {
                        idx += 1;
                        seq += 1;
                    }
                }
                reply(&format!("{} OK done\r\n", tag), out);
            }
            None => reply(&format!("{} BAD no mailbox selected\r\n", tag), out),
        },
        "UID" | "FETCH" | "STORE" | "SEARCH" | "COPY" => {
            let Some(sel) = sess.selected else {
                reply(&format!("{} BAD no mailbox selected\r\n", tag), out);
                return;
            };
            // "UID FETCH ..." → sub-command; plain FETCH uses sequence numbers.
            let (sub, sub_args, by_uid) = if cmd == "UID" {
                match args.split_once(' ') {
                    Some((s, a)) => (s.to_ascii_uppercase(), a, true),
                    None => (String::new(), "", true),
                }
            } else {
                (cmd.clone(), args, false)
            };
            let max_uid = store.folders[sel].uidnext.saturating_sub(1);
            let n_msgs = store.folders[sel].msgs.len() as u32;
            match sub.as_str() {
                "FETCH" => {
                    let (set, items) = sub_args.split_once(' ').unwrap_or((sub_args, ""));
                    let f = &mut store.folders[sel];
                    for idx in 0..f.msgs.len() {
                        let key = if by_uid { f.msgs[idx].uid } else { idx as u32 + 1 };
                        let max = if by_uid { max_uid } else { n_msgs };
                        if in_set(set, key, max) {
                            let up = items.to_ascii_uppercase();
                            let marks_seen = up.contains("BODY[") && !up.contains("BODY.PEEK[")
                                || up.contains("RFC822") && !up.contains("RFC822.SIZE") && !up.contains("PEEK");
                            if marks_seen {
                                f.msgs[idx].flags |= F_SEEN;
                            }
                            let m = &f.msgs[idx];
                            fetch_one(idx + 1, m, items, out);
                        }
                    }
                    reply(&format!("{} OK done\r\n", tag), out);
                }
                "SEARCH" => {
                    let crit = tokens(sub_args);
                    let f = &store.folders[sel];
                    let mut res = String::from("* SEARCH");
                    for (idx, m) in f.msgs.iter().enumerate() {
                        // Use "UID a:b" semantics: `UID 5:*` must also match the last UID.
                        if search_match(m, idx + 1, max_uid, &crit) {
                            res.push(' ');
                            res.push_str(&format!("{}", if by_uid { m.uid } else { idx as u32 + 1 }));
                        }
                    }
                    res.push_str("\r\n");
                    reply(&res, out);
                    reply(&format!("{} OK done\r\n", tag), out);
                }
                "STORE" => {
                    let t = tokens(sub_args);
                    let set = t.get(0).map(|s| s.as_str()).unwrap_or("");
                    let action = t.get(1).map(|s| s.to_ascii_uppercase()).unwrap_or_default();
                    let fl = parse_flags(t.get(2).map(|s| s.as_str()).unwrap_or(""));
                    let silent = action.contains("SILENT");
                    let f = &mut store.folders[sel];
                    for idx in 0..f.msgs.len() {
                        let key = if by_uid { f.msgs[idx].uid } else { idx as u32 + 1 };
                        let max = if by_uid { max_uid } else { n_msgs };
                        if !in_set(set, key, max) {
                            continue;
                        }
                        let m = &mut f.msgs[idx];
                        if action.starts_with("+FLAGS") {
                            m.flags |= fl;
                        } else if action.starts_with("-FLAGS") {
                            m.flags &= !fl;
                        } else {
                            m.flags = fl;
                        }
                        if !silent {
                            reply(&format!("* {} FETCH (UID {} FLAGS {})\r\n", idx + 1, m.uid, flags_to_str(m.flags)), out);
                        }
                    }
                    reply(&format!("{} OK done\r\n", tag), out);
                }
                "COPY" => {
                    let t = tokens(sub_args);
                    let set = t.get(0).map(|s| s.as_str()).unwrap_or("");
                    let Some(dst) = t.get(1).and_then(|n| store.find(n)) else {
                        reply(&format!("{} NO [TRYCREATE] no such mailbox\r\n", tag), out);
                        return;
                    };
                    let mut copies: Vec<(Vec<u8>, u32)> = Vec::new();
                    for (idx, m) in store.folders[sel].msgs.iter().enumerate() {
                        let key = if by_uid { m.uid } else { idx as u32 + 1 };
                        let max = if by_uid { max_uid } else { n_msgs };
                        if in_set(set, key, max) {
                            copies.push((m.data.clone(), m.flags & !F_DELETED));
                        }
                    }
                    for (d, fl) in copies {
                        store.folders[dst].append(&d, fl);
                    }
                    reply(&format!("{} OK done\r\n", tag), out);
                }
                _ => reply(&format!("{} BAD unknown UID command\r\n", tag), out),
            }
        }
        _ => reply(&format!("{} BAD unknown command\r\n", tag), out),
    }
}

/// Feed raw bytes that belong to a pending APPEND literal. Returns the
/// number of bytes consumed. Completes the append when all data arrived.
pub fn feed_literal(sess: &mut ImapSession, store: &mut Store, buf: &[u8], out: &mut Vec<u8>) -> usize {
    let Some(lit) = sess.literal.as_mut() else { return 0 };
    let take = lit.remaining.min(buf.len());
    lit.data.extend_from_slice(&buf[..take]);
    lit.remaining -= take;
    if lit.remaining == 0 {
        let lit = sess.literal.take().unwrap();
        match store.find(&lit.folder) {
            Some(i) => {
                store.folders[i].append(&lit.data, lit.flags);
                out.extend_from_slice(format!("{} OK done\r\n", lit.tag).as_bytes());
            }
            None => out.extend_from_slice(format!("{} NO [TRYCREATE] no such mailbox\r\n", lit.tag).as_bytes()),
        }
    }
    take
}
