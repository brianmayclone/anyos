// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! FTP session handler — RFC 959 server-side protocol.
//!
//! Each session runs in a forked child process. It handles one client
//! connection on the control socket until the client disconnects or sends QUIT.
//!
//! ## RFC Compliance TODOs (low priority)
//! - FEAT response: also list TYPE, STRU, MODE
//! - EPSV IPv6 support (RFC 2428 net-prt=2)
//! - Chunked MLSD for large directories
//! - SITE CHMOD command
//! - 64-bit file sizes (needs kernel stat64/lseek64 support)

mod data;
mod files;
mod listing;
mod text;
mod transfer;

use crate::config::FtpdConfig;
use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::{log_info, log_warn, net, process, sys};
use text::parse_u32_decimal;

/// A send returns once all of it has arrived, so small pieces would wait for
/// the way there and back each time.
const BUF_SIZE: usize = 128 * 1024;
const CMD_BUF: usize = 512;
/// Connection idle timeout in milliseconds (15 minutes).
const IDLE_TIMEOUT_MS: u32 = 15 * 60 * 1000;
/// Maximum failed login attempts before disconnect.
const MAX_LOGIN_ATTEMPTS: u8 = 5;

/// Transfer type (RFC 959).
#[derive(Clone, Copy, PartialEq)]
enum TransferType {
    /// ASCII (TYPE A) — convert \n → \r\n on send, \r\n → \n on receive.
    Ascii,
    /// Image/Binary (TYPE I) — raw byte transfer.
    Binary,
}

struct Session<'a> {
    ctrl: u32,
    cfg: &'a FtpdConfig,
    username: [u8; 64],
    username_len: usize,
    authenticated: bool,
    anonymous: bool,
    /// Current working directory (absolute path).
    cwd: [u8; 256],
    cwd_len: usize,
    /// Passive port counter for cycling through passive port range.
    pasv_port_counter: u16,
    /// Pending RNFR path for RNTO.
    rnfr: [u8; 256],
    rnfr_len: usize,
    /// REST restart offset for resume transfers (RFC 3659).
    restart_offset: u32,
    /// Remote IP address for log messages.
    remote_ip: [u8; 4],
    /// Transfer type (ASCII or Binary, RFC 959).
    transfer_type: TransferType,
    /// Failed login attempt counter for rate limiting.
    login_attempts: u8,
    /// Last activity timestamp (uptime_ms) for idle timeout.
    last_activity_ms: u32,
    /// Last STOU unique filename (for response after transfer).
    stou_filename: String,
}

impl<'a> Session<'a> {
    fn new(ctrl: u32, cfg: &'a FtpdConfig, remote_ip: [u8; 4]) -> Self {
        let mut s = Session {
            ctrl,
            cfg,
            username: [0; 64],
            username_len: 0,
            authenticated: false,
            anonymous: false,
            cwd: [0; 256],
            cwd_len: 1,
            pasv_port_counter: 0,
            rnfr: [0; 256],
            rnfr_len: 0,
            restart_offset: 0,
            remote_ip,
            transfer_type: TransferType::Ascii,
            login_attempts: 0,
            last_activity_ms: sys::uptime_ms(),
            stou_filename: String::new(),
        };
        s.cwd[0] = b'/';
        s
    }

    fn log_info(&self, msg: &str) {
        let ip = self.remote_ip;
        let user = self.username_str();
        log_info!("{}.{}.{}.{} [{}] {}", ip[0], ip[1], ip[2], ip[3], user, msg);
    }

    fn log_warn(&self, msg: &str) {
        let ip = self.remote_ip;
        let user = self.username_str();
        log_warn!("{}.{}.{}.{} [{}] {}", ip[0], ip[1], ip[2], ip[3], user, msg);
    }

    fn username_str(&self) -> &str {
        core::str::from_utf8(&self.username[..self.username_len]).unwrap_or("")
    }

    fn cwd_str(&self) -> &str {
        core::str::from_utf8(&self.cwd[..self.cwd_len]).unwrap_or("/")
    }

