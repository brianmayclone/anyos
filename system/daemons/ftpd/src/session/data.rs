// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! The connection for files and lists: passive, or to the address of the client.
//!
//! RFC 959 says the server sends 150 *before* the data connection is open.
//! FileZilla and WinSCP wait for the 150 response before connecting to the
//! passive port, so the order is: send 150, accept, transfer, send 226.
use alloc::string::String;
use anyos_std::net;

use super::text::fmt_u32;
use super::{Session, split_cmd_owned};

impl Session<'_> {
    /// Open a PASV listener on a port from the configured range.
    /// Sends the 227 reply and returns (listener_socket) if successful.
    fn open_pasv_listener(&mut self) -> Option<u32> {
        let range = self
            .cfg
            .passive_port_max
            .saturating_sub(self.cfg.passive_port_min)
            .max(1);

        // Try up to `range` ports starting from the current counter offset,
        // so concurrent sessions don't all collide on port 50000.
        let start_offset = self.pasv_port_counter % range;
        let mut listener = u32::MAX;
        let mut chosen_port = self.cfg.passive_port_min;
        for attempt in 0..range {
            let offset = (start_offset + attempt) % range;
            let port = self.cfg.passive_port_min + offset;
            let l = net::tcp_listen(port, 1);
            if l != u32::MAX {
                listener = l;
                chosen_port = port;
                self.pasv_port_counter = offset + 1;
                break;
            }
        }

        if listener == u32::MAX {
            self.reply("425", "Can't open data connection.");
            return None;
        }
        let port = chosen_port;

        // Determine the IP to advertise in the PASV 227 reply.
        //  - If the client connected via loopback (127.x.x.x), reply with 127.0.0.1
        //    so the data connection also goes through loopback.
        //  - If masquerade_ip is configured, use that (e.g. NAT/port-forwarding).
        //  - Otherwise use the NIC's IP.
        let ip = if self.remote_ip[0] == 127 {
            [127u8, 0, 0, 1]
        } else if self.cfg.masquerade_ip != [0u8; 4] {
            self.cfg.masquerade_ip
        } else {
            let mut net_buf = [0u8; 24];
            if net::get_config(&mut net_buf) == 0 {
                [net_buf[0], net_buf[1], net_buf[2], net_buf[3]]
            } else {
                [127u8, 0, 0, 1]
            }
        };

        self.log_info(&alloc::format!("passive mode: listening on port {}", port));

        let p1 = (port >> 8) as u8;
        let p2 = (port & 0xFF) as u8;
        let resp = format_227(&ip, p1, p2);
        self.send_raw(resp.as_bytes());
        Some(listener)
    }

    /// EPSV — Extended Passive Mode (RFC 2428).
    ///
    /// Like PASV but the 229 reply carries only the port number, no IP.
    /// The client reuses the control-connection IP for the data port.
    /// This works correctly through NAT/port-forwarding because the client
    /// connects to the same IP it used for the control connection.
    pub(super) fn cmd_epsv_list(&mut self, _arg: &str) {
        let (listener, port) = match self.open_epsv_listener() {
            Some(v) => v,
            None => return,
        };
        let next = self.read_one_command();
        if next.is_empty() {
            net::tcp_close(listener);
            return;
        }
        let (cmd, arg) = split_cmd_owned(&next);
        match cmd.as_str() {
            "LIST" => self.do_list_pasv(listener, &arg),
            "NLST" => self.do_nlst_pasv(listener, &arg),
            "MLSD" => self.do_mlsd_pasv(listener, &arg),
            "RETR" => self.do_retr_pasv(listener, &arg),
            "STOR" => self.do_stor_pasv(listener, &arg),
            "STOU" => {
                self.stou_filename = self.resolve_stou("STOU", &arg);
                let p = self.stou_filename.clone();
                self.do_stor_pasv(listener, &p);
                self.finish_stou();
            }
            "APPE" => self.do_appe_pasv(listener, &arg),
            _ => {
                net::tcp_close(listener);
                self.reply("503", "Bad sequence of commands.");
            }
        }
        let _ = port;
    }

    /// Open a PASV listener and send 229 (EPSV) — port only, no IP.
    fn open_epsv_listener(&mut self) -> Option<(u32, u16)> {
        let range = self
            .cfg
            .passive_port_max
            .saturating_sub(self.cfg.passive_port_min)
            .max(1);
        let start_offset = self.pasv_port_counter % range;
        let mut listener = u32::MAX;
        let mut chosen_port = self.cfg.passive_port_min;
        for attempt in 0..range {
            let offset = (start_offset + attempt) % range;
            let port = self.cfg.passive_port_min + offset;
            let l = net::tcp_listen(port, 1);
            if l != u32::MAX {
                listener = l;
                chosen_port = port;
                self.pasv_port_counter = offset + 1;
                break;
            }
        }
        if listener == u32::MAX {
            self.reply("425", "Can't open data connection.");
            return None;
        }
        self.log_info(&alloc::format!("epsv: listening on port {}", chosen_port));
        // 229 reply: port only, no IP — client uses control-connection IP
        let mut resp = String::from("229 Entering Extended Passive Mode (|||");
        let mut port_buf = [0u8; 6];
        let ps = fmt_u32(chosen_port as u32, &mut port_buf);
        resp.push_str(core::str::from_utf8(ps).unwrap_or("0"));
        resp.push_str("|)\r\n");
        self.send_raw(resp.as_bytes());
        Some((listener, chosen_port))
    }

    /// PASV + wait for next data command inline (LIST/RETR/STOR).
    ///
    /// RFC 959 flow (what FileZilla / WinSCP do):
    ///   1. PASV  → 227 (server opens listener)
    ///   2. LIST  → server reads command on control socket
    ///   3. 150   → server sends 150, which triggers the client to connect data port
    ///   4. data connection accepted (blocking)
    ///   5. transfer → 226
    ///
    /// The listener is passed down to do_list/do_retr/do_stor so they can
    /// send 150 *before* accepting — the 150 is what signals the client to
    /// connect to the data port.
    pub(super) fn cmd_pasv_list(&mut self, _arg: &str) {
        let listener = match self.open_pasv_listener() {
            Some(l) => l,
            None => return,
        };

        // Read the transfer command from the control socket (blocking, up to 30 s).
        let next = self.read_one_command();
        if next.is_empty() {
            net::tcp_close(listener);
            return;
        }
        let (cmd, arg) = split_cmd_owned(&next);
        match cmd.as_str() {
            "LIST" => self.do_list_pasv(listener, &arg),
            "NLST" => self.do_nlst_pasv(listener, &arg),
            "MLSD" => self.do_mlsd_pasv(listener, &arg),
            "RETR" => self.do_retr_pasv(listener, &arg),
            "STOR" => self.do_stor_pasv(listener, &arg),
            "STOU" => {
                self.stou_filename = self.resolve_stou("STOU", &arg);
                let p = self.stou_filename.clone();
                self.do_stor_pasv(listener, &p);
                self.finish_stou();
            }
            "APPE" => self.do_appe_pasv(listener, &arg),
            _ => {
                net::tcp_close(listener);
                self.reply("503", "Bad sequence of commands.");
            }
        }
    }

    /// Accept a data connection from a PASV listener (blocking, 30 s timeout).
    /// Closes the listener regardless. Returns the data socket or u32::MAX.
    pub(super) fn accept_pasv_listener(&mut self, listener: u32) -> u32 {
        let (sock, _, _) = net::tcp_accept(listener);
        net::tcp_close(listener);
        if sock == u32::MAX {
            self.reply("425", "Failed to establish data connection.");
        }
        sock
    }

    /// PORT + wait for next data command inline
    pub(super) fn cmd_port_list(&mut self, arg: &str) {
        let (port_ip, port) = match parse_port_arg(arg) {
            Some(v) => v,
            None => {
                self.reply("501", "Syntax error in PORT.");
                return;
            }
        };
        // If the client reports a loopback or unspecified address (common when the
        // client itself is behind NAT and sees its own connection as 127.x), use the
        // actual remote IP of the control connection instead.
        let ip = if port_ip[0] == 127 || port_ip == [0, 0, 0, 0] {
            self.remote_ip
        } else {
            port_ip
        };
        self.log_info(&alloc::format!(
            "active mode: connecting to {}.{}.{}.{}:{}",
            ip[0],
            ip[1],
            ip[2],
            ip[3],
            port
        ));
        self.reply("200", "PORT command successful.");
        let next = self.read_one_command();
        let (cmd, darg) = split_cmd_owned(&next);
        let data_sock = net::tcp_connect(&ip, port, 5000);
        if data_sock == u32::MAX {
            self.reply("425", "Can't open data connection.");
            return;
        }
        match cmd.as_str() {
            "LIST" => self.do_list(data_sock, &darg),
            "NLST" => self.do_nlst(data_sock, &darg),
            "MLSD" => self.do_mlsd(data_sock, &darg),
            "RETR" => self.do_retr(data_sock, &darg),
            "STOR" => self.do_stor(data_sock, &darg),
            "STOU" => {
                self.stou_filename = self.resolve_stou("STOU", &darg);
                let p = self.stou_filename.clone();
                self.do_stor(data_sock, &p);
                self.finish_stou();
            }
            "APPE" => self.do_appe(data_sock, &darg),
            _ => {
                net::tcp_close(data_sock);
                self.reply("503", "Bad sequence of commands.");
            }
        }
    }

    pub(super) fn cmd_eprt_list(&mut self, arg: &str) {
        // Format: EPRT |<net-prt>|<net-addr>|<tcp-port>|
        // Example: EPRT |1|192.168.1.2|50000|
        let (ip, port) = match parse_eprt_arg(arg) {
            Some(v) => v,
            None => {
                self.reply("501", "Syntax error in EPRT.");
                return;
            }
        };
        // Loopback fix (same as PORT)
        let connect_ip = if ip[0] == 127 || ip == [0, 0, 0, 0] {
            self.remote_ip
        } else {
            ip
        };
        self.log_info(&alloc::format!(
            "eprt: connecting to {}.{}.{}.{}:{}",
            connect_ip[0],
            connect_ip[1],
            connect_ip[2],
            connect_ip[3],
            port
        ));
        self.reply("200", "EPRT command successful.");
        let next = self.read_one_command();
        let (cmd, darg) = split_cmd_owned(&next);
        let data_sock = net::tcp_connect(&connect_ip, port, 5000);
        if data_sock == u32::MAX {
            self.reply("425", "Can't open data connection.");
            return;
        }
        match cmd.as_str() {
            "LIST" => self.do_list(data_sock, &darg),
            "NLST" => self.do_nlst(data_sock, &darg),
            "MLSD" => self.do_mlsd(data_sock, &darg),
            "RETR" => self.do_retr(data_sock, &darg),
            "STOR" => self.do_stor(data_sock, &darg),
            "STOU" => {
                self.stou_filename = self.resolve_stou("STOU", &darg);
                let p = self.stou_filename.clone();
                self.do_stor(data_sock, &p);
                self.finish_stou();
            }
            "APPE" => self.do_appe(data_sock, &darg),
            _ => {
                net::tcp_close(data_sock);
                self.reply("503", "Bad sequence of commands.");
            }
        }
    }
}

