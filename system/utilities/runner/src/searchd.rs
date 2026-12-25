// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! IPC client for the searchd daemon.

use anyos_std::{String, Vec};

const PIPE_NAME: &str = "searchd";

/// A single search result from searchd.
#[derive(Clone)]
pub struct FileResult {
    pub path: String,
    pub name: String,
    pub kind: String,
    pub size: u32,
}

/// The service may be busy with its index. Then ask again.
const ANSWER_LIMIT_MS: u32 = 3000;

pub enum Answer {
    Waiting,
    Late,
    Files(Vec<FileResult>),
}

/// A question to searchd. The answer comes later, so typing never waits.
pub struct Query {
    pub text: String,
    pipe: u32,
    asked: u32,
    data: Vec<u8>,
}

impl Query {
    /// None if searchd is not running.
    pub fn send(text: &str) -> Option<Query> {
        static NUMBER: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
        let service = anyos_std::ipc::pipe_open(PIPE_NAME);
        if service == 0 {
            return None;
        }
        // Each question has its own pipe. A late answer never meets the next one.
        let number = NUMBER.fetch_add(1, core::sync::atomic::Ordering::Relaxed) & 0xfff;
        let id = anyos_std::process::getpid() & 0xf_ffff | number << 20;
        let pipe = anyos_std::ipc::pipe_create(&anyos_std::format!("searchd-{}", id));
        if pipe == 0 {
            return None;
        }
        let request = anyos_std::format!("{}\tSEARCH {}\n", id, text);
        anyos_std::ipc::pipe_write(service, request.as_bytes());
        Some(Query { text: String::from(text), pipe, asked: anyos_std::sys::uptime_ms(), data: Vec::new() })
    }

    pub fn poll(&mut self) -> Answer {
        let mut chunk = [0u8; 4096];
        loop {
            let n = anyos_std::ipc::pipe_read(self.pipe, &mut chunk);
            if n == 0 || n == u32::MAX {
                break;
            }
            self.data.extend_from_slice(&chunk[..n as usize]);
        }
        if self.data.ends_with(b"\n\n") {
            Answer::Files(parse_response(&self.data))
        } else if anyos_std::sys::uptime_ms().wrapping_sub(self.asked) > ANSWER_LIMIT_MS {
            Answer::Late
        } else {
            Answer::Waiting
        }
    }
}

impl Drop for Query {
    fn drop(&mut self) {
        anyos_std::ipc::pipe_close(self.pipe);
    }
}

fn parse_response(data: &[u8]) -> Vec<FileResult> {
    let text = match core::str::from_utf8(data) {
        Ok(s) => s,
        Err(_) => return Vec::new(),
    };

    let mut lines = text.split('\n');
    let header = match lines.next() {
        Some(h) => h,
        None => return Vec::new(),
    };
    if !header.starts_with("OK\t") {
        return Vec::new();
    }

    let mut results = Vec::new();
    for line in lines {
        if line.is_empty() {
            continue;
        }
        let mut parts = line.splitn(4, '\t');
        let path = match parts.next() {
            Some(s) => s,
            None => continue,
        };
        let name = match parts.next() {
            Some(s) => s,
            None => continue,
        };
        let kind = match parts.next() {
            Some(s) => s,
            None => continue,
        };
        let size_str = match parts.next() {
            Some(s) => s,
            None => continue,
        };
        results.push(FileResult {
            path: String::from(path),
            name: String::from(name),
            kind: String::from(kind),
            size: parse_u32(size_str),
        });
    }
    results
}

fn parse_u32(s: &str) -> u32 {
    let mut val = 0u32;
    for b in s.bytes() {
        if b >= b'0' && b <= b'9' {
            val = val.wrapping_mul(10).wrapping_add((b - b'0') as u32);
        } else {
            break;
        }
    }
    val
}

/// Format file size as human-readable string.
pub fn fmt_size(size: u32) -> String {
    anyos_std::i18n::size(size as u64)
}
