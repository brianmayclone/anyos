// SPDX-License-Identifier: MIT
//! Transfers for a device that a virtual machine has, see `usb/guest.rs`.
//!
//! Every endpoint has memory of its own here, so that the controller never
//! reaches the memory of a program. Nothing waits: a transfer is started, and
//! somebody asks later how it went.
use super::*;
use alloc::boxed::Box;

const PAGES: usize = 16;
/// Longest transfer
pub(in crate::drivers::usb) const MOST: usize = PAGES * 4096;

const STOP_ENDPOINT: u32 = 15;

/// One attachment of one device. Nothing of it is valid for a later one.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::drivers::usb) struct Handle {
    pub addr: u8,
    attachment: u64,
}

impl Handle {
    pub fn number(&self) -> u64 {
        self.attachment
    }
}

#[cfg(feature = "kunit")]
pub(in crate::drivers::usb) fn test_handle() -> Handle {
    Handle { addr: 9, attachment: 1 }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::drivers::usb) enum Progress {
    Nothing,
    Waiting,
    Done(usize),
    /// The device refuses the request.
    Refused,
    Failed,
}

pub(super) struct Flow {
    pages: Vec<Page>,
    /// Address and length of each part
    parts: Vec<(u64, usize)>,
    /// Bytes that arrived, once it is known that there are fewer
    short: Option<usize>,
    control: bool,
    state: Progress,
}

impl Flow {
    fn new() -> ResultHC<Box<Self>> {
        let mut pages = Vec::with_capacity(PAGES);
        for _ in 0..PAGES {
            pages.push(Page::new()?);
        }
        Ok(Box::new(Self { pages, parts: Vec::new(), short: None, control: false, state: Progress::Nothing }))
    }

    pub(super) fn complete(&mut self, trb: u64, status: u32) {
        if self.state != Progress::Waiting {
            return;
        }
        let Some(at) = self.parts.iter().position(|p| p.0 == trb) else { return };
        let last = at + 1 == self.parts.len();
        let before: usize = self.parts[..at].iter().map(|p| p.1).sum();
        let left = (status & 0xff_ffff) as usize;
        let Some(here) = self.parts[at].1.checked_sub(left) else {
            self.state = Progress::Failed;
            return;
        };
        self.state = match (status >> 24) as u8 {
            CC_SUCCESS if last => Progress::Done(self.short.unwrap_or(before + here)),
            CC_SUCCESS => return,
            CC_SHORT_PACKET => {
                self.short.get_or_insert(before + here);
                // The status of a control transfer still follows.
                if self.control && !last {
                    return;
                }
                Progress::Done(self.short.unwrap_or(0))
            }
            CC_STALL => Progress::Refused,
            _ => Progress::Failed,
        };
    }
}

fn with<R>(h: Handle, f: impl FnOnce(&mut XhciController, usize) -> ResultHC<R>) -> ResultHC<R> {
    let mut guard = XHCI_CTRL.lock();
    let ctrl = guard.owner_mut(h.addr).ok_or("xHCI: device disconnected")?;
    if ctrl.halted {
        return Err("xHCI: halted");
    }
    let idx = ctrl.slot(h.addr)?;
    if ctrl.slots[idx].attachment != h.attachment {
        return Err("xHCI: attachment changed");
    }
    f(ctrl, idx)
}

fn number(endpoint: u8) -> ResultHC<usize> {
    if endpoint == 0 { Ok(1) } else { endpoint_dci(endpoint) }
}

pub(in crate::drivers::usb) fn handle(addr: u8) -> Option<Handle> {
    let guard = XHCI_CTRL.lock();
    let ctrl = guard.owner(addr).filter(|c| !c.halted)?;
    Some(Handle { addr, attachment: ctrl.slots[ctrl.slot(addr).ok()?].attachment })
}

