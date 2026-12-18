//! Bounded POSIX priority queues. An IPC namespace owns the names.
//! Open descriptions retain the queue independently after unlink.
use crate::sync::spinlock::Spinlock;
use alloc::{string::String, sync::Arc, vec::Vec};
use core::sync::atomic::{AtomicU32, Ordering};

pub(crate) const MAX_BYTES: usize = 8192;
pub(crate) const MAX_DEPTH: usize = 10;
const MAX_QUEUES: u32 = 128;
static COUNT: AtomicU32 = AtomicU32::new(0);
static NEXT: AtomicU32 = AtomicU32::new(1);

pub(crate) struct Message {
    pub priority: u32,
    pub data: Vec<u8>,
}

pub(crate) struct Queue {
    pub id: u32,
    pub name: String,
    pub uid: u16,
    pub gid: u16,
    pub mode: u16,
    pub depth: usize,
    pub size: usize,
    messages: Spinlock<Vec<Message>>,
}

impl Drop for Queue {
    fn drop(&mut self) {
        COUNT.fetch_sub(1, Ordering::Relaxed);
    }
}

impl Queue {
    pub fn new(
        name: String,
        uid: u16,
        gid: u16,
        mode: u16,
        depth: usize,
        size: usize,
    ) -> Option<Arc<Self>> {
        if !(1..=MAX_BYTES).contains(&size) || !(1..=MAX_DEPTH).contains(&depth) {
            return None;
        }
        let mut messages = Vec::new();
        messages.try_reserve_exact(depth).ok()?;
        let id = NEXT
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
            .ok()?;
        COUNT
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| {
                (n < MAX_QUEUES).then_some(n + 1)
            })
            .ok()?;
        Some(Arc::new(Self {
            id,
            name,
            uid,
            gid,
            mode,
            depth,
            size,
            messages: Spinlock::new(messages),
        }))
    }

    pub fn permits(&self, uid: u16, gid: u16, mask: u16) -> bool {
        let shift = if self.uid == uid {
            6
        } else if self.gid == gid {
            3
        } else {
            0
        };
        uid == 0 || (self.mode >> shift) & mask == mask
    }

    pub fn usage(&self) -> (usize, usize) {
        let messages = self.messages.lock();
        (messages.len(), messages.iter().map(|m| m.data.len()).sum())
    }

    pub fn send(&self, message: Message) -> Result<(), Message> {
        let mut messages = self.messages.lock();
        if messages.len() == self.depth || message.data.len() > self.size {
            return Err(message);
        }
        // Pop from the end. Newer messages precede older ones of equal priority.
        let at = messages.partition_point(|m| m.priority < message.priority);
        messages.insert(at, message);
        Ok(())
    }

    pub fn receive(&self) -> Option<Message> {
        self.messages.lock().pop()
    }
}
