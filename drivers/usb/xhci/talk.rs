// SPDX-License-Identifier: MIT
//! Commands and questions whose answers are awaited without the lock.
//!
//! A device may need seconds or never answer. All others go on meanwhile. After
//! every wait the device is looked up by its attachment, as it may be gone. The
//! controller may have been started anew, which its generation tells.
use super::question::Question;
use super::*;

/// Linux grants this too, and 4.6.1.2 names it for the end of an abort.
pub(super) const COMMAND_MS: u64 = 5000;
/// For commands under the lock, which nobody else can use meanwhile
pub(super) const LOCKED_MS: u32 = 1000;
/// For one question to a device
const ANSWER_MS: u64 = 1000;

/// A controller as it was when the work began
#[derive(Clone, Copy)]
pub(super) struct Host {
    generation: u64,
}

impl Host {
    pub(super) fn of(registry: &Controllers, index: usize) -> Self {
        Self { generation: registry.hosts[index].generation }
    }

    /// For the thread that looks after all controllers: the same as `attend`,
    /// but a slow answer of the controller keeps nobody else waiting.
    pub(super) fn look(index: usize) {
        let (host, op) = {
            let mut guard = XHCI_CTRL.lock();
            if !guard.hosts.get_mut(index).is_some_and(XhciController::due) {
                return;
            }
            (Self::of(&guard, index), guard.hosts[index].op_base)
        };
        if rd32(op, OP_USBSTS) & (STS_HCH | STS_HSE) != 0 {
            // Again under the lock: it may have been started anew meanwhile.
            let _ = host.with(|ctrl| {
                if rd32(ctrl.op_base, OP_USBSTS) & (STS_HCH | STS_HSE) != 0 {
                    ctrl.switch_off("stopped by itself");
                }
                Ok(())
            });
        }
    }

    pub(super) fn with<R>(self, action: impl FnOnce(&mut XhciController) -> ResultHC<R>) -> ResultHC<R> {
        let mut guard = XHCI_CTRL.lock();
        // PCI removal can move another host into the former vector slot.
        let ctrl = guard.hosts.iter_mut().find(|c| c.generation == self.generation).ok_or(HALTED)?;
        if ctrl.halted {
            return Err(HALTED);
        }
        action(ctrl)
    }

    /// `input` is what the command reads. It stays until the answer.
    pub(super) fn command(self, kind: u32, ctrl: u32, input: Option<Page>) -> ResultHC<u8> {
        let owner = crate::task::scheduler::current_tid();
        let ticket = self.with(|c| c.send(ctrl | kind << 10, input.as_ref().map_or(0, |p| p.0), owner))?;
        self.wait_command(ticket, kind, ctrl >> 24)
    }

    pub(super) fn wait_command(self, ticket: commands::Ticket, kind: u32, slot: u32) -> ResultHC<u8> {
        let mut wait = Wait::new();
        loop {
            let answer = self.with(|c| {
                c.attend()?;
                if c.commands.answered(ticket) {
                    return c.answer(ticket, kind, slot).map(Some);
                }
                if wait.passed(COMMAND_MS) {
                    c.take_back(COMMAND_MS);
                    // An older one may have hung before this one.
                    wait = Wait::new();
                }
                Ok(None)
            });
            match answer {
                Ok(None) => wait.rest(),
                Ok(Some(slot)) => return Ok(slot),
                Err(error) => return Err(error),
            }
        }
    }
}

/// How long something takes. Sleeps where that is possible.
pub(super) struct Wait {
    start: u64,
    pub(super) sleeps: bool,
    rests: core::cell::Cell<u32>,
}

fn now() -> u64 {
    crate::arch::x86::pit::elapsed_100ns() / 10_000
}

impl Wait {
    pub(super) fn new() -> Self {
        // During the start of the system and with interrupts off nobody can sleep.
        let sleeps = crate::task::scheduler::current_tid() != 0 && crate::arch::hal::interrupts_enabled();
        Self { start: now(), sleeps, rests: Default::default() }
    }

    pub(super) fn passed(&self, limit: u64) -> bool {
        // Early in the start the clock may stand still.
        let still = self.rests.get() >= 2_000_000 && now() == self.start;
        still || now().saturating_sub(self.start) >= limit
    }

    /// Controller-owned deadlines are polled instead of calling rest().
    /// Keep the early-boot fallback when the timer is not advancing yet.
    pub(super) fn polled(&self, limit: u64) -> bool {
        self.rests.set(self.rests.get().saturating_add(1));
        self.passed(limit)
    }

