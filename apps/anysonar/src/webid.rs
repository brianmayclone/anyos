//! Collects what a device's web interface reveals about the product:
//! title, Server header, a bounded page prefix and certificate names.
//! Same tier as the port scan (only own subnet for users). One `GET /` per
//! web port, no redirects, no logins, nothing is stored on the device.

use crate::devid::Page;
use crate::{port_tls, util};
use anyos_std::{format, Vec};
use core::sync::atomic::{AtomicBool, Ordering};

/// Web ports in the order they are tried. Plain HTTP first: it is faster
/// and the page title usually names the product.
const PLAIN: [u16; 10] = [80, 5000, 8080, 8000, 8123, 3000, 32400, 8096, 1400, 9000];
const TLS: [u16; 5] = [443, 5001, 8443, 8006, 9443];
const MAX_PAGES: usize = 4;
const LIMIT: usize = 8192;

fn fetch_plain(ip: core::net::IpAddr, port: u16, run: &AtomicBool) -> Vec<u8> {
    let sock = util::connect_ip(ip, port, 900);
    if sock == u32::MAX {
        return Vec::new();
    }
    let request = format!(
        "GET / HTTP/1.0\r\nHost: {}\r\nUser-Agent: anysonar/1.0\r\nConnection: close\r\n\r\n",
        crate::address::Target{ip,zone:None}.authority(port)
    );
    let mut data = Vec::new();
    if anyos_std::net::tcp_send(sock, request.as_bytes()) != u32::MAX {
        let end = util::now_ms().wrapping_add(1200);
        let mut buf = [0u8; 1024];
        while run.load(Ordering::Relaxed) && (end.wrapping_sub(util::now_ms()) as i32) > 0 && data.len() < LIMIT {
            let avail = anyos_std::net::tcp_recv_available(sock);
            if avail >= u32::MAX - 1 {
                break;
            }
            if avail == 0 {
                util::sleep(20);
                continue;
            }
            let n = anyos_std::net::tcp_recv(sock, &mut buf);
            if n == 0 || n == u32::MAX {
                break;
            }
            data.extend_from_slice(&buf[..(n as usize).min(buf.len())]);
        }
    }
    anyos_std::net::tcp_close(sock);
    data
}

/// Fetch the front page of up to four open web ports.
pub fn collect(ip: core::net::IpAddr, open_ports: &[u16], run: &AtomicBool) -> Vec<Page> {
    let mut pages = Vec::new();
    if util::check_scan_ip(ip).is_err() {
        return pages;
    }
    for port in PLAIN {
        if pages.len() >= MAX_PAGES || !run.load(Ordering::Relaxed) {
            break;
        }
        if open_ports.contains(&port) {
            let raw = fetch_plain(ip, port, run);
            let page = Page::from_response(port, &raw);
            if page.status != 0 {
                pages.push(page);
            }
        }
    }
    for port in TLS {
        if pages.len() >= MAX_PAGES || !run.load(Ordering::Relaxed) {
            break;
        }
        if open_ports.contains(&port) {
            let (cert, raw) = port_tls::get(ip, port, &util::ip_str(&ip), "/", LIMIT);
            let mut page = Page::from_response(port, &raw);
            page.https = true;
            page.cert = cert;
            if page.status != 0 || !page.cert.is_empty() {
                pages.push(page);
            }
        }
    }
    pages
}
