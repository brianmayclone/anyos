// SPDX-License-Identifier: MIT
//! Disposable offline guest only. Build with build-native-window.sh clippending
//! native_clipboard_pending.rs OUTPUT and run /System/bin/clippending with argument parent.
//! Two processes deliberately leave the first clipboard reply unmapped while the
//! second reader asks for more bytes. Only synthetic data and numeric IDs are used.
#![no_std]
#![no_main]

use anyos_std::{format, ipc, println, process, sys, vec, Vec};
anyos_std::entry!(main);

const REGISTER: u32 = 0x100c;
const SET: u32 = 0x1011;
const GET: u32 = 0x1012;
const COPIED: u32 = 0x2003;
const DATA: u32 = 0x2010;
const TEXT: u32 = 0;
const HTML: u32 = 2;
const SECRET: u32 = 3;
const PREFIX: usize = 64 * 1024;
const FULL: usize = 1024 * 1024;

fn require(ok: bool, code: u32) {
    if !ok {
        println!("PENDING error {}", code);
        process::exit(code);
    }
}

fn sample(format: u32) -> Vec<u8> {
    let len = if format == HTML { FULL * 2 } else { FULL };
    let mut bytes = vec![0; len];
    for (i, b) in bytes.iter_mut().enumerate() {
        *b = b'A' + ((i + format as usize) % 26) as u8;
    }
    bytes[PREFIX - 1..PREFIX + 3].copy_from_slice("🐧".as_bytes());
    bytes
}

struct Client {
    commands: u32,
    replies: u32,
    subscription: u32,
    tid: u32,
}

impl Client {
    fn new() -> Self {
        let tid = process::getpid();
        let commands = ipc::evt_chan_create("compositor");
        let replies = ipc::evt_chan_create(&format!("compositor.reply.{}", tid));
        let subscription = ipc::evt_chan_subscribe(replies, 0);
        ipc::evt_chan_emit(commands, &[REGISTER, tid, subscription, replies, 0]);
        Self {
            commands,
            replies,
            subscription,
            tid,
        }
    }

    fn request(&self, command: [u32; 5], expected: u32) -> [u32; 5] {
        ipc::evt_chan_emit(self.commands, &command);
        let mut reply = [0; 5];
        let start = sys::uptime_ms();
        loop {
            while ipc::evt_chan_poll(self.replies, self.subscription, &mut reply) {
                if reply[0] == expected {
                    return reply;
                }
            }
            require(sys::uptime_ms().wrapping_sub(start) < 5000, 10);
            process::sleep(1);
        }
    }

    fn publish(&self, format: u32) {
        let bytes = sample(format);
        let size = bytes.len() as u32;
        let id = ipc::shm_create(size);
        require(id != 0, 11);
        let addr = ipc::shm_map(id);
        require(addr != 0, 12);
        // The new mapping has exactly the capacity requested above.
        unsafe { core::ptr::copy_nonoverlapping(bytes.as_ptr(), addr as *mut u8, bytes.len()) };
        let reply = self.request([SET, id, size, format, self.tid], COPIED);
        require(reply[1] == id && reply[3] == self.tid, 13);
        ipc::shm_unmap(id);
        ipc::shm_destroy(id);
    }

    fn fetch(&self, format: u32, capacity: usize) -> u32 {
        let want = if format == HTML { HTML } else { TEXT };
        let reply = self.request([GET, 0, capacity as u32, self.tid, want], DATA);
        let expected = if format == HTML { FULL * 2 } else { capacity };
        require(reply[1] != 0 && reply[2] == expected as u32, 14);
        require(reply[3] == format && reply[4] == self.tid, 15);
        reply[1]
    }
}

fn matches(id: u32, bytes: &[u8]) -> bool {
    if ipc::shm_size(id) < bytes.len() as u32 {
        return false;
    }
    let addr = ipc::shm_map(id);
    if addr == 0 {
        return false;
    }
    // The returned region covers the checked prefix. Compare before unmapping.
    let ok = unsafe { core::slice::from_raw_parts(addr as *const u8, bytes.len()) == bytes };
    ipc::shm_unmap(id);
    ok
}

fn main() {
    let client = Client::new();
    let reports = ipc::evt_chan_create("clippending.report");
    let mut args = [0; 64];
    let mode = process::args(&mut args);
    if let Ok(format) = mode.parse::<u32>() {
        let data = sample(format);
        let id = client.fetch(format, data.len());
        require(matches(id, &data), 16);
        ipc::evt_chan_emit(reports, &[DATA, client.tid, id, format, data.len() as u32]);
        return;
    }
    require(mode == "parent", 17);
    let sub = ipc::evt_chan_subscribe(reports, 0);
    client.publish(TEXT);
    client.publish(HTML);
    let mut failed = false;
    for (pending, second) in [(TEXT, TEXT), (HTML, HTML), (TEXT, HTML), (SECRET, SECRET)] {
        if pending == SECRET {
            client.publish(SECRET);
        }
        let first = client.fetch(pending, PREFIX);
        let child = process::spawn("/System/bin/clippending", &format!("clippending {}", second));
        require(
            child != 0 && child != u32::MAX && process::waitpid(child) == 0,
            18,
        );
        let mut report = [0; 5];
        require(ipc::evt_chan_poll(reports, sub, &mut report), 19);
        require(
            report[0] == DATA && report[1] == child && report[3] == second,
            20,
        );
        let other = report[2];
        let prefix = matches(first, &sample(pending)[..PREFIX]);
        let start = sys::uptime_ms();
        while ipc::shm_size(other) != 0 && sys::uptime_ms().wrapping_sub(start) < 3000 {
            process::sleep(25);
        }
        let reclaimed = ipc::shm_size(other) == 0;
        println!(
            "PENDING formats={}/{} ids={}/{} full={} prefix={} reclaimed={}",
            pending, second, first, other, report[4], prefix, reclaimed
        );
        failed |= !prefix || first == other || !reclaimed;
    }
    require(!failed, 21);
}
