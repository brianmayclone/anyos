//! Waiting for data of TCP connections. The thread sleeps for at most one
//! tick, as with every other descriptor, but input wakes it at once. Without
//! that, each question to a program on the same computer costs a tick.
use super::*;
use crate::{arch::hal::timer_current_ticks, fs::fd_table::FdKind, net::tcp};

const POLLIN: i16 = 1;
/// More connections than this wait for the tick.
const MOST: usize = 16;

#[derive(Default)]
pub(super) struct DataWait {
    connections: [u32; MOST],
    count: usize,
    raced: bool,
}

impl DataWait {
    /// Start a new list, without forgetting that the last look was in vain.
    pub(super) fn clear(&mut self) {
        self.count = 0;
    }

    /// Also wake for this descriptor, if it is a connection to read from.
    pub(super) fn add(&mut self, kind: FdKind, events: i16) {
        if let FdKind::LinuxSocket { socket_id } = kind {
            if events & POLLIN != 0 {
                self.add_connection(socket::connection(socket_id));
            }
        }
    }

    pub(super) fn add_connection(&mut self, connection: Option<u32>) {
        if let (Some(id), Some(slot)) = (connection, self.connections.get_mut(self.count)) {
            *slot = id;
            self.count += 1;
        }
    }

    /// Call it after a look at the descriptors that found nothing.
    pub(super) fn sleep(&mut self) {
        let ids = &self.connections[..self.count];
        if !ids.is_empty()
            && crate::arch::hal::interrupts_enabled()
            && tcp::wait_readable(ids, timer_current_ticks().wrapping_add(1))
        {
            self.raced = false;
            return;
        }
        // Data came after the look: look again. But only once, since a
        // connection that ended or is gone would keep the processor busy.
        if ids.is_empty() || core::mem::replace(&mut self.raced, true) {
            crate::net::wait_for_poll_progress();
        }
    }
}