/// Start a transfer. `data` goes to the device, `room` is for what it sends.
/// `setup` belongs to endpoint 0 and only to it. `packet` is the most that the
/// endpoint moves at once.
pub(in crate::drivers::usb) fn start(
    h: Handle, endpoint: u8, packet: usize, setup: Option<[u8; 8]>, data: &[u8], room: usize,
) -> ResultHC<()> {
    let input = setup.map_or(endpoint & 0x80 != 0, |s| s[0] & 0x80 != 0);
    let bytes = if input { room } else { data.len() };
    if bytes > MOST || packet == 0 || setup.is_some() != (endpoint == 0) || input && !data.is_empty() {
        return Err("xHCI: invalid transfer");
    }
    if setup.is_some_and(|s| u16::from_le_bytes([s[6], s[7]]) as usize != bytes) {
        return Err("xHCI: control length mismatch");
    }
    let dci = number(endpoint)?;
    let known = with(h, |ctrl, idx| {
        Ok(ctrl.slots[idx].endpoints[dci].as_ref().is_some_and(|r| r.lent.is_some()))
    })?;
    // Outside of the lock, which keeps interrupts off
    let mut fresh = if known { None } else { Some(Flow::new()?) };
    with(h, |ctrl, idx| {
        let slot = &mut ctrl.slots[idx];
        let id = slot.id;
        let ring = slot.endpoints[dci].as_mut().ok_or("xHCI: no endpoint")?;
        if ring.rx_page.is_some() || ring.stream_contexts.is_some() || ring.receive != Receive::Idle {
            return Err("xHCI: endpoint in use");
        }
        if ring.lent.is_none() {
            ring.lent = fresh.take();
        }
        let flow = ring.lent.as_mut().ok_or("xHCI: no memory")?;
        if flow.state != Progress::Nothing {
            return Err("xHCI: endpoint in use");
        }
        for (page, part) in flow.pages.iter().zip(data.chunks(4096)) {
            // SAFETY: the page belongs to this endpoint, which is idle.
            unsafe { core::ptr::copy_nonoverlapping(part.as_ptr(), page.ptr(), part.len()) };
        }
        let mut td = Vec::with_capacity(PAGES + 2);
        let mut lengths = Vec::with_capacity(PAGES + 2);
        if let Some(setup) = setup {
            let kind = if bytes == 0 { 0 } else if input { 3 } else { 2 };
            td.push(Trb { param: u64::from_le_bytes(setup), status: 8, ctrl: TRB_SETUP_STAGE << 10 | TRB_IDT | kind << 16 });
            lengths.push(0);
        }
        let count = bytes.div_ceil(4096).max(setup.is_none() as usize);
        for n in 0..count {
            let length = (bytes - n * 4096).min(4096);
            let more = n + 1 < count;
            let kind = match setup {
                Some(_) if n == 0 => TRB_DATA_STAGE << 10 | if input { TRB_DIR_IN } else { 0 },
                _ => TRB_NORMAL << 10,
            };
            let rest = if more { (bytes - (n + 1) * 4096).div_ceil(packet).min(31) as u32 } else { 0 };
            td.push(Trb {
                param: flow.pages[n].0,
                status: length as u32 | rest << 17,
                ctrl: kind
                    | if more { TRB_CH } else { 0 }
                    | if input { TRB_ISP } else { 0 }
                    | if !more && setup.is_none() { TRB_IOC } else { 0 },
            });
            lengths.push(length);
        }
        if setup.is_some() {
            let answer = if bytes == 0 || !input { TRB_DIR_IN } else { 0 };
            td.push(Trb { ctrl: TRB_STATUS_STAGE << 10 | TRB_IOC | answer, ..Trb::default() });
            lengths.push(0);
        }
        // The places are known in advance: one after the other, past the link.
        let base = ring.page.0;
        let first = ring.enqueue;
        flow.parts = lengths.iter().enumerate()
            .map(|(n, length)| (base + ((first + n) % (RING_SIZE - 1)) as u64 * 16, *length))
            .collect();
        (flow.short, flow.control, flow.state) = (None, setup.is_some(), Progress::Waiting);
        ring.submit(&td);
        ctrl.doorbell(id, dci as u32);
        Ok(())
    })
}

