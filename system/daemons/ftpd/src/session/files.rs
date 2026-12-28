// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Folders and names: change, make, remove, rename, and what the user may reach.
use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::{fs, sys};

use super::text::{fmt_u32, fmt_u64, format_mdtm_timestamp, is_leap};
use super::Session;

impl Session<'_> {
    fn set_cwd(&mut self, path: &str) {
        let plen = path.len().min(256);
        self.cwd[..plen].copy_from_slice(&path.as_bytes()[..plen]);
        self.cwd_len = plen;
    }

    /// Resolve a relative or absolute client path against current working directory.
    pub(super) fn resolve_path(&self, path: &str) -> String {
        let abs = if path.starts_with('/') {
            String::from(path)
        } else {
            let cwd = self.cwd_str();
            let mut s = String::from(cwd);
            if !cwd.ends_with('/') {
                s.push('/');
            }
            s.push_str(path);
            s
        };
        normalize_path(&abs)
    }

    /// Check if authenticated user can access path (read or write).
    pub(super) fn can_access(&self, path: &str, write: bool) -> bool {
        if self.anonymous {
            // Check wildcard shares first (*:path:rw allows anonymous write)
            if self.cfg.shares_count > 0 {
                if self.cfg.check_access("*", path, write) {
                    return true;
                }
            }
            let root = self.cfg.anonymous_root_str();
            // Anonymous: read-only within anonymous_root (with proper boundary)
            if write {
                return false;
            }
            return path == root
                || (path.starts_with(root) && path.as_bytes().get(root.len()) == Some(&b'/'));
        }
        // Share permissions are always enforced.
        // chroot_users only controls whether the user can navigate *outside*
        // their share root — it does not bypass permission checks.
        if self.cfg.shares_count == 0 {
            // No shares configured at all: allow everything (open server).
            return true;
        }
        self.cfg.check_access(self.username_str(), path, write)
    }

    pub(super) fn cmd_pwd(&mut self) {
        let cwd = String::from(self.cwd_str());
        let mut msg = String::from("\"");
        msg.push_str(&cwd);
        msg.push_str("\" is current directory");
        self.reply("257", &msg);
    }

    pub(super) fn cmd_cwd(&mut self, arg: &str) {
        let new_path = self.resolve_path(arg);
        if !self.can_access(&new_path, false) {
            self.reply("550", "Permission denied.");
            return;
        }
        let mut stat_buf = [0u32; 7];
        if fs::stat(&new_path, &mut stat_buf) == u32::MAX {
            self.reply("550", "No such file or directory.");
            return;
        }
        self.set_cwd(&new_path);
        self.reply("250", "CWD command successful.");
    }

    pub(super) fn cmd_cdup(&mut self) {
        let cwd = String::from(self.cwd_str());
        let parent = String::from(parent_dir(&cwd));
        if !self.can_access(&parent, false) {
            self.reply("550", "Permission denied.");
            return;
        }
        self.set_cwd(&parent);
        self.reply("250", "CDUP command successful.");
    }

    /// Send STOU completion response with the unique filename.
    pub(super) fn finish_stou(&mut self) {
        if !self.stou_filename.is_empty() {
            // Extract just the filename part (after last /)
            let name = self
                .stou_filename
                .rsplit('/')
                .next()
                .unwrap_or(&self.stou_filename);
            let mut msg = String::from("FILE: ");
            msg.push_str(name);
            self.reply("250", &msg);
            self.stou_filename = String::new();
        }
    }

    /// Resolve STOU to a unique filename, return the effective path for STOR/STOU.
    pub(super) fn resolve_stou(&mut self, cmd: &str, arg: &str) -> String {
        if cmd == "STOU" {
            let cwd = String::from(self.cwd_str());
            generate_unique_name(&cwd, arg)
        } else {
            String::from(arg)
        }
    }

    pub(super) fn cmd_dele(&mut self, arg: &str) {
        let path = self.resolve_path(arg);
        if !self.can_access(&path, true) {
            self.reply("550", "Permission denied.");
            self.log_warn(&alloc::format!("delete denied: {}", path));
            return;
        }
        if fs::unlink(&path) == 0 {
            self.reply("250", "DELE command successful.");
            self.log_info(&alloc::format!("deleted: {}", path));
        } else {
            self.reply("550", "Delete failed.");
            self.log_warn(&alloc::format!("delete failed: {}", path));
        }
    }

    pub(super) fn cmd_mkd(&mut self, arg: &str) {
        let path = self.resolve_path(arg);
        if !self.can_access(&path, true) {
            self.reply("550", "Permission denied.");
            self.log_warn(&alloc::format!("mkdir denied: {}", path));
            return;
        }
        if fs::mkdir(&path) == 0 {
            let mut msg = String::from("\"");
            msg.push_str(&path);
            msg.push_str("\" directory created.");
            self.reply("257", &msg);
            self.log_info(&alloc::format!("mkdir: {}", path));
        } else {
            self.reply("550", "MKD failed.");
            self.log_warn(&alloc::format!("mkdir failed: {}", path));
        }
    }

    pub(super) fn cmd_rmd(&mut self, arg: &str) {
        let path = self.resolve_path(arg);
        if !self.can_access(&path, true) {
            self.reply("550", "Permission denied.");
            self.log_warn(&alloc::format!("rmdir denied: {}", path));
            return;
        }
        if fs::unlink(&path) == 0 {
            self.reply("250", "RMD command successful.");
            self.log_info(&alloc::format!("rmdir: {}", path));
        } else {
            self.reply("550", "RMD failed.");
            self.log_warn(&alloc::format!("rmdir failed: {}", path));
        }
    }

    pub(super) fn cmd_rnfr(&mut self, arg: &str) {
        let path = self.resolve_path(arg);
        if !self.can_access(&path, true) {
            self.reply("550", "Permission denied.");
            return;
        }
        let plen = path.len().min(256);
        self.rnfr[..plen].copy_from_slice(&path.as_bytes()[..plen]);
        self.rnfr_len = plen;
        self.reply("350", "Ready for RNTO.");
    }

    pub(super) fn cmd_rnto(&mut self, arg: &str) {
        if self.rnfr_len == 0 {
            self.reply("503", "Need RNFR first.");
            return;
        }
        let old = String::from(core::str::from_utf8(&self.rnfr[..self.rnfr_len]).unwrap_or(""));
        let new_path = self.resolve_path(arg);
        self.rnfr_len = 0;
        if fs::rename(&old, &new_path) == 0 {
            self.reply("250", "RNTO command successful.");
            self.log_info(&alloc::format!("renamed: {} -> {}", old, new_path));
        } else {
            self.reply("550", "Rename failed.");
            self.log_warn(&alloc::format!("rename failed: {} -> {}", old, new_path));
        }
    }

    pub(super) fn cmd_size(&mut self, arg: &str) {
        let path = self.resolve_path(arg);
        if !self.can_access(&path, false) {
            self.reply("550", "Permission denied.");
            return;
        }
        let mut stat_buf = [0u32; 7];
        if fs::stat(&path, &mut stat_buf) == u32::MAX {
            self.reply("550", "No such file.");
            return;
        }
        let size = fs::full_size(&path, stat_buf[1]);
        let mut buf = [0u8; 20];
        let s = fmt_u64(size, &mut buf);
        self.reply("213", core::str::from_utf8(s).unwrap_or("0"));
    }

    pub(super) fn cmd_mdtm(&mut self, arg: &str) {
        let path = self.resolve_path(arg);
        if !self.can_access(&path, false) {
            self.reply("550", "Permission denied.");
            return;
        }
        let mut stat_buf = [0u32; 7];
        if fs::stat(&path, &mut stat_buf) == u32::MAX {
            self.reply("550", "No such file.");
            return;
        }
        // stat_buf[6] = mtime (unix timestamp)
        let ts = format_mdtm_timestamp(stat_buf[6]);
        self.reply("213", &ts);
    }
}

