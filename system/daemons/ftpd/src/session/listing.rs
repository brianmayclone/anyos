// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Lists of folders in their different forms.
use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::{fs, net};

use super::files::current_unix_timestamp;
use super::text::{fmt_u32, fmt_u64, format_mdtm_timestamp, is_leap, push_pad2, push_pad4};
use super::{Session, TransferType};

impl Session<'_> {
    /// LIST/RETR/STOR without prior PASV/PORT — client must use PASV or PORT first.
    pub(super) fn cmd_list_auto(&mut self, _arg: &str) {
        self.reply("425", "Use PORT or PASV first.");
    }

    /// STAT — server status or file info (RFC 959 §4.1.3).
    pub(super) fn cmd_stat(&mut self, arg: &str) {
        if arg.is_empty() {
            // No argument: return server status.
            let mut resp = String::from("211-Status of anyOS FTP server\r\n");
            resp.push_str(" Connected to ");
            let ip = self.remote_ip;
            let mut buf = [0u8; 4];
            resp.push_str(core::str::from_utf8(fmt_u32(ip[0] as u32, &mut buf)).unwrap_or("0"));
            resp.push('.');
            resp.push_str(core::str::from_utf8(fmt_u32(ip[1] as u32, &mut buf)).unwrap_or("0"));
            resp.push('.');
            resp.push_str(core::str::from_utf8(fmt_u32(ip[2] as u32, &mut buf)).unwrap_or("0"));
            resp.push('.');
            resp.push_str(core::str::from_utf8(fmt_u32(ip[3] as u32, &mut buf)).unwrap_or("0"));
            resp.push_str("\r\n Logged in as ");
            resp.push_str(self.username_str());
            let type_str = if self.transfer_type == TransferType::Binary {
                "Binary"
            } else {
                "ASCII"
            };
            resp.push_str("\r\n TYPE: ");
            resp.push_str(type_str);
            resp.push_str("; STRUcture: File; MODE: Stream\r\n");
            resp.push_str("211 End of status.\r\n");
            self.send_raw(resp.as_bytes());
        } else {
            // With argument: list file/directory info over control connection.
            let path = self.resolve_path(arg);
            if !self.can_access(&path, false) {
                self.reply("550", "Permission denied.");
                return;
            }
            let mut stat_buf = [0u32; 7];
            if fs::stat(&path, &mut stat_buf) == u32::MAX {
                self.reply("450", "No such file or directory.");
                return;
            }
            let mut resp = String::from("213-Status of ");
            resp.push_str(arg);
            resp.push_str("\r\n ");
            // Single-entry ls-style listing
            let name = path.rsplit('/').next().unwrap_or(arg);
            let mtime = stat_buf[6];
            let size = fs::full_size(&path, stat_buf[1]);
            let date_str = format_list_timestamp(mtime);
            if stat_buf[0] == 1 {
                resp.push_str("drwxr-xr-x  1 ftp  ftp          0 ");
            } else {
                resp.push_str("-rw-r--r--  1 ftp  ftp  ");
                let mut sbuf = [0u8; 20];
                let s = fmt_u64(size, &mut sbuf);
                for _ in s.len()..8 {
                    resp.push(' ');
                }
                resp.push_str(core::str::from_utf8(s).unwrap_or("0"));
                resp.push(' ');
            }
            resp.push_str(&date_str);
            resp.push(' ');
            resp.push_str(name);
            resp.push_str("\r\n213 End of status.\r\n");
            self.send_raw(resp.as_bytes());
        }
    }

    pub(super) fn do_list(&mut self, data_sock: u32, _arg: &str) {
        let cwd = String::from(self.cwd_str());
        if !self.can_access(&cwd, false) {
            self.reply("550", "Permission denied.");
            net::tcp_close(data_sock);
            return;
        }

        self.reply("150", "Opening data connection for directory listing.");

        let mut dir_buf = [0u8; 64 * 256];
        let count = fs::readdir(&cwd, &mut dir_buf);

        let mut output: Vec<u8> = Vec::new();
        for i in 0..count as usize {
            // readdir entry layout: [type:u8, name_len:u8, flags:u8, pad:u8, size:u32, name:56bytes]
            let entry_offset = i * 64;
            if entry_offset + 8 > dir_buf.len() {
                break;
            }
            let entry_type = dir_buf[entry_offset];
            let name_len = dir_buf[entry_offset + 1] as usize;
            if name_len == 0 || name_len > 56 {
                break;
            }
            if entry_offset + 8 + name_len > dir_buf.len() {
                break;
            }

            let size_bytes = [
                dir_buf[entry_offset + 4],
                dir_buf[entry_offset + 5],
                dir_buf[entry_offset + 6],
                dir_buf[entry_offset + 7],
            ];
            let size = u32::from_le_bytes(size_bytes);
            let name =
                match core::str::from_utf8(&dir_buf[entry_offset + 8..entry_offset + 8 + name_len])
                {
                    Ok(n) => n,
                    Err(_) => continue,
                };
            if name.is_empty() {
                break;
            }

            // Get mtime via stat
            let mut child_path = String::from(cwd.as_str());
            if !child_path.ends_with('/') {
                child_path.push('/');
            }
            child_path.push_str(name);
            let size = fs::full_size(&child_path, size);
            let mut st = [0u32; 7];
            let mtime = if fs::stat(&child_path, &mut st) != u32::MAX {
                st[6]
            } else {
                0
            };
            let date_str = format_list_timestamp(mtime);

            if entry_type == 1 {
                output.extend_from_slice(b"drwxr-xr-x  1 ftp  ftp          0 ");
            } else {
                output.extend_from_slice(b"-rw-r--r--  1 ftp  ftp  ");
                let mut size_buf = [0u8; 20];
                let s = fmt_u64(size, &mut size_buf);
                for _ in s.len()..8 {
                    output.push(b' ');
                }
                output.extend_from_slice(s);
                output.push(b' ');
            }
            output.extend_from_slice(date_str.as_bytes());
            output.push(b' ');
            output.extend_from_slice(name.as_bytes());
            output.push(b'\r');
            output.push(b'\n');
        }

        let sent = net::tcp_send_all(data_sock, &output);
        net::tcp_close(data_sock);
        self.transfer_reply(sent);
    }

    /// NLST — bare filename listing (RFC 959), PORT mode.
    pub(super) fn do_nlst(&mut self, data_sock: u32, _arg: &str) {
        let cwd = String::from(self.cwd_str());
        if !self.can_access(&cwd, false) {
            self.reply("550", "Permission denied.");
            net::tcp_close(data_sock);
            return;
        }
        self.reply("150", "Opening data connection for name list.");
        let output = self.build_nlst_output(&cwd);
        let sent = net::tcp_send_all(data_sock, &output);
        net::tcp_close(data_sock);
        self.transfer_reply(sent);
    }

    /// NLST — bare filename listing (RFC 959), PASV mode.
    pub(super) fn do_nlst_pasv(&mut self, listener: u32, arg: &str) {
        let cwd = String::from(self.cwd_str());
        if !self.can_access(&cwd, false) {
            net::tcp_close(listener);
            self.reply("550", "Permission denied.");
            return;
        }
        self.reply("150", "Opening data connection for name list.");
        let data_sock = self.accept_pasv_listener(listener);
        if data_sock == u32::MAX {
            return;
        }
        let output = self.build_nlst_output(&cwd);
        let _ = arg;
        let sent = net::tcp_send_all(data_sock, &output);
        net::tcp_close(data_sock);
        self.transfer_reply(sent);
    }

    /// Build NLST output: bare filenames only, one per line (RFC 959).
    fn build_nlst_output(&self, dir: &str) -> Vec<u8> {
        let mut output: Vec<u8> = Vec::new();
        let mut dir_buf = [0u8; 64 * 256];
        let count = fs::readdir(dir, &mut dir_buf);
        if count == u32::MAX {
            return output;
        }
        for i in 0..count as usize {
            let entry_offset = i * 64;
            if entry_offset + 8 > dir_buf.len() {
                break;
            }
            let name_len = dir_buf[entry_offset + 1] as usize;
            if name_len == 0 || name_len > 56 {
                break;
            }
            if entry_offset + 8 + name_len > dir_buf.len() {
                break;
            }
            let name =
                match core::str::from_utf8(&dir_buf[entry_offset + 8..entry_offset + 8 + name_len])
                {
                    Ok(n) => n,
                    Err(_) => continue,
                };
            if name.is_empty() {
                break;
            }
            output.extend_from_slice(name.as_bytes());
            output.push(b'\r');
            output.push(b'\n');
        }
        output
    }

    pub(super) fn do_list_pasv(&mut self, listener: u32, arg: &str) {
        let cwd = String::from(self.cwd_str());
        if !self.can_access(&cwd, false) {
            net::tcp_close(listener);
            self.reply("550", "Permission denied.");
            return;
        }
        // Send 150 *before* accepting — this is what triggers the client to connect.
        self.reply("150", "Opening data connection for directory listing.");
        let data_sock = self.accept_pasv_listener(listener);
        if data_sock == u32::MAX {
            return;
        }

        let mut dir_buf = [0u8; 64 * 256];
        let count = fs::readdir(&cwd, &mut dir_buf);
        let mut output: Vec<u8> = Vec::new();
        for i in 0..count as usize {
            let entry_offset = i * 64;
            if entry_offset + 8 > dir_buf.len() {
                break;
            }
            let entry_type = dir_buf[entry_offset];
            let name_len = dir_buf[entry_offset + 1] as usize;
            if name_len == 0 || name_len > 56 {
                break;
            }
            if entry_offset + 8 + name_len > dir_buf.len() {
                break;
            }
            let size = u32::from_le_bytes([
                dir_buf[entry_offset + 4],
                dir_buf[entry_offset + 5],
                dir_buf[entry_offset + 6],
                dir_buf[entry_offset + 7],
            ]);
            let name =
                match core::str::from_utf8(&dir_buf[entry_offset + 8..entry_offset + 8 + name_len])
                {
                    Ok(n) => n,
                    Err(_) => continue,
                };
            if name.is_empty() {
                break;
            }
            // Get mtime via stat
            let mut child_path = String::from(cwd.as_str());
            if !child_path.ends_with('/') {
                child_path.push('/');
            }
            child_path.push_str(name);
            let size = fs::full_size(&child_path, size);
            let mut st = [0u32; 7];
            let mtime = if fs::stat(&child_path, &mut st) != u32::MAX {
                st[6]
            } else {
                0
            };
            let date_str = format_list_timestamp(mtime);

            if entry_type == 1 {
                output.extend_from_slice(b"drwxr-xr-x  1 ftp  ftp          0 ");
            } else {
                output.extend_from_slice(b"-rw-r--r--  1 ftp  ftp  ");
                let mut size_buf = [0u8; 20];
                let s = fmt_u64(size, &mut size_buf);
                for _ in s.len()..8 {
                    output.push(b' ');
                }
                output.extend_from_slice(s);
                output.push(b' ');
            }
            output.extend_from_slice(date_str.as_bytes());
            output.push(b' ');
            output.extend_from_slice(name.as_bytes());
            output.push(b'\r');
            output.push(b'\n');
        }
        let _ = arg; // NLST variant would use path, LIST ignores it
        let sent = net::tcp_send_all(data_sock, &output);
        net::tcp_close(data_sock);
        self.transfer_reply(sent);
    }

    pub(super) fn cmd_mlst(&mut self, arg: &str) {
        let path = if arg.is_empty() {
            String::from(self.cwd_str())
        } else {
            self.resolve_path(arg)
        };
        if !self.can_access(&path, false) {
            self.reply("550", "Permission denied.");
            return;
        }
        let mut stat_buf = [0u32; 7];
        if fs::stat(&path, &mut stat_buf) == u32::MAX {
            self.reply("550", "No such file.");
            return;
        }
        let name = path.rsplit('/').next().unwrap_or(&path);
        let entry = format_mlsd_entry(name, stat_buf[0], fs::full_size(&path, stat_buf[1]), stat_buf[6]);
        let mut resp = String::from("250-Begin\r\n ");
        resp.push_str(&entry);
        resp.push_str("\r\n250 End\r\n");
        self.send_raw(resp.as_bytes());
    }

    pub(super) fn cmd_mlsd_auto(&mut self, _arg: &str) {
        self.reply("425", "Use PORT or PASV first.");
    }

    pub(super) fn do_mlsd(&mut self, data_sock: u32, arg: &str) {
        let dir = if arg.is_empty() {
            String::from(self.cwd_str())
        } else {
            self.resolve_path(arg)
        };
        if !self.can_access(&dir, false) {
            self.reply("550", "Permission denied.");
            net::tcp_close(data_sock);
            return;
        }
        self.reply("150", "Opening data connection for MLSD.");
        let output = self.build_mlsd_output(&dir);
        let sent = net::tcp_send_all(data_sock, &output);
        net::tcp_close(data_sock);
        self.transfer_reply(sent);
    }

    pub(super) fn do_mlsd_pasv(&mut self, listener: u32, arg: &str) {
        let dir = if arg.is_empty() {
            String::from(self.cwd_str())
        } else {
            self.resolve_path(arg)
        };
        if !self.can_access(&dir, false) {
            net::tcp_close(listener);
            self.reply("550", "Permission denied.");
            return;
        }
        self.reply("150", "Opening data connection for MLSD.");
        let data_sock = self.accept_pasv_listener(listener);
        if data_sock == u32::MAX {
            return;
        }
        let output = self.build_mlsd_output(&dir);
        let sent = net::tcp_send_all(data_sock, &output);
        net::tcp_close(data_sock);
        self.transfer_reply(sent);
    }

    /// Build MLSD output for a directory.
    /// Format per RFC 3659: "type=<type>;size=<n>;modify=<ts>; <name>\r\n"
    fn build_mlsd_output(&self, dir: &str) -> Vec<u8> {
        let mut output: Vec<u8> = Vec::new();

        // Current directory entry
        output.extend_from_slice(b"type=cdir;modify=19700101000000; .\r\n");
        // Parent directory entry
        output.extend_from_slice(b"type=pdir;modify=19700101000000; ..\r\n");

        let mut dir_buf = [0u8; 64 * 256];
        let count = fs::readdir(dir, &mut dir_buf);
        if count == u32::MAX {
            return output;
        }

        for i in 0..count as usize {
            let entry_offset = i * 64;
            if entry_offset + 8 > dir_buf.len() {
                break;
            }
            let entry_type = dir_buf[entry_offset];
            let name_len = dir_buf[entry_offset + 1] as usize;
            if name_len == 0 || name_len > 56 {
                break;
            }
            if entry_offset + 8 + name_len > dir_buf.len() {
                break;
            }
            let size = u32::from_le_bytes([
                dir_buf[entry_offset + 4],
                dir_buf[entry_offset + 5],
                dir_buf[entry_offset + 6],
                dir_buf[entry_offset + 7],
            ]);
            let name =
                match core::str::from_utf8(&dir_buf[entry_offset + 8..entry_offset + 8 + name_len])
                {
                    Ok(n) => n,
                    Err(_) => continue,
                };
            if name.is_empty() {
                break;
            }

            // Get mtime via stat for each entry
            let mut child_path = String::from(dir);
            if !child_path.ends_with('/') {
                child_path.push('/');
            }
            child_path.push_str(name);
            let size = fs::full_size(&child_path, size);
            let mut st = [0u32; 7];
            let mtime = if fs::stat(&child_path, &mut st) != u32::MAX {
                st[6]
            } else {
                0
            };

            let entry = format_mlsd_entry(name, entry_type as u32, size, mtime);
            output.extend_from_slice(entry.as_bytes());
            output.push(b'\r');
            output.push(b'\n');
        }
        output
    }
}

