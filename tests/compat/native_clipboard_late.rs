// SPDX-License-Identifier: MIT
//! Disposable desktop guest. Build with build-native-window.sh cliplate
//! native_clipboard_late.rs OUTPUT and run /System/bin/cliplate.
//! With an older desktop and a new DLIB, pass "legacy" to queue an
//! untagged stale reply before the sequence barrier instead of timing out.
//! Time out a real DLIB call on a private command channel. Queue its delayed
//! reply on our own subscription just before asking the desktop for fresh text.
#![no_std]
#![no_main]

use libcompositor_client::raw;

use anyos_std::{format, ipc, println, process};
anyos_std::entry!(main);

const TEXT: u32 = 0;
const HTML: u32 = 2;
const CURRENT: &[u8] = b"current";
const STALE: &[u8] = b"expired";

fn require(ok: bool, code: u32) {
    if !ok {
        println!("LATE error {}", code);
        process::exit(code);
    }
}

fn read_text(channel: u32, sub: u32) -> bool {
    let mut bytes = [0; 32];
    let mut kind = u32::MAX;
    let len = (raw::exports().get_clipboard)(
        channel,
        sub,
        bytes.as_mut_ptr(),
        bytes.len() as u32,
        &mut kind,
    );
    kind == TEXT && len == CURRENT.len() as u32 && &bytes[..CURRENT.len()] == CURRENT
}

fn main() {
    // The kernel maps this flat DLIB at startup, as for libcompositor_client.
    let api = raw::exports();
    require(api.magic == *b"DLIB" && api.num_exports >= 34, 10);
    // SAFETY: the raw table reserves this slot as usize. The function type
    // matches get_clipboard_html in libcompositor/src/exports.rs.
    let html: extern "C" fn(u32, u32, *mut u8, u32) -> u32 =
        unsafe { core::mem::transmute(api.get_clipboard_html) };
    let mut sub = 0;
    let desktop = (api.init)(&mut sub);
    let tid = process::getpid();
    let replies = ipc::evt_chan_create(&format!("compositor.reply.{}", tid));
    let private = ipc::evt_chan_create(&format!("cliplate.{}", tid));
    require(desktop != 0 && replies != 0 && private != 0, 11);
    let capture = ipc::evt_chan_subscribe(private, 0);
    (api.set_clipboard)(desktop, CURRENT.as_ptr(), CURRENT.len() as u32, TEXT);
    require(read_text(desktop, sub), 12); // Includes protocol negotiation.

    let legacy = process::args(&mut [0; 64]) == "legacy";
    let mut failed = false;
    let mut previous = None;
    for (kind, destroyed) in [(HTML, false), (TEXT, false), (TEXT, true)] {
        let request = if legacy {
            0
        } else {
            let mut bytes = [0; 32];
            let cap = bytes.len() as u32;
            let len = if kind == HTML {
                html(private, sub, bytes.as_mut_ptr(), cap)
            } else {
                (api.get_clipboard)(private, sub, bytes.as_mut_ptr(), cap, core::ptr::null_mut())
            };
            require(len == 0, 13);
            let mut cmd = [0; 5];
            require(ipc::evt_chan_poll(private, capture, &mut cmd), 14);
            let request = cmd[1];
            require(cmd == [0x1012, request, cap, tid, kind], 15);
            request
        };
        if let Some(last) = previous {
            require(
                (last == 0 && request == 0) || (last != 0 && request > last),
                16,
            );
        }
        previous = Some(request);

        let size = STALE.len() as u32;
        let id = ipc::shm_create(size);
        require(id != 0, 17);
        if destroyed {
            ipc::shm_destroy(id);
            require(ipc::shm_size(id) == 0, 18);
        } else {
            let addr = ipc::shm_map(id);
            require(addr != 0, 19);
            // The mapping holds the entire synthetic reply.
            unsafe { core::ptr::copy_nonoverlapping(STALE.as_ptr(), addr as *mut u8, STALE.len()) };
            ipc::shm_unmap(id);
        }
        let reply = if request == 0 {
            [0x2010, id, size, kind, tid]
        } else {
            [0x2012, id, size, kind, request]
        };
        require(ipc::evt_chan_wait(replies, sub, 0) == 0, 20);
        ipc::evt_chan_emit_to(replies, sub, &reply);
        require(ipc::evt_chan_wait(replies, sub, 0) == 1, 21);
        let current = read_text(desktop, sub);
        println!(
            "LATE kind={} destroyed={} request={} current={}",
            kind, destroyed, request, current
        );
        failed |= !current;
        if !destroyed {
            ipc::shm_destroy(id);
        }
        // On the old client a real reply is still on its way. Drain it
        // through a sequence query before starting the next case.
        require(
            api.clipboard_sequence
                .map_or(false, |query| query(desktop, sub) != 0),
            22,
        );
    }
    require(!failed, 23);
}
