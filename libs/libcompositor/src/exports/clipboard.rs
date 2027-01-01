//! Clipboard replies share the UI thread's subscription. A timed-out read
//! may still be in the queue when the next paste starts.
use super::{pause, poll_response, syscall, within, CLIP_FORMAT_HTML};
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};

const CMD_GET_CLIPBOARD: u32 = 0x1012;
const CMD_CLIPBOARD_SEQUENCE: u32 = 0x104B;
const RESP_CLIPBOARD_DATA: u32 = 0x2010;
const RESP_CLIPBOARD_SEQUENCE: u32 = 0x2011;
const RESP_CLIPBOARD_TAGGED: u32 = 0x2012;
const TAGGED_READS: u32 = 1;

static TAGGED: AtomicBool = AtomicBool::new(false);

fn next_request() -> u32 {
    static NEXT: AtomicU32 = AtomicU32::new(1);
    loop {
        let request = NEXT.fetch_add(1, Relaxed);
        if request != 0 {
            return request;
        }
    }
}

fn sequence(channel: u32, sub: u32, tid: u32) -> Option<u32> {
    let request = next_request();
    syscall::evt_chan_emit(channel, &[CMD_CLIPBOARD_SEQUENCE, tid, request, 0, 0]);
    let start = syscall::uptime_ms();
    let mut reply = [0; 5];
    while within(start, 250) {
        while poll_response(sub, &mut reply) {
            if reply[0] == RESP_CLIPBOARD_SEQUENCE && reply[2] == request && reply[4] == tid {
                TAGGED.store(reply[3] & TAGGED_READS != 0, Relaxed);
                return Some(reply[1]);
            }
        }
        pause(sub);
    }
    None
}

pub(super) extern "C" fn export_clipboard_sequence(channel: u32, sub: u32) -> u32 {
    sequence(channel, sub, syscall::get_tid()).unwrap_or(0)
}

pub(super) fn clipboard_fetch(
    channel: u32,
    sub: u32,
    out: *mut u8,
    capacity: u32,
    out_format: *mut u32,
    want: u32,
) -> u32 {
    if out.is_null() || capacity == 0 {
        return 0;
    }
    let tid = syscall::get_tid();
    // Discover support once. On older desktops a matching sequence reply
    // before each read drains late untagged replies in FIFO order.
    if !TAGGED.load(Relaxed) && sequence(channel, sub, tid).is_none() {
        return 0;
    }
    let (request, expected, key) = if TAGGED.load(Relaxed) {
        let request = next_request();
        (request, RESP_CLIPBOARD_TAGGED, request)
    } else {
        (0, RESP_CLIPBOARD_DATA, tid)
    };
    syscall::evt_chan_emit(channel, &[CMD_GET_CLIPBOARD, request, capacity, tid, want]);

    let start = syscall::uptime_ms();
    let mut reply = [0; 5];
    while within(start, if want == 0 { 250 } else { 1000 }) {
        while poll_response(sub, &mut reply) {
            let [kind, id, len, format, token] = reply;
            if kind != expected
                || token != key
                || (format == CLIP_FORMAT_HTML) != (want == CLIP_FORMAT_HTML)
            {
                continue;
            }
            let bytes = len.min(capacity);
            if bytes != 0 {
                // HTML reports the full length even for a prefix request.
                if id == 0 || bytes > syscall::shm_size(id) {
                    continue;
                }
                let addr = syscall::shm_map(id);
                if addr == 0 {
                    continue;
                }
                // The caller supplies capacity bytes and the region covers bytes.
                unsafe { core::ptr::copy_nonoverlapping(addr as *const u8, out, bytes as usize) };
                syscall::shm_unmap(id);
            }
            if !out_format.is_null() {
                unsafe { *out_format = format };
            }
            return len;
        }
        pause(sub);
    }
    0
}