    /// Whether the thread that waited for something never comes back for it: a
    /// program can be ended at any time, also while it sleeps here. Not to be
    /// called with a lock. Numbers of threads are used again, so one's own means
    /// an ended thread too. Only an interrupt has the number of a living one,
    /// and it does not sleep.
    pub(super) fn left_by(&self, tid: u32) -> bool {
        use crate::task::scheduler::{current_tid, has_ended};
        self.sleeps && (tid == current_tid() || has_ended(tid))
    }

    pub(super) fn rest(&self) {
        if self.sleeps && self.passed(2) {
            crate::task::scheduler::sleep_until(get_ticks().wrapping_add(1));
        } else {
            self.rests.set(self.rests.get().saturating_add(1));
            (0..100).for_each(|_| core::hint::spin_loop());
        }
    }
}

/// A device by its attachment, which is never used again
#[derive(Clone, Copy)]
pub(super) struct Device {
    pub host: Host,
    pub attachment: u64,
}

impl Device {
    pub(super) fn find(addr: u8) -> ResultHC<Self> {
        let guard = XHCI_CTRL.lock();
        let index = guard.hosts.iter().position(|c| c.slot(addr).is_ok()).ok_or(GONE)?;
        let ctrl = &guard.hosts[index];
        Ok(Self { host: Host::of(&guard, index), attachment: ctrl.slots[ctrl.slot(addr)?].attachment })
    }

    pub(super) fn with<R>(self, action: impl FnOnce(&mut XhciController, usize) -> ResultHC<R>) -> ResultHC<R> {
        self.host.with(|ctrl| {
            let place = ctrl.slots.iter().position(|s| s.attachment == self.attachment && s.addr != 0);
            action(ctrl, place.ok_or(GONE)?)
        })
    }

    /// `data` goes to the device, or the answer has up to `w_length` bytes.
    /// A device that does not answer is given up, as it could still use the
    /// memory of the question.
    pub(super) fn ask(self, setup: &SetupPacket, data: &[u8]) -> ResultHC<Vec<u8>> {
        let mut page = Some(Page::new()?);
        let wait = Wait::new();
        // One question at a time
        while let Some(asker) = self.with(|ctrl, idx| ctrl.begin(idx, setup, data, &mut page))? {
            if wait.left_by(asker) {
                if self.with(|ctrl, idx| Ok(ctrl.inherit(idx, asker)))? {
                    // Its answer is for nobody.
                    let _ = self.answer();
                }
            } else if wait.passed(2 * ANSWER_MS) {
                return Err("xHCI: control endpoint busy");
            } else {
                wait.rest();
            }
        }
        self.answer()
    }

    /// Wait for the end of the question that this thread began or inherited.
    fn answer(self) -> ResultHC<Vec<u8>> {
        let wait = Wait::new();
        loop {
            let end = self.with(|ctrl, idx| {
                ctrl.attend()?;
                ctrl.end(idx)
            });
            match end {
                Ok(None) => {}
                Ok(Some(answer)) => return Ok(answer),
                Err(error) => return Err(error),
            }
            let pulled = self.with(|ctrl, idx| Ok(ctrl.pulled(idx)))?;
            if pulled || wait.passed(ANSWER_MS) {
                self.give_up();
                return Err(if pulled { GONE } else { "xHCI: completion timeout" });
            }
            wait.rest();
        }
    }

    /// Nobody finds the device from now on. Its memory is free once the
    /// controller confirmed that it is done with it.
    pub(super) fn give_up(self) {
        let _ = self.with(|ctrl, idx| ctrl.begin_disable(idx));
        self.wait_disabled();
    }

    /// Another thread can hide the address before DMA has stopped.
    pub(super) fn wait_disabled(self) {
        let wait = Wait::new();
        while let Ok(true) = self.host.with(|ctrl| {
            ctrl.attend()?;
            ctrl.pending_disable(self.attachment)
        }) {
            wait.rest();
        }
    }
}

impl XhciController {
    pub(super) fn command(&mut self, kind: u32, id: u8, param: u64) -> ResultHC<u8> {
        self.endpoint_command(kind, id, 0, param)
    }

    pub(super) fn endpoint_command(&mut self, kind: u32, id: u8, dci: usize, param: u64) -> ResultHC<u8> {
        self.command_trb(kind, (id as u32) << 24 | (dci as u32) << 16 | kind << 10, param)
    }

    fn command_trb(&mut self, kind: u32, ctrl: u32, param: u64) -> ResultHC<u8> {
        let ticket = self.send(ctrl, param, 0)?;
        // Twice, as an older one may hang before this one.
        for _ in 0..3 {
            if self.wait_until(LOCKED_MS, |c| c.halted || c.commands.answered(ticket)) {
                break;
            }
            self.take_back(u64::from(LOCKED_MS));
        }
        if !self.halted && !self.commands.answered(ticket) {
            // It could still read what the caller is about to change.
            self.switch_off("command does not end");
        }
        self.answer(ticket, kind, ctrl >> 24)
    }