/// How the transfer went. After an end the endpoint is free for the next one,
/// and what arrived is in `out`.
pub(in crate::drivers::usb) fn progress(h: Handle, endpoint: u8, out: &mut [u8]) -> ResultHC<Progress> {
    let dci = number(endpoint)?;
    with(h, |ctrl, idx| {
        for _ in 0..RING_SIZE {
            if ctrl.next_event().is_none() {
                break;
            }
        }
        let ring = ctrl.slots[idx].endpoints[dci].as_mut().ok_or("xHCI: no endpoint")?;
        let Some(flow) = ring.lent.as_mut() else { return Ok(Progress::Nothing) };
        let state = flow.state;
        match state {
            Progress::Nothing | Progress::Waiting => return Ok(state),
            Progress::Done(bytes) => {
                let given = bytes.min(out.len());
                for (page, part) in flow.pages.iter().zip(out[..given].chunks_mut(4096)) {
                    // SAFETY: the transfer has ended, so nobody writes here.
                    unsafe { core::ptr::copy_nonoverlapping(page.ptr(), part.as_mut_ptr(), part.len()) };
                }
            }
            Progress::Refused | Progress::Failed => {}
        }
        flow.state = Progress::Nothing;
        if matches!(state, Progress::Refused | Progress::Failed) {
            ctrl.skip(idx, dci, TRB_RESET_ENDPOINT)?;
        }
        Ok(state)
    })
}

/// Break the transfer of an endpoint off. What arrived until then is lost.
pub(in crate::drivers::usb) fn cancel(h: Handle, endpoint: u8) -> ResultHC<()> {
    let dci = number(endpoint)?;
    with(h, |ctrl, idx| {
        let ring = ctrl.slots[idx].endpoints[dci].as_mut().ok_or("xHCI: no endpoint")?;
        let waits = ring.lent.as_mut().is_some_and(|f| core::mem::replace(&mut f.state, Progress::Nothing) == Progress::Waiting);
        if waits { ctrl.skip(idx, dci, STOP_ENDPOINT) } else { Ok(()) }
    })
}

/// Give up the endpoints `old` and set up `new`, which then count from the
/// start. All others stay as they are. Leaves out those that need fixed times,
/// as for sound.
pub(in crate::drivers::usb) fn choose(h: Handle, old: &[u8], new: &[UsbEndpoint]) -> ResultHC<()> {
    // Check and get memory before anything changes.
    let mut fresh: Vec<(usize, Ring, &UsbEndpoint)> = Vec::new();
    for ep in new.iter().filter(|e| e.attributes & 3 >= 2) {
        let dci = endpoint_dci(ep.address)?;
        if !(1..=1024).contains(&(ep.max_packet_size & 0x7ff)) || fresh.iter().any(|f| f.0 == dci) {
            return Err("xHCI: invalid endpoint");
        }
        fresh.push((dci, Ring::new()?, ep));
    }
    with(h, |ctrl, idx| {
        let psi = ctrl.slots[idx].psi;
        let mut leaving = 0u32;
        for address in old {
            let dci = endpoint_dci(*address)?;
            if ctrl.slots[idx].endpoints[dci].is_some() {
                leaving |= 1 << dci;
            }
        }
        for (dci, _, ep) in &fresh {
            if leaving & 1 << dci == 0 && ctrl.slots[idx].endpoints[*dci].is_some() {
                return Err("xHCI: endpoint in use");
            }
            if ep.attributes & 3 == 3 && poll::interval(psi >= PSI_HIGH, ep.interval).is_none() {
                return Err("xHCI: invalid interval");
            }
        }
        if leaving == 0 && fresh.is_empty() {
            return Ok(());
        }
        for dci in (2..32).filter(|d| leaving & 1 << d != 0) {
            let ring = ctrl.slots[idx].endpoints[dci].as_ref();
            let runs = ring.is_some_and(|r| {
                r.lent.as_ref().is_some_and(|f| f.state == Progress::Waiting) || r.receive != Receive::Idle
            });
            if runs {
                ctrl.skip(idx, dci, STOP_ENDPOINT)?;
            }
        }
        // The controller uses the old rings until the command is done.
        let mut retired: [Option<Ring>; 32] = core::array::from_fn(|_| None);
        for dci in (2..32).filter(|d| leaving & 1 << d != 0) {
            retired[dci] = ctrl.slots[idx].endpoints[dci].take();
        }
        ctrl.input.clear();
        let mut arriving = 0u32;
        for (dci, ring, ep) in fresh {
            let (kind, mps) = (u32::from(ep.attributes & 3), ep.max_packet_size & 0x7ff);
            ctrl.slots[idx].endpoints[dci] = Some(ring);
            ctrl.endpoint_input(idx, dci, kind | u32::from(ep.address >> 7) * 4, mps);
            if kind == 3 {
                let at = (dci + 1) * ctrl.ctx_size;
                let interval = poll::interval(psi >= PSI_HIGH, ep.interval).unwrap_or(0);
                ctrl.input.put32(at, interval << 16);
                ctrl.input.put32(at + 16, u32::from(mps) * 0x10001);
            }
            arriving |= 1 << dci;
        }
        let highest = (1..32).rev().find(|d| ctrl.slots[idx].endpoints[*d].is_some()).unwrap_or(1);
        ctrl.slot_input(idx, psi, highest, arriving);
        ctrl.input.put32(0, leaving);
        let result = ctrl.command(TRB_CONFIG_ENDPOINT, ctrl.slots[idx].id, ctrl.input.0).map(|_| ());
        if result.is_err() {
            // Nobody knows which rings the controller uses now. It uses none
            // of them once the slot is given up.
            ctrl.disable(idx);
            if ctrl.halted {
                // It did not even do that, so the memory stays taken.
                core::mem::forget(retired);
            }
        }
        result
    })
}