fn parse_port_arg(arg: &str) -> Option<([u8; 4], u16)> {
    let mut nums = [0u32; 6];
    let mut idx = 0;
    let mut cur = 0u32;
    for b in arg.bytes() {
        match b {
            b'0'..=b'9' => {
                cur = cur * 10 + (b - b'0') as u32;
            }
            b',' => {
                if idx >= 6 {
                    return None;
                }
                nums[idx] = cur;
                idx += 1;
                cur = 0;
            }
            _ => {}
        }
    }
    if idx == 5 {
        nums[5] = cur;
    } else {
        return None;
    }
    let ip = [nums[0] as u8, nums[1] as u8, nums[2] as u8, nums[3] as u8];
    let port = (nums[4] as u16) * 256 + nums[5] as u16;
    Some((ip, port))
}

fn format_227(ip: &[u8; 4], p1: u8, p2: u8) -> String {
    let mut s = String::from("227 Entering Passive Mode (");
    push_u8_str(&mut s, ip[0]);
    s.push(',');
    push_u8_str(&mut s, ip[1]);
    s.push(',');
    push_u8_str(&mut s, ip[2]);
    s.push(',');
    push_u8_str(&mut s, ip[3]);
    s.push(',');
    push_u8_str(&mut s, p1);
    s.push(',');
    push_u8_str(&mut s, p2);
    s.push_str(")\r\n");
    s
}