    fn send_raw(&mut self, data: &[u8]) {
        net::tcp_send_all(self.ctrl, data);
    }

    fn reply(&mut self, code: &str, msg: &str) {
        let mut buf: Vec<u8> = Vec::new();
        buf.extend_from_slice(code.as_bytes());
        buf.push(b' ');
        buf.extend_from_slice(msg.as_bytes());
        buf.push(b'\r');
        buf.push(b'\n');
        self.send_raw(&buf);
    }

    /// Main session event loop.
    pub fn run(&mut self) {
        let ip = self.remote_ip;
        log_info!("{}.{}.{}.{} connected", ip[0], ip[1], ip[2], ip[3]);
        self.reply("220", "anyOS FTP Server ready.");

        let mut recv_buf = [0u8; CMD_BUF];
        let mut acc: Vec<u8> = Vec::new();

        loop {
            // Check idle timeout (15 minutes)
            let now = sys::uptime_ms();
            if now.wrapping_sub(self.last_activity_ms) > IDLE_TIMEOUT_MS {
                self.reply("421", "Timeout (15 minutes idle). Goodbye.");
                self.log_info("disconnected (idle timeout)");
                return;
            }

            let n = net::tcp_recv(self.ctrl, &mut recv_buf);
            if n == 0 {
                self.log_info("connection closed");
                break;
            }
            if n == u32::MAX {
                // Nothing came for a few seconds, or the connection was lost.
                if !matches!(net::tcp_status(self.ctrl), 2..=4) {
                    self.log_info("connection lost");
                    break;
                }
                continue;
            }
            self.last_activity_ms = sys::uptime_ms();
            acc.extend_from_slice(&recv_buf[..n as usize]);

            // Process all complete lines
            loop {
                match find_crlf(&acc) {
                    None => break,
                    Some(end) => {
                        let line_bytes: Vec<u8> = acc[..end].to_vec();
                        acc.drain(..end + 2);
                        let line = core::str::from_utf8(&line_bytes).unwrap_or("").trim();
                        if line.is_empty() {
                            continue;
                        }
                        let (cmd, arg) = split_cmd(line);
                        let done = self.dispatch(cmd, arg);
                        if done {
                            return;
                        }
                    }
                }
            }
        }
    }

