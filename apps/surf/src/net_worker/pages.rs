// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! Documents of tabs.

use super::*;

/// The document of a tab.
pub(super) fn navigate(req: FetchRequest, ticket: Ticket, pool: &mut ConnPool) {
    let FetchRequest::Navigate {
        tab_index,
        url,
        mut cookies,
        generation,
        ..
    } = req else { return };
    let Ticket { request_id, submitted_ms, dequeued_ms } = ticket;
    surf_net_log!("navigate: {}://{}{}", url.scheme, url.host, url.path);

    match http::fetch(&url, &mut cookies, pool) {
        Ok(mut response) => {
            // Preserve the server response, including challenge pages.
            // An alternate search provider requires a new user navigation.
            stamp_worker_timing(
                &mut response.timing,
                request_id,
                submitted_ms,
                dequeued_ms,
            );
            enqueue_result(FetchResult::NavDone {
                tab_index,
                response,
                url,
                cookies,
                generation,
            });
        }
        Err(e) => {
            enqueue_result(FetchResult::NavError {
                tab_index,
                unknown_host: matches!(e, FetchError::DnsFailure),
                not_opened: refusal(&e, &url, None),
                error_msg: fetch_error_msg(e),
                generation,
            });
        }
    }
}

/// The answer to a form.
pub(super) fn navigate_post(req: FetchRequest, ticket: Ticket, pool: &mut ConnPool) {
    let FetchRequest::NavigatePost {
        tab_index,
        url,
        posted,
        mut cookies,
        generation,
        ..
    } = req else { return };
    let Ticket { request_id, submitted_ms, dequeued_ms } = ticket;
    surf_net_log!("navigate POST: {}://{}{}", url.scheme, url.host, url.path);

    match http::fetch_post(&url, &posted, &mut cookies, pool) {
        Ok(mut response) => {
            stamp_worker_timing(
                &mut response.timing,
                request_id,
                submitted_ms,
                dequeued_ms,
            );
            enqueue_result(FetchResult::NavDone {
                tab_index,
                response,
                url,
                cookies,
                generation,
            });
        }
        Err(e) => {
            enqueue_result(FetchResult::NavError {
                tab_index,
                unknown_host: matches!(e, FetchError::DnsFailure),
                not_opened: refusal(&e, &url, Some(&posted)),
                error_msg: fetch_error_msg(e),
                generation,
            });
        }
    }
}

/// Map a `FetchError` to a static error message string.
pub(super) fn fetch_error_msg(e: FetchError) -> &'static str {
    match e {
        FetchError::InvalidUrl => "Invalid URL",
        FetchError::DnsFailure => "DNS lookup failed",
        FetchError::ConnectFailure => "Connection failed",
        FetchError::SendFailure => "Send failed",
        FetchError::Timeout => "Server response timed out",
        FetchError::Cancelled => "Request cancelled",
        FetchError::IncompleteBody => "Incomplete response",
        FetchError::Disconnected | FetchError::NoResponse => "No response",
        FetchError::TooManyRedirects => "Too many redirects",
        FetchError::TlsHandshakeFailed => "TLS handshake failed",
        FetchError::Untrusted { .. } => "The server could not prove its identity",
    }
}

pub(super) fn refusal(error: &FetchError, url: &Url, posted: Option<&http::Posted>) -> Box<Refusal> {
    let (host, cause) = match error {
        FetchError::Untrusted { host, code } => (host.clone(), Cause::Certificate(*code)),
        _ => (url.host.clone(), Cause::Connection(match error {
            FetchError::InvalidUrl => "This address is not valid.",
            FetchError::DnsFailure => "There is no server with this name, or this computer is not connected to the internet.",
            FetchError::ConnectFailure => "The server cannot be reached. It may be switched off, or this computer is not connected to the internet.",
            FetchError::TooManyRedirects => "The server only ever leads to other addresses and never to a page.",
            FetchError::TlsHandshakeFailed => "No secure connection to the server could be made.",
            FetchError::Timeout => "The server did not answer in time.",
            FetchError::IncompleteBody => "The server sent an incomplete or invalid response.",
            _ => "The server ended the connection without an answer.",
        })),
    };
    Box::new(Refusal {
        host,
        asked: !matches!(cause, Cause::Certificate(code) if libtls::may_be_trusted(code)),
        cause,
        url: crate::ui::format_url(url),
        posted: posted.cloned(),
        replace: false,
        allowed: false,
    })
}
