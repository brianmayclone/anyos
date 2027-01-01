//! Each reader maps its reply after receiving the event. A later request
//! from another thread must neither replace that region nor overwrite it.
use super::Desktop;
use crate::ipc_protocol as proto;
use alloc::vec::Vec;
use anyos_std::{ipc, sys};

const MAX_READERS: usize = 128;
const MAX_BYTES: usize = 64 * 1024 * 1024;
// The longest client timeout is one second. Allow for scheduling delays
// while bounding the lifetime of replies that were never collected.
const KEEP_MS: u32 = 10_000;

struct Reply {
    tid: u32,
    id: u32,
    size: usize,
    created: u32,
}

impl Drop for Reply {
    fn drop(&mut self) {
        ipc::shm_destroy(self.id);
    }
}

#[derive(Default)]
pub(crate) struct Replies(Vec<Reply>);

impl Replies {
    pub(crate) fn remove(&mut self, tid: u32) {
        self.0.retain(|reply| reply.tid != tid);
    }

    pub(crate) fn expire(&mut self) {
        let now = sys::uptime_ms();
        self.0
            .retain(|reply| now.wrapping_sub(reply.created) < KEEP_MS);
    }

    fn send(&mut self, tid: u32, data: &[u8]) -> u32 {
        // Clients issue one synchronous request at a time per TID.
        self.remove(tid);
        if tid == 0 || data.is_empty() {
            return 0;
        }
        self.expire();
        let size = data.len().next_multiple_of(4096);
        if self.0.len() >= MAX_READERS
            || self.0.iter().map(|reply| reply.size).sum::<usize>() + size > MAX_BYTES
        {
            return 0;
        }
        let id = ipc::shm_create(size as u32);
        if id == 0 {
            return 0;
        }
        let reply = Reply {
            tid,
            id,
            size,
            created: sys::uptime_ms(),
        };
        let addr = ipc::shm_map(id);
        if addr == 0 {
            return 0;
        }
        // The newly allocated region covers the requested prefix.
        unsafe { core::ptr::copy_nonoverlapping(data.as_ptr(), addr as *mut u8, data.len()) };
        ipc::shm_unmap(id);
        self.0.push(reply);
        id
    }
}

impl Desktop {
    pub(super) fn clipboard_reply(
        &mut self,
        tid: u32,
        capacity: u32,
        want: u32,
        request: u32,
    ) -> [u32; 5] {
        let html = want == proto::CLIPBOARD_FORMAT_HTML;
        let (source, format) = if html {
            (&self.clipboard_html, proto::CLIPBOARD_FORMAT_HTML)
        } else {
            (&self.clipboard_data, self.clipboard_format)
        };
        let limit = if capacity == 0 {
            65536
        } else {
            capacity as usize
        };
        let bytes = &source[..source.len().min(limit)];
        let id = self.clipboard_replies.send(tid, bytes);
        // HTML callers query the full length before allocating their buffer.
        let reported = if id == 0 {
            0
        } else if html {
            source.len()
        } else {
            bytes.len()
        };
        if request == 0 {
            [proto::RESP_CLIPBOARD_DATA, id, reported as u32, format, tid]
        } else {
            [
                proto::RESP_CLIPBOARD_TAGGED,
                id,
                reported as u32,
                format,
                request,
            ]
        }
    }
}
