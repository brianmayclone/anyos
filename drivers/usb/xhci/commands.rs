// SPDX-License-Identifier: MIT
//! Commands on their way to the controller, and their answers.
//!
//! An answer names the entry of the command ring it belongs to (xHCI 6.4.2.2).
//! It goes to the one that waits for this entry, whoever reads it. An entry is
//! not written again before its answer came or the ring stood still, so that a
//! late answer never counts for another command.
//!
//! A command that does not end blocks all that follow. It is taken back as in
//! 4.6.1.2: abort, wait until the ring stands still, go on with the next one.
//! Address Device can need this when a device keeps the bus busy.

pub(super) const ABORTED: u8 = 25;
/// Names the entry that comes next, which was not carried out.
const RING_STOPPED: u8 = 24;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Answer {
    pub code: u8,
    pub slot: u8,
}

/// MaxSlotsEn is the highest ID the driver lets this controller use.
pub(super) fn slot_limit(reported: u8) -> u8 {
    reported.min(32)
}

impl Answer {
    /// Enable Slot allocates an ID. Every other slot command must confirm
    /// the addressed slot before the caller can use or release its context.
    pub(super) fn confirmed_slot(self, expected: Option<u8>, enabled: u8) -> Result<u8, &'static str> {
        if self.slot == 0 || self.slot > enabled || expected.is_some_and(|id| id != self.slot) {
            // Distinct from a refusal: the controller may own the new ring.
            return Err("xHCI: unexpected command slot");
        }
        Ok(self.slot)
    }
}

/// What somebody waits for. The number tells two uses of an entry apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Ticket {
    pub entry: u64,
    number: u32,
}

#[derive(Clone, Copy)]
struct Open {
    ticket: Ticket,
    owner: u32,
    answer: Option<Answer>,
    /// Nobody waits any more, but the controller may still answer.
    left: bool,
}

/// Commands that may be open at the same time
const ROOM: usize = 8;

#[derive(Default)]
pub(super) struct Commands {
    open: [Option<Open>; ROOM],
    number: u32,
    stopped: Option<u64>,
    abandoned: Option<(Ticket, u64)>,
}

impl Commands {
    /// Ask before the entry is written. None if the controller may still
    /// answer for this entry, or if too many commands are open.
    pub(super) fn expect(&mut self, entry: u64, owner: u32) -> Option<Ticket> {
        if self.open.iter().flatten().any(|o| o.ticket.entry == entry) {
            return None;
        }
        let place = self.open.iter_mut().find(|o| o.is_none())?;
        self.number = self.number.wrapping_add(1);
        let ticket = Ticket { entry, number: self.number };
        *place = Some(Open { ticket, owner, answer: None, left: false });
        Some(ticket)
    }

    /// Copy the waiters before asking the scheduler, which takes its own lock.
    /// Commands issued and collected under the controller lock have no waiter.
    pub(super) fn waiters(&self) -> [Option<(Ticket, u32)>; ROOM] {
        self.open.map(|slot| {
            let open = slot?;
            (open.owner != 0 && !open.left).then_some((open.ticket, open.owner))
        })
    }

    pub(super) fn complete(&mut self, entry: u64, code: u8, slot: u8) {
        if code == RING_STOPPED {
            self.stopped = Some(entry);
            return;
        }
        for place in &mut self.open {
            if let Some(open) = place.as_mut().filter(|o| o.ticket.entry == entry) {
                open.answer.get_or_insert(Answer { code, slot });
                if open.left {
                    *place = None;
                }
                return;
            }
        }
    }

    pub(super) fn answered(&self, ticket: Ticket) -> bool {
        self.open.iter().flatten().any(|o| o.ticket == ticket && o.answer.is_some())
    }

    /// The end of the wait. Without an answer the entry stays taken.
    pub(super) fn finish(&mut self, ticket: Ticket) -> Option<Answer> {
        let place = self.open.iter_mut().find(|o| o.is_some_and(|o| o.ticket == ticket))?;
        let answer = place.as_ref()?.answer;
        match answer {
            Some(_) => *place = None,
            None => place.as_mut()?.left = true,
        }
        answer
    }

    /// The command that the controller works on: the oldest without an answer
    pub(super) fn running(&self) -> Option<Ticket> {
        let open = self.open.iter().flatten().filter(|o| o.answer.is_none());
        open.map(|o| o.ticket).max_by_key(|t| self.number.wrapping_sub(t.number))
    }

    /// The caller normally enforces the deadline. Once it is gone, time
    /// only the command at the head, not commands still waiting behind it.
    pub(super) fn abandoned_timeout(&mut self, clock: impl FnOnce() -> u64, limit: u64) -> bool {
        let head = self.running().filter(|ticket| {
            self.open.iter().flatten().any(|o| o.ticket == *ticket && o.left)
        });
        let Some(ticket) = head else {
            self.abandoned = None;
            return false;
        };
        let now = clock();
        if let Some((old, since)) = self.abandoned {
            if old == ticket {
                return now.saturating_sub(since) >= limit;
            }
        }
        self.abandoned = Some((ticket, now));
        false
    }

    /// Before a stop, as an older report about one says nothing about this one
    pub(super) fn stopping(&mut self) {
        self.stopped = None;
    }

    /// The ring stands still, and all reports were read. `victim` ran before
    /// and has its answer now, others go on after the next doorbell. False if
    /// that is not certain: the controller did not say what became of the
    /// command, or stands elsewhere than at the next one or at `end`.
    ///
    /// The controller keeps its place in the ring. It could not be written to
    /// the register, which only takes multiples of 64 (5.4.5).
    pub(super) fn stopped(&mut self, victim: Ticket, end: u64) -> bool {
        let running = self.running();
        let next = running.map_or(end, |t| t.entry);
        // Its own report is enough. Then the ring can only stand behind it.
        running != Some(victim) && self.stopped.take().is_none_or(|at| at == next)
    }

    /// Commands wait behind the one that was taken back.
    pub(super) fn waiting(&self) -> bool {
        self.running().is_some()
    }
}

/// For the Command Ring Control Register (5.4.5): take back what runs. The
/// address is ignored meanwhile. But it is written in two halves, and if the
/// ring stops between them the upper one counts, so it has to be right.
pub(super) fn abort_request(entry: u64) -> u64 {
    const ABORT: u64 = 1 << 2;
    entry & !63 | ABORT
}