    /// Dispatch a FTP command. Returns true to end session.
    fn dispatch(&mut self, cmd: &str, arg: &str) -> bool {
        // Commands that don't need authentication
        match cmd {
            "USER" => return self.cmd_user(arg),
            "PASS" => return self.cmd_pass(arg),
            "QUIT" => {
                self.log_info("disconnected");
                self.reply("221", "Goodbye.");
                return true;
            }
            "SYST" => {
                self.reply("215", "UNIX Type: L8");
                return false;
            }
            "FEAT" => {
                self.send_raw(b"211-Features:\r\n SIZE\r\n MDTM\r\n MLSD\r\n MLST type*;size*;modify*;\r\n PASV\r\n EPSV\r\n EPRT\r\n REST STREAM\r\n UTF8\r\n211 End\r\n");
                return false;
            }
            "OPTS" => {
                // OPTS UTF8 ON — acknowledge UTF-8 support
                if arg.eq_ignore_ascii_case("UTF8 ON") || arg.eq_ignore_ascii_case("UTF-8 ON") {
                    self.reply("200", "UTF-8 enabled.");
                } else {
                    self.reply("501", "Unknown option.");
                }
                return false;
            }
            "NOOP" => {
                self.reply("200", "NOOP ok.");
                return false;
            }
            "ACCT" => {
                self.reply("202", "ACCT not needed.");
                return false;
            }
            "HELP" => {
                self.send_raw(b"214-The following commands are supported:\r\n USER PASS QUIT SYST FEAT OPTS NOOP TYPE ACCT HELP REIN\r\n STRU MODE PWD CWD CDUP LIST NLST MLSD MLST STAT\r\n RETR STOR STOU APPE DELE MKD RMD RNFR RNTO\r\n SIZE MDTM PASV EPSV PORT EPRT REST ABOR\r\n214 Help OK.\r\n");
                return false;
            }
            "STRU" => {
                let s = arg.trim();
                if s.is_empty() || s.eq_ignore_ascii_case("F") {
                    self.reply("200", "Structure set to FILE.");
                } else {
                    self.reply("504", "Only FILE structure supported.");
                }
                return false;
            }
            "MODE" => {
                let m = arg.trim();
                if m.is_empty() || m.eq_ignore_ascii_case("S") {
                    self.reply("200", "Mode set to STREAM.");
                } else {
                    self.reply("504", "Only STREAM mode supported.");
                }
                return false;
            }
            "TYPE" => {
                let upper = arg.trim();
                if upper.eq_ignore_ascii_case("I") || upper.eq_ignore_ascii_case("L 8") {
                    self.transfer_type = TransferType::Binary;
                    self.reply("200", "Type set to I (binary).");
                } else if upper.eq_ignore_ascii_case("A") || upper.eq_ignore_ascii_case("A N") {
                    self.transfer_type = TransferType::Ascii;
                    self.reply("200", "Type set to A (ASCII).");
                } else {
                    self.reply("504", "Type not supported.");
                }
                return false;
            }
            "REIN" => {
                self.authenticated = false;
                self.anonymous = false;
                self.username_len = 0;
                self.transfer_type = TransferType::Ascii;
                self.restart_offset = 0;
                self.rnfr_len = 0;
                self.cwd[0] = b'/';
                self.cwd_len = 1;
                self.login_attempts = 0;
                self.log_info("session reinitialized");
                self.reply("220", "Service ready for new user.");
                return false;
            }
            _ => {}
        }

        if !self.authenticated {
            self.reply("530", "Please login with USER and PASS.");
            return false;
        }

        match cmd {
            "PWD" | "XPWD" => self.cmd_pwd(),
            "CWD" | "XCWD" => self.cmd_cwd(arg),
            "CDUP" | "XCUP" => self.cmd_cdup(),
            "PASV" => {
                if self.cfg.passive_mode {
                    self.cmd_pasv_list(arg)
                } else {
                    self.reply("502", "Passive mode disabled.");
                }
            }
            "EPSV" => {
                if self.cfg.passive_mode {
                    self.cmd_epsv_list(arg)
                } else {
                    self.reply("502", "Passive mode disabled.");
                }
            }
            "PORT" => self.cmd_port_list(arg),
            "LIST" => self.cmd_list_auto(arg),
            "NLST" => self.cmd_list_auto(arg),
            "RETR" => self.cmd_retr_auto(arg),
            "STOR" | "STOU" | "APPE" => self.cmd_stor_auto(cmd, arg),
            "DELE" => self.cmd_dele(arg),
            "MKD" | "XMKD" => self.cmd_mkd(arg),
            "RMD" | "XRMD" => self.cmd_rmd(arg),
            "RNFR" => self.cmd_rnfr(arg),
            "RNTO" => self.cmd_rnto(arg),
            "SIZE" => self.cmd_size(arg),
            "MDTM" => self.cmd_mdtm(arg),
            "MLSD" => self.cmd_mlsd_auto(arg),
            "MLST" => self.cmd_mlst(arg),
            "EPRT" => self.cmd_eprt_list(arg),
            "REST" => {
                if let Some(pos) = parse_u32_decimal(arg) {
                    self.restart_offset = pos;
                    self.reply("350", "Restart position accepted.");
                } else {
                    self.reply("501", "Syntax error in REST.");
                }
            }
            "ABOR" => {
                // RFC 959: ABOR closes any in-progress data connection.
                // Since our data connections are handled inline within PASV/PORT
                // command sequences, ABOR outside of a transfer is a no-op.
                // Reply 226 per RFC 959 §5.4.
                self.reply("226", "Abort successful.");
                self.log_info("ABOR received");
            }
            "STAT" => self.cmd_stat(arg),
            _ => {
                self.reply("502", "Command not implemented.");
            }
        }
        false
    }

