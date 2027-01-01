// SPDX-License-Identifier: MIT
//! Response headers have one deadline, including partial reads and TLS records.
//! Keep body, download and handshake timeouts independent.
use super::{find_header_end, FetchError, MAX_HEADER_SIZE, RECV_BUF_SIZE};
use alloc::vec::Vec;
use anyos_std::{net, sys::uptime_ms};

#[derive(Clone, Copy)]
pub(crate) struct Wait {
    start: u32,
    page: Option<u32>,
}

pub(super) fn active(page: Option<u32>) -> Result<(), FetchError> {
    if page.is_some_and(|id| !crate::page_numbers::PAGES.is_valid(id)) {
        Err(FetchError::Cancelled)
    } else {
        Ok(())
    }
}

impl Wait {
    pub(crate) fn remaining(self) -> Result<u32, FetchError> {
        active(self.page)?;
        let elapsed = uptime_ms().wrapping_sub(self.start);
        if elapsed >= crate::tls::PATIENCE_MS {
            return Err(FetchError::Timeout);
        }
        Ok(crate::tls::PATIENCE_MS - elapsed)
    }
}

pub(super) fn read(
    sock: u32,
    tls: Option<u32>,
    page: Option<u32>,
    start: u32,
) -> Result<(Vec<u8>, usize), FetchError> {
    let wait = Wait { start, page };
    let mut bytes = Vec::new();
    let mut buf = [0; RECV_BUF_SIZE];
    loop {
        wait.remaining()?;
        let n = if let Some(handle) = tls {
            let count = crate::tls::recv_header(sock, handle, &mut buf, wait);
            wait.remaining()?;
            count.max(0) as usize
        } else {
            match net::tcp_recv_available(sock) {
                u32::MAX | 0xFFFF_FFFE => 0,
                0 => {
                    anyos_std::process::sleep(super::RECV_POLL_MS);
                    continue;
                }
                n => {
                    let len = (n as usize).min(RECV_BUF_SIZE);
                    let count = net::tcp_recv(sock, &mut buf[..len]);
                    if count == u32::MAX {
                        0
                    } else {
                        count as usize
                    }
                }
            }
        };
        if n == 0 {
            return Err(if bytes.is_empty() {
                FetchError::Disconnected
            } else {
                FetchError::NoResponse
            });
        }
        bytes.extend_from_slice(&buf[..n]);
        if let Some(end) = find_header_end(&bytes) {
            return Ok((bytes, end));
        }
        if bytes.len() > MAX_HEADER_SIZE {
            return Err(FetchError::NoResponse);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expired_wait_and_cancelled_navigation_are_distinct_from_disconnect() {
        let start = uptime_ms().wrapping_sub(crate::tls::PATIENCE_MS);
        assert!(matches!(read(0, None, None, start), Err(FetchError::Timeout)));
        let pages = &crate::page_numbers::PAGES;
        let old = pages.follow(0);
        let other = pages.follow(0);
        pages.end(old);
        assert!(matches!(read(0, None, Some(old), uptime_ms()), Err(FetchError::Cancelled)));
        assert!(active(Some(other)).is_ok());
        pages.end(other);
    }
}