    pub(super) fn send(&mut self, ctrl: u32, param: u64, owner: u32) -> ResultHC<commands::Ticket> {
        if self.halted {
            return Err(HALTED);
        }
        let ticket = self.commands.expect(self.cmd.next_ptr(), owner).ok_or("xHCI: too many commands")?;
        self.cmd.submit(&[Trb { param, status: 0, ctrl }]);
        // A ring that is about to stop is started by `tend`.
        if self.abort.is_none() {
            self.doorbell(0, 0);
        }
        Ok(ticket)
    }

    pub(super) fn answer(&mut self, ticket: commands::Ticket, kind: u32, id: u32) -> ResultHC<u8> {
        let answer = self.commands.finish(ticket).filter(|a| a.code != commands::ABORTED);
        let answer = answer.ok_or("xHCI: command timeout")?;
        if answer.code != CC_SUCCESS {
            crate::serial_println!("  xHCI: command {} slot {} completion {}", kind, id, answer.code);
            return Err(COMMAND_REFUSED);
        }
        answer.confirmed_slot((kind != TRB_ENABLE_SLOT).then_some(id as u8), self.enabled_slots)
    }

    /// Handle what the controller reports until `done`. False after `limit`.
    pub(super) fn wait_until(&mut self, limit: u32, done: impl Fn(&Self) -> bool) -> bool {
        let start = get_ticks();
        // As in wait_event, the clock may stand still early in the start.
        for i in 0..32_000_000 {
            self.tend();
            if done(self) {
                return true;
            }
            core::hint::spin_loop();
            if i & 0xff == 0 && get_ticks().wrapping_sub(start) >= limit {
                break;
            }
        }
        done(self)
    }

    /// Whether the register that tells of a stopped controller is due again.
    /// Reading it takes much longer than a look at the reports, above all in a
    /// virtual machine. Once in a millisecond is enough. Early in the start the
    /// clock may stand still.
    fn due(&mut self) -> bool {
        let now = crate::arch::x86::pit::get_ticks64();
        let due = now == 0 || now != core::mem::replace(&mut self.looked, now);
        due && !self.halted
    }

    /// As `tend`, for all who wait without the lock. Nothing else would tell
    /// that the controller stopped, a keyboard would only fall silent.
    pub(super) fn attend(&mut self) -> ResultHC<()> {
        if self.due() && rd32(self.op_base, OP_USBSTS) & (STS_HCH | STS_HSE) != 0 {
            self.switch_off("stopped by itself");
        }
        self.tend();
        if self.halted { Err(HALTED) } else { Ok(()) }
    }

    /// Keep a full command ring recoverable even if every waiter has left.
    pub(super) fn check_abandoned(&mut self) -> ResultHC<()> {
        if self.abort.is_none() && self.commands.abandoned_timeout(now, COMMAND_MS) {
            self.take_back(COMMAND_MS);
        }
        if self.halted { Err(HALTED) } else { Ok(()) }
    }

    /// Hand out what the controller reported, and end an abort.
    pub(super) fn tend(&mut self) {
        // Read before the reports: they arrive before the ring stands still.
        let stands = self.abort.is_some() && rd32(self.op_base, OP_CRCR) & CRCR_RUNNING == 0;
        for _ in 0..RING_SIZE {
            if self.next_event().is_none() {
                break;
            }
        }
        let late = self.abort.as_ref().is_some_and(|(_, wait, limit)| wait.polled(*limit));
        if !stands && !late {
            return;
        }
        let Some(abort) = self.abort.take() else {
            return;
        };
        let victim = abort.0;
        if !stands || !self.commands.stopped(victim, self.cmd.next_ptr()) {
            if !late {
                // Its report may still be on the way.
                self.abort = Some(abort);
                return;
            }
            self.switch_off("command does not end");
        } else if self.commands.waiting() {
            self.doorbell(0, 0);
        }
    }

    /// Begin to take back the command that runs, see `commands`. `tend` ends
    /// it. A controller that does not even do that is started anew. The command
    /// can still end in the last moment, then its answer counts.
    pub(super) fn take_back(&mut self, limit: u64) {
        let Some(victim) = self.commands.running().filter(|_| self.abort.is_none() && !self.halted) else {
            return;
        };
        if rd32(self.op_base, OP_USBSTS) & (STS_HCH | STS_HSE) != 0 {
            self.switch_off("stopped by itself");
            return;
        }
        crate::serial_println!("  xHCI: command at {:#x} does not end, taken back", victim.entry);
        self.commands.stopping();
        self.abort = Some((victim, Wait::new(), limit));
        wr64(self.op_base, OP_CRCR, commands::abort_request(victim.entry));
    }

