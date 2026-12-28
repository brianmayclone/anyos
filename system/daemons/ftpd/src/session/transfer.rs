// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Sending and receiving files.
use alloc::vec::Vec;
use anyos_std::{fs, net};

use super::{Session, TransferType, BUF_SIZE};

impl Session<'_> {
    /// The answer after the data connection was closed.
    pub(super) fn transfer_reply(&mut self, sent: bool) {
        if sent {
            self.reply("226", "Transfer complete.");
        } else {
            self.reply("426", "Connection closed; transfer aborted.");
        }
    }

    pub(super) fn cmd_retr_auto(&mut self, _arg: &str) {
        self.reply("425", "Use PORT or PASV first.");
    }

    pub(super) fn cmd_stor_auto(&mut self, _cmd: &str, _arg: &str) {
        self.reply("425", "Use PORT or PASV first.");
    }

    pub(super) fn do_retr(&mut self, data_sock: u32, path: &str) {
        let abs = self.resolve_path(path);
        if !self.can_access(&abs, false) {
            self.reply("550", "Permission denied.");
            net::tcp_close(data_sock);
            self.log_warn(&alloc::format!("download denied: {}", abs));
            return;
        }
        let fd = fs::open(&abs, 0);
        if fd == u32::MAX {
            self.reply("550", "No such file or directory.");
            net::tcp_close(data_sock);
            return;
        }
        // Apply REST offset if set
        let offset = self.restart_offset;
        self.restart_offset = 0;
        if offset > 0 {
            fs::lseek(fd, offset as i32, fs::SEEK_SET);
        }
        self.reply("150", "Opening data connection.");
        self.send_file(data_sock, fd, &abs, offset);
    }

    /// Send an open file, close it and the data connection, and answer.
    fn send_file(&mut self, data_sock: u32, fd: u32, abs: &str, offset: u32) {
        let ascii = self.transfer_type == TransferType::Ascii;
        let mut total: u64 = 0;
        let mut sent = true;
        let mut buf = alloc::vec![0u8; BUF_SIZE];
        loop {
            let n = fs::read(fd, &mut buf);
            if n == 0 || n == u32::MAX {
                break;
            }
            let chunk = &buf[..n as usize];
            let encoded = if ascii { ascii_encode(chunk) } else { Vec::new() };
            let out = if ascii { &encoded[..] } else { chunk };
            sent = net::tcp_send_all(data_sock, out);
            if !sent {
                break;
            }
            total += out.len() as u64;
        }
        fs::close(fd);
        net::tcp_close(data_sock);
        self.transfer_reply(sent);
        self.log_info(&alloc::format!(
            "download{}: {} ({} bytes, offset {})",
            if sent { "" } else { " broken off" },
            abs,
            total,
            offset
        ));
    }

    /// Receive an open file, close it and the data connection, and answer.
    fn receive_file(&mut self, data_sock: u32, fd: u32, abs: &str) {
        let ascii = self.transfer_type == TransferType::Ascii;
        let mut total: u64 = 0;
        let mut buf = alloc::vec![0u8; BUF_SIZE];
        let (code, text) = loop {
            let chunk = match net::tcp_recv_wait(data_sock, &mut buf, net::TRANSFER_PATIENCE_MS) {
                Some(0) => break ("226", "Transfer complete."),
                Some(n) => &buf[..n],
                None => break ("426", "Connection closed; transfer aborted."),
            };
            let decoded = if ascii { ascii_decode(chunk) } else { Vec::new() };
            let data = if ascii { &decoded[..] } else { chunk };
            if !data.is_empty() && fs::write(fd, data) as usize != data.len() {
                break ("452", "Could not write the file.");
            }
            total += data.len() as u64;
        };
        fs::close(fd);
        net::tcp_close(data_sock);
        self.reply(code, text);
        self.log_info(&alloc::format!(
            "upload{}: {} ({} bytes)",
            if code == "226" { "" } else { " broken off" },
            abs,
            total
        ));
    }

    pub(super) fn do_stor(&mut self, data_sock: u32, path: &str) {
        self.do_stor_inner(data_sock, path, false);
    }

    pub(super) fn do_appe(&mut self, data_sock: u32, path: &str) {
        self.do_stor_inner(data_sock, path, true);
    }

    fn do_stor_inner(&mut self, data_sock: u32, path: &str, append: bool) {
        let abs = self.resolve_path(path);
        if !self.can_access(&abs, true) {
            self.reply("550", "Permission denied.");
            net::tcp_close(data_sock);
            self.log_warn(&alloc::format!("upload denied: {}", abs));
            return;
        }
        // Reject STOR if the path already exists as a directory.
        let mut stat_buf = [0u32; 7];
        if fs::stat(&abs, &mut stat_buf) != u32::MAX {
            let is_dir = stat_buf[0] == 1;
            if is_dir {
                self.reply("553", "Is a directory.");
                net::tcp_close(data_sock);
                self.log_warn(&alloc::format!("upload denied (is a directory): {}", abs));
                return;
            }
        }
        // REST offset for resume, APPE for append
        let offset = self.restart_offset;
        self.restart_offset = 0;
        let flags = if append {
            fs::O_WRITE | fs::O_CREATE | fs::O_APPEND
        } else if offset > 0 {
            fs::O_WRITE | fs::O_CREATE
        } else {
            fs::O_WRITE | fs::O_CREATE | fs::O_TRUNC
        };
        let fd = fs::open(&abs, flags);
        if fd == u32::MAX {
            self.reply("550", "Could not create file.");
            net::tcp_close(data_sock);
            self.log_warn(&alloc::format!("upload failed (open): {}", abs));
            return;
        }
        if offset > 0 && !append {
            fs::lseek(fd, offset as i32, fs::SEEK_SET);
        }
        self.reply("150", "Opening data connection.");
        self.receive_file(data_sock, fd, &abs);
    }

    pub(super) fn do_retr_pasv(&mut self, listener: u32, path: &str) {
        let abs = self.resolve_path(path);
        if !self.can_access(&abs, false) {
            net::tcp_close(listener);
            self.reply("550", "Permission denied.");
            self.log_warn(&alloc::format!("download denied: {}", abs));
            return;
        }
        let fd = fs::open(&abs, 0);
        if fd == u32::MAX {
            net::tcp_close(listener);
            self.reply("550", "No such file or directory.");
            return;
        }
        // Apply REST offset if set
        let offset = self.restart_offset;
        self.restart_offset = 0;
        if offset > 0 {
            fs::lseek(fd, offset as i32, fs::SEEK_SET);
        }
        // Send 150 first, then accept — client connects after 150.
        self.reply("150", "Opening data connection.");
        let data_sock = self.accept_pasv_listener(listener);
        if data_sock == u32::MAX {
            fs::close(fd);
            return;
        }
        self.send_file(data_sock, fd, &abs, offset);
    }

    pub(super) fn do_stor_pasv(&mut self, listener: u32, path: &str) {
        self.do_stor_pasv_inner(listener, path, false);
    }

    pub(super) fn do_appe_pasv(&mut self, listener: u32, path: &str) {
        self.do_stor_pasv_inner(listener, path, true);
    }

    fn do_stor_pasv_inner(&mut self, listener: u32, path: &str, append: bool) {
        let abs = self.resolve_path(path);
        if !self.can_access(&abs, true) {
            net::tcp_close(listener);
            self.reply("550", "Permission denied.");
            self.log_warn(&alloc::format!("upload denied: {}", abs));
            return;
        }
        // Reject if the path already exists as a directory.
        let mut stat_buf = [0u32; 7];
        if fs::stat(&abs, &mut stat_buf) != u32::MAX {
            let is_dir = stat_buf[0] == 1;
            if is_dir {
                net::tcp_close(listener);
                self.reply("553", "Is a directory.");
                self.log_warn(&alloc::format!("upload denied (is a directory): {}", abs));
                return;
            }
        }
        let offset = self.restart_offset;
        self.restart_offset = 0;
        let flags = if append {
            fs::O_WRITE | fs::O_CREATE | fs::O_APPEND
        } else if offset > 0 {
            fs::O_WRITE | fs::O_CREATE
        } else {
            fs::O_WRITE | fs::O_CREATE | fs::O_TRUNC
        };
        let fd = fs::open(&abs, flags);
        if fd == u32::MAX {
            net::tcp_close(listener);
            self.reply("550", "Could not create file.");
            self.log_warn(&alloc::format!("upload failed (open): {}", abs));
            return;
        }
        if offset > 0 && !append {
            fs::lseek(fd, offset as i32, fs::SEEK_SET);
        }
        // Send 150 first, then accept — client connects after 150.
        self.reply("150", "Opening data connection.");
        let data_sock = self.accept_pasv_listener(listener);
        if data_sock == u32::MAX {
            fs::close(fd);
            return;
        }
        self.receive_file(data_sock, fd, &abs);
    }
}

/// Convert raw file bytes to ASCII (TYPE A) for sending: \n → \r\n.
/// Only inserts \r before \n if there is no \r already.
fn ascii_encode(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + data.len() / 10);
    for i in 0..data.len() {
        if data[i] == b'\n' && (i == 0 || data[i - 1] != b'\r') {
            out.push(b'\r');
        }
        out.push(data[i]);
    }
    out
}

/// Convert received ASCII data to local format: \r\n → \n.
fn ascii_decode(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    let mut i = 0;
    while i < data.len() {
        if i + 1 < data.len() && data[i] == b'\r' && data[i + 1] == b'\n' {
            out.push(b'\n');
            i += 2;
        } else {
            out.push(data[i]);
            i += 1;
        }
    }
    out
}