impl XhciController {
    /// Stop an endpoint, or wake it after an error, and go on behind what was
    /// in its ring.
    fn skip(&mut self, idx: usize, dci: usize, how: u32) -> ResultHC<()> {
        let id = self.slots[idx].id;
        if let Err(error) = self.endpoint_command(how, id, dci, 0) {
            // It may have halted in the meantime, or stopped because of an
            // error that needs no reset.
            if error != COMMAND_REFUSED {
                return Err(error);
            }
            let other = if how == STOP_ENDPOINT { TRB_RESET_ENDPOINT } else { STOP_ENDPOINT };
            match self.endpoint_command(other, id, dci, 0) {
                Err(error) if error != COMMAND_REFUSED => return Err(error),
                _ => {}
            }
        }
        let ring = self.slots[idx].endpoints[dci].as_ref().ok_or("xHCI: no endpoint")?;
        let dequeue = ring.next_ptr() | ring.cycle as u64;
        self.endpoint_command(TRB_SET_DEQUEUE, id, dci, dequeue).map(|_| ())
    }
}

#[cfg(feature = "kunit")]
pub(crate) fn test_reports(ctx: &mut crate::kunit::TestContext) {
    let mut flow = Flow { pages: Vec::new(), parts: Vec::new(), short: None, control: false, state: Progress::Nothing };
    let mut run = |control, events: &[(u64, u32, u32)]| {
        flow.parts = alloc::vec![(16, if control { 0 } else { 4096 }), (32, 4096), (48, if control { 0 } else { 100 })];
        (flow.control, flow.short, flow.state) = (control, None, Progress::Waiting);
        for (trb, code, left) in events {
            flow.complete(*trb, code << 24 | left);
        }
        flow.state
    };
    ctx.expect_true(run(false, &[(48, 1, 0)]) == Progress::Done(8292), "case 1");
    ctx.expect_true(run(false, &[(32, 13, 4000), (48, 1, 0)]) == Progress::Done(4192), "case 2");
    ctx.expect_true(run(true, &[(32, 13, 4078)]) == Progress::Waiting, "case 3");
    ctx.expect_true(run(true, &[(32, 13, 4078), (48, 1, 0)]) == Progress::Done(18), "case 4");
    ctx.expect_true(run(true, &[(48, 1, 0)]) == Progress::Done(4096), "case 5");
    ctx.expect_true(run(true, &[(32, 6, 4096)]) == Progress::Refused, "case 6");
    // Reports for other places, and more bytes left than there were
    ctx.expect_true(run(false, &[(64, 1, 0), (0, 6, 0)]) == Progress::Waiting, "case 7");
    ctx.expect_true(run(false, &[(48, 13, 101)]) == Progress::Failed, "case 8");
    ctx.expect_true(run(false, &[(16, 4, 0)]) == Progress::Failed, "case 9");
}