    /// What was prepared as input of a command, for as long as that needs it
    pub(super) fn take_input(&mut self) -> ResultHC<Page> {
        Ok(core::mem::replace(&mut self.input, Page::new()?))
    }

    /// Whether nothing is left in the port of the controller that leads there
    fn pulled(&self, idx: usize) -> bool {
        rd32(self.op_base, portsc_off(self.slots[idx].path.root)) & PORTSC_CCS == 0
    }

    /// The thread whose question is still open, if there is one. Then nothing
    /// was begun.
    fn begin(&mut self, idx: usize, setup: &SetupPacket, data: &[u8], page: &mut Option<Page>) -> ResultHC<Option<u32>> {
        let bytes = setup.w_length as usize;
        let from_device = setup.bm_request_type & DIR_DEVICE_TO_HOST != 0;
        if bytes > 4096 || (!from_device && data.len() != bytes) || (from_device && !data.is_empty()) {
            return Err("xHCI: unsupported control data stage");
        }
        let slot = &mut self.slots[idx];
        if let Some((_, _, asker)) = &slot.question {
            return Ok(Some(*asker));
        }
        if slot.endpoints[1].as_ref().is_some_and(|ring| ring.lent.is_some()) {
            return Err("xHCI: endpoint in use");
        }
        let own = page.take().ok_or("xHCI: no memory for the question")?;
        unsafe { core::ptr::copy_nonoverlapping(data.as_ptr(), own.ptr(), data.len()) };
        let (td, count) = control_parts(setup, own.0);
        let ring = slot.endpoints[1].as_mut().ok_or("xHCI: no control endpoint")?;
        let mut entries = [0; 3];
        ring.entries(&mut entries[..count]);
        ring.submit(&td[..count]);
        slot.question = Some((Question::new(&entries[..count], bytes), own, crate::task::scheduler::current_tid()));
        let id = slot.id;
        self.doorbell(id, 1);
        Ok(None)
    }

    /// Take over a question of a thread that has ended. False if somebody did.
    fn inherit(&mut self, idx: usize, from: u32) -> bool {
        let Some((_, _, asker)) = self.slots[idx].question.as_mut().filter(|q| q.2 == from) else {
            return false;
        };
        *asker = crate::task::scheduler::current_tid();
        true
    }

    /// After an error of a question the endpoint stands still.
    pub(super) fn clear_control(&mut self, idx: usize) -> ResultHC<()> {
        match self.slots[idx].question.as_mut().and_then(|(q, ..)| q.clear()) {
            Some(code) => self.control_failed(idx, code).map(|_| ()),
            None => Ok(()),
        }
    }

    /// The answer, if the question has ended
    fn end(&mut self, idx: usize) -> ResultHC<Option<Vec<u8>>> {
        let (question, ..) = self.slots[idx].question.as_ref().ok_or("xHCI: no question")?;
        let Some(end) = question.end() else {
            return Ok(None);
        };
        let cleared = self.clear_control(idx);
        let Some((_, page, _)) = self.slots[idx].question.take() else {
            return Ok(None);
        };
        cleared?;
        match end {
            Ok(bytes) => {
                fence(Ordering::Acquire);
                Ok(Some(unsafe { core::slice::from_raw_parts(page.ptr(), bytes) }.to_vec()))
            }
            Err(code) => Err(reason(code)),
        }
    }
}

/// The parts of a control transfer. The setup is in the ring itself, and only
/// the last part reports its end.
pub(super) fn control_parts(setup: &SetupPacket, data: u64) -> ([Trb; 3], usize) {
    let bytes = u32::from(setup.w_length);
    let input = setup.bm_request_type & DIR_DEVICE_TO_HOST != 0;
    let kind = match (bytes, input) {
        (0, _) => 0,
        (_, true) => 3 << 16,
        (_, false) => 2 << 16,
    };
    let first = Trb {
        param: unsafe { core::ptr::read_unaligned(setup as *const _ as *const u64) },
        status: 8,
        ctrl: TRB_SETUP_STAGE << 10 | TRB_IDT | kind,
    };
    let middle = Trb {
        param: data,
        status: bytes,
        ctrl: TRB_DATA_STAGE << 10 | if input { TRB_DIR_IN | TRB_ISP } else { 0 },
    };
    let last = Trb {
        ctrl: TRB_STATUS_STAGE << 10 | TRB_IOC | if bytes == 0 || !input { TRB_DIR_IN } else { 0 },
        ..Trb::default()
    };
    if bytes == 0 { ([first, last, last], 2) } else { ([first, middle, last], 3) }
}
