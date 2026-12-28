//! Every connection has its own thread, so that a slow reader does not keep the
//! others waiting.

use crate::response::handle_request;
use crate::sites::SiteConfig;
use anyos_std::process::{sleep, Thread};
use anyos_std::lock::Lock;
use anyos_std::{net, Vec};

/// More connections wait until one of these has ended.
const MOST: usize = 64;
const STACK: usize = 128 * 1024;

/// Connections that no thread has taken yet, with the sites of their port.
static NEXT: Lock<Vec<(u32, u16, &'static [SiteConfig])>> = Lock::new(Vec::new());

pub fn serve(listener: u32, port: u16, sites: Vec<SiteConfig>) -> ! {
    let sites: &'static [SiteConfig] = sites.leak();
    let mut threads: Vec<Thread> = Vec::new();
    loop {
        threads.retain_mut(|thread| thread.try_join().is_none());
        if threads.len() >= MOST {
            sleep(10);
            continue;
        }
        let (sock, _, _) = net::tcp_accept(listener);
        if sock == u32::MAX {
            continue;
        }
        NEXT.with(|next| next.push((sock, port, sites)));
        match Thread::spawn_with_stack(answer, STACK, "httpd-connection") {
            Ok(thread) => threads.push(thread),
            Err(_) => answer(),
        }
    }
}

fn answer() {
    // Any thread may take any connection, there is one for each.
    if let Some((sock, port, sites)) = NEXT.with(|next| next.pop()) {
        handle_request(sock, sites, port);
        net::tcp_close(sock);
    }
}
