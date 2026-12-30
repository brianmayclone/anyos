//! Shows web pages for programs of other systems, such as Android apps, that
//! have no browser of their own. One for each program, started by whoever
//! starts the program:
//!
//!     webview SOCKET [--text | --broker]
//!
//! With `--text` it shows pages without scripts only.
//!
//! Only programs of the same user and starter may connect. Before the first
//! one it gives up files, the network and other programs for good, so a page
//! has nothing to reach. The service ends with the last connection. What it
//! does with a page is in libwebpage, the messages are in libwebwire.
#![no_std]
#![no_main]

mod broker;
mod client;

use anyos_std::{net::LxeStream, process, sys, Vec};
use client::Client;

anyos_std::entry!(main);

/// Nobody has connected for this long: the program ended early.
const PATIENCE_MS: u32 = 60_000;
/// Between two looks at the connections, with and without something to do.
const BUSY_MS: u32 = 4;
const QUIET_MS: u32 = 12;
/// One program may have several processes with pages.
const MOST_CLIENTS: usize = 16;

fn main() {
    let mut buffer = [0u8; 256];
    let args = process::args(&mut buffer).trim();
    let (args, text_only) = match args.strip_suffix(" --text") {
        Some(rest) => (rest, true),
        None => (args, false),
    };
    let (socket, transport) = match args.strip_suffix(" --broker") {
        Some(name) => (name, Some(broker::start())),
        None => (args, None),
    };
    let listener = match LxeStream::listen_for_own_siblings(socket) {
        Ok(listener) => listener,
        Err(code) => {
            if transport.is_none() {
                anyos_std::println!("webview: cannot wait at '{}' ({})", socket, code);
            }
            process::exit(1);
        }
    };
    // Nobody has sent anything yet. The broker of the tests still needs pipes.
    if transport.is_none() {
        let fonts = libfont_client::init();
        if fonts {
            libfont_client::load_all();
        }
        if !fonts || !libwebpage::prepare() || !process::draw_only() {
            anyos_std::println!("webview: cannot draw or give up its rights");
            process::exit(1);
        }
    }
    let started = sys::uptime_ms();
    let mut clients: Vec<Client> = Vec::new();
    let mut served = false;
    loop {
        while let Ok(Some(stream)) = listener.accept() {
            if clients.len() < MOST_CLIENTS {
                clients.push(Client::new(stream, transport, text_only));
                served = true;
            }
        }
        clients.retain_mut(Client::serve);
        if clients.is_empty() && (served || sys::uptime_ms().wrapping_sub(started) > PATIENCE_MS) {
            return;
        }
        process::sleep(if clients.iter().any(Client::is_busy) { BUSY_MS } else { QUIET_MS });
    }
}