fn normalize_path(path: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for seg in path.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            s => parts.push(s),
        }
    }
    if parts.is_empty() {
        return String::from("/");
    }
    let mut result = String::new();
    for p in &parts {
        result.push('/');
        result.push_str(p);
    }
    result
}

fn parent_dir(path: &str) -> &str {
    let trimmed = path.trim_end_matches('/');
    match trimmed.rfind('/') {
        Some(0) | None => "/",
        Some(i) => &trimmed[..i],
    }
}

/// Generate a unique filename for STOU in the given directory.
fn generate_unique_name(dir: &str, hint: &str) -> String {
    // Use a simple counter scheme: basename.1, basename.2, ...
    let base = if hint.is_empty() { "stou" } else { hint };
    // Try the original name first
    let mut path = String::from(dir);
    if !path.ends_with('/') {
        path.push('/');
    }
    path.push_str(base);
    let mut stat_buf = [0u32; 7];
    if fs::stat(&path, &mut stat_buf) == u32::MAX {
        return String::from(base); // doesn't exist, use as-is
    }
    // Try with numeric suffix
    for i in 1u32..10000 {
        let mut name = String::from(base);
        name.push('.');
        let mut buf = [0u8; 6];
        let s = fmt_u32(i, &mut buf);
        name.push_str(core::str::from_utf8(s).unwrap_or("1"));
        let mut full = String::from(dir);
        if !full.ends_with('/') {
            full.push('/');
        }
        full.push_str(&name);
        if fs::stat(&full, &mut stat_buf) == u32::MAX {
            return name;
        }
    }
    // Fallback
    let mut name = String::from(base);
    name.push_str(".stou");
    name
}

/// Get the current Unix timestamp by querying the RTC.
pub(super) fn current_unix_timestamp() -> u32 {
    let mut time_buf = [0u8; 8];
    sys::time(&mut time_buf);
    // time_buf: [year_lo, year_hi, month, day, hour, min, sec, 0]
    let year = time_buf[0] as u32 | ((time_buf[1] as u32) << 8);
    let month = time_buf[2] as u32;
    let day = time_buf[3] as u32;
    let hour = time_buf[4] as u32;
    let min = time_buf[5] as u32;
    let sec = time_buf[6] as u32;
    // Convert to Unix timestamp (days since epoch)
    let mut days = 0u32;
    for y in 1970..year {
        days += if is_leap(y) { 366 } else { 365 };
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
    for m in 0..(month.saturating_sub(1) as usize).min(12) {
        days += month_days[m];
    }
    days += day.saturating_sub(1);
    days * 86400 + hour * 3600 + min * 60 + sec
}
