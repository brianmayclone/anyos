// SPDX-License-Identifier: MIT
//! Nonblocking, one-shot version query. Controller-owned buffers stay
//! pinned until their transfer retires or Disable Slot releases the ring.
use super::*;
use crate::drivers::usb::synaptics::{firmware, Firmware, Phase, Query, REPLY_LEN, VERSION};

pub(in crate::drivers::usb) fn attachment(addr: u8) -> Option<u64> {
    let guard = XHCI_CTRL.lock();
    let ctrl = guard.owner(addr)?;
    let slot = &ctrl.slots[ctrl.slot(addr).ok()?];
    if ctrl.halted || [2, 3].iter().any(|&i| slot.endpoints[i].is_none()) {
        return None;
    }
    Some(slot.attachment)
}

fn submit(ctrl: &mut XhciController, idx: usize, input: bool) -> Result<(), ()> {
    // DCI 2 = EP1 OUT, DCI 3 = EP1 IN. No other endpoints are permitted.
    let dci = if input { 3 } else { 2 };
    let slot = &mut ctrl.slots[idx];
    let id = slot.id;
    let ring = slot.endpoints[dci].as_mut().ok_or(())?;
    if ring.rx_page.is_some()
        || ring.playback.is_some()
        || ring.capture.is_some()
        || ring.stream_contexts.is_some()
        || ring.receive != Receive::Idle
    {
        return Err(());
    }
    let page = Page::new().map_err(|_| ())?;
    let bytes = if input { REPLY_LEN } else { 1 };
    if !input {
        unsafe { page.ptr().write_volatile(VERSION) }
    }
    let param = page.0;
    ring.rx_page = Some(page);
    let trb = ring.submit(&[Trb {
        param,
        status: bytes as u32,
        ctrl: (TRB_NORMAL << 10) | TRB_IOC | if input { TRB_ISP } else { 0 },
    }]);
    ring.receive = Receive::Waiting { trb, bytes };
    ctrl.doorbell(id, dci as u32);
    Ok(())
}

pub(in crate::drivers::usb) fn advance(addr: u8, q: &mut Query) -> Result<Option<Firmware>, ()> {
    let mut guard = XHCI_CTRL.lock();
    let ctrl = guard.owner_mut(addr).ok_or(())?;
    let idx = ctrl.slot(addr).map_err(|_| ())?;
    if ctrl.halted || ctrl.slots[idx].attachment != q.attachment {
        return Err(());
    }
    let now = get_ticks();
    if q.phase == Phase::Start {
        submit(ctrl, idx, false)?;
        q.enter(Phase::Sending, now);
        return Ok(None);
    }
    // Bound each pass even if unrelated devices constantly generate events.
    for _ in 0..32 {
        if ctrl.next_event().is_none() {
            break;
        }
    }
    let dci = if q.phase == Phase::Sending { 2 } else { 3 };
    let id = ctrl.slots[idx].id;
    let ring = ctrl.slots[idx].endpoints[dci].as_mut().ok_or(())?;
    // A transfer can already be retired when this worker resumes after its
    // deadline. Reclaim it normally, but never start a second transfer or
    // publish a stale version reply. Only stop endpoints still in flight.
    let expired = q.expired(now);
    let count = match ring.receive {
        Receive::Ready(n) => n,
        Receive::Waiting { .. } => {
            if !expired {
                return Ok(None);
            }
            // No retries or DMA reuse. Retire this endpoint only. If the
            // stop itself times out, hardware still owns the pinned buffer.
            ring.receive = Receive::Failed;
            const STOP_ENDPOINT: u32 = 15;
            let _ = ctrl.endpoint_command(STOP_ENDPOINT, id, dci, 0);
            return Err(());
        }
        _ => return Err(()),
    };
    fence(Ordering::Acquire);
    let page = ring.rx_page.take().ok_or(())?;
    ring.receive = Receive::Idle;
    if q.phase == Phase::Sending {
        if expired || count != 1 {
            return Err(());
        }
        submit(ctrl, idx, true)?;
        q.enter(Phase::Receiving, now);
        return Ok(None);
    }
    // Only the version fields survive this completion. Scrub the entire
    // raw response, including the device serial, before freeing its page.
    let result = if !expired && count <= REPLY_LEN {
        let reply = unsafe { core::slice::from_raw_parts(page.ptr(), count) };
        firmware(reply)
    } else {
        None
    };
    for i in 0..REPLY_LEN {
        unsafe { page.ptr().add(i).write_volatile(0) }
    }
    result.map(Some).ok_or(())
}