fn push_u8_str(s: &mut String, v: u8) {
    let mut buf = [0u8; 4];
    let slice = fmt_u32(v as u32, &mut buf);
    s.push_str(core::str::from_utf8(slice).unwrap_or("0"));
}

/// Parse EPRT argument: |<net-prt>|<net-addr>|<tcp-port>|
/// net-prt: 1=IPv4, 2=IPv6 (only IPv4 supported)
fn parse_eprt_arg(arg: &str) -> Option<([u8; 4], u16)> {
    let bytes = arg.as_bytes();
    if bytes.is_empty() {
        return None;
    }
    let delim = bytes[0]; // Usually '|'
                          // Split by delimiter, skipping first empty part
    let mut parts: [&str; 4] = [""; 4];
    let mut idx = 0;
    let mut start = 1; // skip first delimiter
    for i in 1..arg.len() {
        if bytes[i] == delim {
            if idx < 4 {
                parts[idx] = &arg[start..i];
                idx += 1;
            }
            start = i + 1;
        }
    }
    if idx < 3 {
        return None;
    }
    // parts[0] = net-prt ("1"), parts[1] = address, parts[2] = port
    if parts[0] != "1" {
        return None;
    } // Only IPv4
    let ip = parse_ip_str(parts[1])?;
    let port = parse_u16(parts[2])?;
    Some((ip, port))
}

fn parse_ip_str(s: &str) -> Option<[u8; 4]> {
    let mut parts = [0u8; 4];
    let mut idx = 0;
    let mut num: u32 = 0;
    let mut has = false;
    for b in s.bytes() {
        match b {
            b'0'..=b'9' => {
                num = num * 10 + (b - b'0') as u32;
                has = true;
            }
            b'.' => {
                if !has || idx >= 3 || num > 255 {
                    return None;
                }
                parts[idx] = num as u8;
                idx += 1;
                num = 0;
                has = false;
            }
            _ => return None,
        }
    }
    if !has || idx != 3 || num > 255 {
        return None;
    }
    parts[3] = num as u8;
    Some(parts)
}

fn parse_u16(s: &str) -> Option<u16> {
    let mut val: u32 = 0;
    for b in s.bytes() {
        if b < b'0' || b > b'9' {
            return None;
        }
        val = val * 10 + (b - b'0') as u32;
        if val > 65535 {
            return None;
        }
    }
    Some(val as u16)
}