    fn cmd_user(&mut self, arg: &str) -> bool {
        self.authenticated = false;
        self.anonymous = false;
        let ulen = arg.len().min(64);
        self.username[..ulen].copy_from_slice(&arg.as_bytes()[..ulen]);
        self.username_len = ulen;

        if arg == "anonymous" || arg == "ftp" {
            if self.cfg.allow_anonymous {
                self.reply("331", "Guest login ok, send email as password.");
            } else {
                self.reply("530", "Anonymous access disabled.");
                self.username_len = 0;
            }
        } else {
            self.reply("331", "Password required.");
        }
        false
    }

    fn cmd_pass(&mut self, arg: &str) -> bool {
        if self.username_len == 0 {
            self.reply("503", "Login with USER first.");
            return false;
        }
        // Rate limiting: disconnect after too many failed attempts.
        if self.login_attempts >= MAX_LOGIN_ATTEMPTS {
            self.reply("421", "Too many failed login attempts. Goodbye.");
            self.log_warn("disconnected (too many failed login attempts)");
            return true;
        }
        let uname = core::str::from_utf8(&self.username[..self.username_len]).unwrap_or("");
        if uname == "anonymous" || uname == "ftp" {
            if self.cfg.allow_anonymous {
                self.authenticated = true;
                self.anonymous = true;
                self.login_attempts = 0;
                let root = self.cfg.anonymous_root_str();
                let rlen = root.len().min(256);
                self.cwd[..rlen].copy_from_slice(&root.as_bytes()[..rlen]);
                self.cwd_len = rlen;
                self.reply("230", "Guest login ok.");
                self.log_info("login ok (anonymous)");
            } else {
                self.login_attempts += 1;
                self.reply("530", "Anonymous access disabled.");
                self.log_warn("login denied (anonymous disabled)");
            }
        } else if process::authenticate(uname, arg) {
            self.authenticated = true;
            self.login_attempts = 0;
            let root = self.cfg.user_root(uname);
            let rlen = root.len().min(256);
            self.cwd[..rlen].copy_from_slice(&root.as_bytes()[..rlen]);
            self.cwd_len = rlen;
            self.reply("230", "Login successful.");
            self.log_info("login ok");
        } else {
            self.login_attempts += 1;
            self.reply("530", "Login incorrect.");
            self.log_warn(&alloc::format!(
                "login failed (attempt {}/{})",
                self.login_attempts,
                MAX_LOGIN_ATTEMPTS
            ));
            self.username_len = 0;
        }
        false
    }

    /// Read exactly one complete FTP command line from the control socket.
    fn read_one_command(&mut self) -> String {
        let mut buf = [0u8; CMD_BUF];
        let mut acc: Vec<u8> = Vec::new();
        loop {
            let n = net::tcp_recv(self.ctrl, &mut buf);
            if n == 0 || n == u32::MAX {
                return String::new();
            }
            acc.extend_from_slice(&buf[..n as usize]);
            if let Some(end) = find_crlf(&acc) {
                let line = String::from(core::str::from_utf8(&acc[..end]).unwrap_or("").trim());
                return line;
            }
        }
    }
}

// ── Public entry point ────────────────────────────────────────────────────────

pub fn run(ctrl: u32, cfg: &FtpdConfig, remote_ip: [u8; 4]) {
    let mut session = Session::new(ctrl, cfg, remote_ip);
    session.run();
    net::tcp_close(ctrl);
}

// ── Helpers ───────────────────────────────────────────────────────────────────

fn find_crlf(data: &[u8]) -> Option<usize> {
    for i in 0..data.len().saturating_sub(1) {
        if data[i] == b'\r' && data[i + 1] == b'\n' {
            return Some(i);
        }
    }
    // Accept bare \n
    data.iter().position(|&b| b == b'\n')
}

fn split_cmd(line: &str) -> (&str, &str) {
    match line.find(' ') {
        Some(i) => (&line[..i], line[i + 1..].trim()),
        None => (line, ""),
    }
}

fn split_cmd_owned(line: &str) -> (String, String) {
    match line.find(' ') {
        Some(i) => (String::from(&line[..i]), String::from(line[i + 1..].trim())),
        None => (String::from(line), String::new()),
    }
}

