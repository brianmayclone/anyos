// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! testmaild — tiny IMAP + SMTP test server for anyMail.
//!
//! Account `test@anyos` / password `test`, IMAP on port 143, SMTP on port 25
//! (plain text, no TLS). The mailbox lives in memory and starts with three
//! sample mails. Every mail sent through the SMTP port is answered by an
//! automatic reply in the INBOX of the test account.
//!
//! Usage: `testmaild [--imap-port N] [--smtp-port N] [--examples-de | --examples-en]`

#![no_std]
#![no_main]

anyos_std::entry!(main);

use anyos_std::{fs, net, process, String, Vec};

const LOG_PATH: &str = "/tmp/testmaild.log";
static mut LOG: String = String::new();

/// Print to the serial console and keep the last lines in `/tmp/testmaild.log`
/// so anyMail can show why the server did not come up.
fn log(msg: &str) {
    anyos_std::println!("testmaild: {}", msg);
    // Single-threaded process: no data race.
    unsafe {
        let l = &mut *core::ptr::addr_of_mut!(LOG);
        l.push_str(msg);
        l.push('\n');
        if l.len() > 3000 {
            let cut = l.len() - 2000;
            let cut = (cut..l.len()).find(|i| l.is_char_boundary(*i)).unwrap_or(l.len());
            *l = String::from(&l[cut..]);
        }
        let _ = fs::write_bytes(LOG_PATH, l.as_bytes());
    }
}

macro_rules! println {
    ($($a:tt)*) => { log(&anyos_std::format!($($a)*)) };
}

mod assets;
mod imap;
mod smtp;
mod examples;
mod store;

enum Kind {
    Imap(imap::ImapSession),
    Smtp(smtp::SmtpSession),
}

struct Conn {
    sock: u32,
    kind: Kind,
    inbuf: Vec<u8>,
    /// Swallow the CRLF that ends an APPEND command after its literal.
    eat_crlf: bool,
}

fn send_all(sock: u32, data: &[u8]) -> bool {
    let mut off = 0;
    let mut stalls = 0;
    while off < data.len() {
        let n = net::tcp_send(sock, &data[off..]);
        if n == u32::MAX {
            return false;
        }
        if n == 0 {
            stalls += 1;
            if stalls > 500 {
                return false;
            }
            process::sleep(2);
        }
        off += n as usize;
    }
    true
}

fn arg_port(raw: &str, name: &str, default: u16) -> u16 {
    let mut it = raw.split_whitespace();
    while let Some(w) = it.next() {
        if w == name {
            if let Some(v) = it.next().and_then(|v| v.parse().ok()) {
                return v;
            }
        }
    }
    default
}

/// Process buffered input of a connection. Returns false when it should close.
fn pump(c: &mut Conn, store: &mut store::Store, serial: &mut u32) -> bool {
    let mut out: Vec<u8> = Vec::new();
    loop {
        if c.eat_crlf {
            if c.inbuf.starts_with(b"\r\n") {
                c.inbuf.drain(..2);
            } else if c.inbuf.starts_with(b"\n") {
                c.inbuf.drain(..1);
            } else if c.inbuf.as_slice() == b"\r" || c.inbuf.is_empty() {
                break; // wait for the rest of the line break
            }
            c.eat_crlf = false;
        }
        if let Kind::Imap(s) = &mut c.kind {
            if s.literal.is_some() {
                if c.inbuf.is_empty() {
                    break;
                }
                let n = imap::feed_literal(s, store, &c.inbuf, &mut out);
                c.inbuf.drain(..n);
                if s.literal.is_none() {
                    c.eat_crlf = true;
                }
                continue;
            }
        }
        let Some(pos) = c.inbuf.iter().position(|b| *b == b'\n') else { break };
        let line_bytes: Vec<u8> = c.inbuf.drain(..=pos).collect();
        let line = String::from_utf8_lossy(&line_bytes).into_owned();
        let before = out.len();
        let in_smtp_data = matches!(&c.kind, Kind::Smtp(s) if s.in_data);
        if !in_smtp_data {
            let t = line.trim_end();
            println!("<- {}", &t[..t.len().min(100)]);
        }
        match &mut c.kind {
            Kind::Imap(s) => {
                imap::handle_line(s, store, &line, &mut out);
                if s.close {
                    send_all(c.sock, &out);
                    return false;
                }
            }
            Kind::Smtp(s) => {
                smtp::handle_line(s, store, serial, &line, &mut out);
                if s.close {
                    send_all(c.sock, &out);
                    return false;
                }
            }
        }
        let _ = before;
    }
    if !out.is_empty() {
        let first = out.split(|b| *b == b'\n').next().unwrap_or(&[]);
        let t = String::from_utf8_lossy(first).into_owned();
        println!("-> {} ({} bytes)", &t[..t.len().min(80)], out.len());
    }
    out.is_empty() || send_all(c.sock, &out)
}

