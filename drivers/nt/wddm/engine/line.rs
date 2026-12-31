// SPDX-License-Identifier: MIT
//! The paging queue of a card.
use super::{
    super::{
        abi_full::Place as Function,
        memory::abi::Paging,
        schedule::{self, abi::*},
        work::{self, Buffer},
    },
    Ground, Pages,
};
use alloc::vec::Vec;

/// The one queue for paging. It waits for every buffer, so one is enough.
pub(super) struct Line<P> {
    pub(super) pages: P,
    pub(super) bytes: u32,
    pub(super) private: Vec<u64>,
    pub(super) private_bytes: u32,
    /// Where the card sees it, once the tables for that are there
    pub(super) address: u64,
    pub(super) node: u32,
    pub(super) context: u64,
    /// The last number that the driver got, for paging and programs alike
    pub(super) number: u32,
    /// Reports that came while it waited
    pub(super) late: Vec<Notice>,
}

impl<P> Line<P> {
    pub(super) fn number(&mut self) -> u32 {
        self.number = self.number.checked_add(1).unwrap_or(1);
        self.number
    }
}

pub(super) struct Paper<'a, G: Ground> {
    pub(super) ground: &'a G,
    pub(super) adapter: u64,
    pub(super) line: &'a mut Line<G::Pages>,
}

/// A card reports the last number that it has finished, and may leave some out.
pub(super) fn reached(reported: u32, number: u32) -> bool {
    reported.wrapping_sub(number) < 1 << 31
}

impl<G: Ground> work::Queue for Paper<'_, G> {
    fn build(&mut self, paging: &mut Paging) -> u32 {
        self.ground.call(Function::BuildPagingBuffer, self.adapter, paging as *mut Paging as u64)
    }
    fn buffer(&mut self) -> Option<Buffer> {
        let line = &mut *self.line;
        // What the driver noted for earlier work means nothing for the next one.
        line.private.fill(0);
        Some(Buffer {
            memory: line.pages.address(),
            bytes: line.bytes,
            address: line.address,
            private: list_mut(&mut line.private),
            private_bytes: line.private_bytes,
        })
    }
    fn submit(&mut self, buffer: Buffer, bytes: u32, _private_bytes: u32) -> core::result::Result<(), work::Error> {
        let number = self.line.number();
        // The context of the system uses addresses of the card like all others, and work
        // for such a context comes to the driver in this way only.
        let submit = SubmitVirtual {
            context: self.line.context,
            address: buffer.address,
            bytes,
            private: buffer.private,
            private_bytes: buffer.private_bytes,
            number,
            flags: SUBMIT_PAGING,
            node: self.line.node,
            ..Default::default()
        };
        match self.ground.call(Function::SubmitCommandVirtual, self.adapter, &submit as *const SubmitVirtual as u64) {
            0 => {}
            status => return Err(work::Error::Failed(status)),
        }
        let start = self.ground.now();
        loop {
            while let Some(notice) = self.ground.notice() {
                // Programs may wait for the same report.
                self.line.late.push(notice);
                match notice {
                    Notice::Done { number: n, node, .. } if node == self.line.node && reached(n, number) => return Ok(()),
                    Notice::Failed { number: n, status, .. } if n == number => return Err(work::Error::Failed(status)),
                    // A driver that does not know the work gives the number 0.
                    Notice::PageFault { number: n, node, .. } if n == number || (n == 0 && node == self.line.node) => {
                        return Err(work::Error::Broken)
                    }
                    _ => {}
                }
            }
            if self.ground.now().saturating_sub(start) >= 2 * schedule::PATIENCE_MS {
                return Err(work::Error::Broken);
            }
            self.ground.rest();
        }
    }
    fn give_back(&mut self, _: Buffer) {}
    fn idle(&mut self) -> core::result::Result<(), work::Error> {
        Ok(())
    }
}