/// Format a Unix timestamp for LIST output (ls -l style).
/// Format: "Mon DD HH:MM" for files < 6 months old, "Mon DD  YYYY" for older.
fn format_list_timestamp(ts: u32) -> String {
    if ts == 0 {
        return String::from("Jan 01  1970");
    }
    let months_short = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let mut secs = ts;
    let _sec = secs % 60;
    secs /= 60;
    let min = secs % 60;
    secs /= 60;
    let hour = secs % 24;
    secs /= 24;
    let mut days = secs;
    let mut year = 1970u32;
    loop {
        let days_in_year = if is_leap(year) { 366 } else { 365 };
        if days < days_in_year {
            break;
        }
        days -= days_in_year;
        year += 1;
    }
    let leap = is_leap(year);
    let month_days: [u32; 12] = [
        31,
        if leap { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    let mut month = 0usize;
    for m in 0..12 {
        if days < month_days[m] {
            month = m;
            break;
        }
        days -= month_days[m];
        if m == 11 {
            month = 11;
        }
    }
    let day = days + 1;

    // Determine if file is older than ~6 months (180 days = 15552000 seconds).
    let now = current_unix_timestamp();
    let age = if now > ts { now - ts } else { 0 };
    let six_months_secs: u32 = 180 * 86400;

    let mut s = String::from(months_short[month]);
    s.push(' ');
    if day < 10 {
        s.push('0');
    }
    let mut buf = [0u8; 4];
    let ds = fmt_u32(day, &mut buf);
    s.push_str(core::str::from_utf8(ds).unwrap_or("01"));

    if age > six_months_secs {
        // Old file: show year instead of time ("Mon DD  YYYY")
        s.push(' ');
        s.push(' ');
        push_pad4(&mut s, year);
    } else {
        // Recent file: show time ("Mon DD HH:MM")
        s.push(' ');
        push_pad2(&mut s, hour);
        s.push(':');
        push_pad2(&mut s, min);
    }
    s
}

/// Format a single MLSD entry line (without CRLF).
/// RFC 3659: "type=<type>;size=<n>;modify=<ts>; <name>"
fn format_mlsd_entry(name: &str, entry_type: u32, size: u64, mtime: u32) -> String {
    let mut s = String::from("type=");
    if entry_type == 1 {
        s.push_str("dir");
    } else {
        s.push_str("file");
    }
    s.push_str(";size=");
    let mut buf = [0u8; 20];
    let sz = fmt_u64(size, &mut buf);
    s.push_str(core::str::from_utf8(sz).unwrap_or("0"));
    s.push_str(";modify=");
    let ts = format_mdtm_timestamp(mtime);
    s.push_str(&ts);
    s.push_str("; ");
    s.push_str(name);
    s
}