fn main() {
    let mut args_buf = [0u8; anyos_std::process::ARGS_MAX];
    let raw = process::args(&mut args_buf);
    println!("starting, args='{}'", raw);
    if raw.contains("--help") {
        println!("testmaild - IMAP/SMTP test server for anyMail\n\nUsage: testmaild [--imap-port N] [--smtp-port N] [--examples-de | --examples-en]\nAccount: test@anyos / test (plain, no TLS)");
        return;
    }
    let imap_port = arg_port(raw, "--imap-port", 143);
    let smtp_port = arg_port(raw, "--smtp-port", 25);

    let imap_l = net::tcp_listen(imap_port, 8);
    let smtp_l = net::tcp_listen(smtp_port, 8);
    println!("tcp_listen imap={} smtp={} (4294967295 = failed)", imap_l, smtp_l);
    if imap_l == u32::MAX || smtp_l == u32::MAX {
        println!("cannot listen on ports {}/{} (already running?)", imap_port, smtp_port);
        if imap_l != u32::MAX { net::tcp_close(imap_l); }
        if smtp_l != u32::MAX { net::tcp_close(smtp_l); }
        return;
    }
    println!("IMAP :{} SMTP :{} account {} / {}", imap_port, smtp_port, store::ACCOUNT_USER, store::ACCOUNT_PASS);

    let examples = raw.split_ascii_whitespace().find_map(|arg| match arg {
        "--examples-de" => Some(true),
        "--examples-en" => Some(false),
        _ => None,
    });
    let mut store = store::Store::new(examples);
    let mut serial = 0u32;
    let mut conns: Vec<Conn> = Vec::new();

    loop {
        let mut busy = false;

        for (listener, is_imap) in [(imap_l, true), (smtp_l, false)] {
            let (sock, _ip, _port) = net::tcp_accept_nowait(listener);
            if sock != u32::MAX {
                busy = true;
                println!("{} connection accepted", if is_imap { "IMAP" } else { "SMTP" });
                let (kind, greet) = if is_imap {
                    (Kind::Imap(imap::ImapSession::new()), imap::greeting())
                } else {
                    (Kind::Smtp(smtp::SmtpSession::new()), smtp::greeting())
                };
                if send_all(sock, greet.as_bytes()) && conns.len() < 16 {
                    conns.push(Conn { sock, kind, inbuf: Vec::new(), eat_crlf: false });
                } else {
                    net::tcp_close(sock);
                }
            }
        }

        let mut i = 0;
        while i < conns.len() {
            let avail = net::tcp_recv_available(conns[i].sock);
            let mut keep = true;
            if avail == u32::MAX - 1 || avail == u32::MAX {
                keep = false;
            } else if avail > 0 {
                busy = true;
                let mut buf = [0u8; 2048];
                let want = (avail as usize).min(buf.len());
                let n = net::tcp_recv(conns[i].sock, &mut buf[..want]);
                if n == 0 || n == u32::MAX {
                    keep = false;
                } else {
                    conns[i].inbuf.extend_from_slice(&buf[..n as usize]);
                    keep = pump(&mut conns[i], &mut store, &mut serial);
                }
            }
            if keep {
                i += 1;
            } else {
                net::tcp_close(conns[i].sock);
                conns.remove(i);
            }
        }

        if !busy {
            process::sleep(10);
        }
    }
}
