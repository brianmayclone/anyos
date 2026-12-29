// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! Errors of pages in the log of the system, for the Event Viewer: which
//! server refused a request and what no script handled. Never a path,
//! parameter, cookie or anything a page said.

use crate::http::FetchError;
use alloc::{collections::VecDeque, format, string::String};
use libstd::sync::Mutex;

/// Pages can repeat an error with each picture they draw.
const REMEMBERED: usize = 32;
/// Lines of one run of Surf.
const LIMIT: u32 = 500;

static WRITTEN: Mutex<(VecDeque<String>, u32)> = Mutex::new((VecDeque::new(), 0));

pub(crate) fn init() {
    libwebview::js::problems::on_problem(write);
}

/// A request of a script that failed.
pub(crate) fn request(host: &str, method: &str, result: Result<u16, &FetchError>) {
    let method = match method {
        "GET" | "HEAD" | "POST" | "PUT" | "PATCH" | "DELETE" | "OPTIONS" => method,
        _ => "request",
    };
    match result {
        Ok(status) if status < 400 => {}
        Ok(status) => write(&format!("{host}: {method} answered {status}")),
        Err(error) => write(&format!("{host}: {method} failed, {}", reason(error))),
    }
}

fn reason(error: &FetchError) -> &'static str {
    match error {
        FetchError::InvalidUrl => "address not allowed",
        FetchError::DnsFailure => "server name not found",
        FetchError::ConnectFailure => "no connection",
        FetchError::SendFailure => "connection broke while sending",
        FetchError::NoResponse => "no answer",
        FetchError::TooManyRedirects => "too many redirects",
        FetchError::TlsHandshakeFailed => "no secure connection",
        FetchError::Untrusted { .. } => "certificate refused",
    }
}

fn write(line: &str) {
    {
        let Ok(mut written) = WRITTEN.lock() else { return };
        if written.1 >= LIMIT || written.0.iter().any(|earlier| earlier == line) {
            return;
        }
        if written.0.len() == REMEMBERED {
            written.0.pop_front();
        }
        written.0.push_back(line.into());
        written.1 += 1;
    }
    anyos_std::log_warn!("page {}", line);
}
