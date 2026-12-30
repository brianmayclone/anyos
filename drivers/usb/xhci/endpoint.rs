// SPDX-License-Identifier: MIT
//! Recover a single transfer ring without disabling the whole device.
use super::iso::STOP_ENDPOINT;
use super::*;

/// A halt can race with a stop. If both commands are refused the endpoint
/// may already be stopped. Only Set TR Dequeue Pointer confirms the new head.
fn skip(id: u8, how: u32, dequeue: u64, mut send: impl FnMut(u32, u64) -> ResultHC<u8>) -> ResultHC<()> {
    let mut command = |kind, param| {
        if send(kind, param)? != id {
            return Err("xHCI: endpoint reply for another slot");
        }
        Ok(())
    };
    if let Err(error) = command(how, 0) {
        if error != COMMAND_REFUSED {
            return Err(error);
        }
        let other = if how == STOP_ENDPOINT { TRB_RESET_ENDPOINT } else { STOP_ENDPOINT };
        if let Err(error) = command(other, 0) {
            if error != COMMAND_REFUSED {
                return Err(error);
            }
        }
    }
    command(TRB_SET_DEQUEUE, dequeue)
}

impl XhciController {
    pub(super) fn skip(&mut self, idx: usize, dci: usize, how: u32) -> ResultHC<()> {
        let id = self.slots[idx].id;
        let ring = self.slots[idx].endpoints[dci].as_ref().ok_or("xHCI: no endpoint")?;
        let dequeue = ring.next_ptr() | ring.cycle as u64;
        skip(id, how, dequeue, |kind, param| self.endpoint_command(kind, id, dci, param))
    }
}

impl talk::Device {
    /// Keep ownership across both commands, but sleep without the controller
    /// lock. A successor that inherits the ring repeats the sequence.
    pub(super) fn cancel_bulk(self, dci: usize) -> ResultHC<Option<usize>> {
        let owner = crate::task::scheduler::current_tid();
        let (id, dequeue) = self.with(|ctrl, idx| {
            let slot = &mut ctrl.slots[idx];
            let ring = slot.endpoints[dci].as_mut().ok_or(GONE)?;
            if ring.stream_contexts.is_some() || ring.receiver != owner || ring.receive == Receive::Idle {
                return Err("xHCI: cannot skip bulk request");
            }
            ring.cancelling = true;
            Ok((slot.id, ring.next_ptr() | ring.cycle as u64))
        })?;
        let owns = |ring: &Ring| ring.cancelling && ring.receiver == owner;
        skip(id, STOP_ENDPOINT, dequeue, |kind, param| {
            let ticket = self.with(|ctrl, idx| {
                if !ctrl.slots[idx].endpoints[dci].as_ref().is_some_and(owns) {
                    return Err(GONE);
                }
                let word = u32::from(id) << 24 | (dci as u32) << 16 | kind << 10;
                ctrl.send(word, param, owner)
            })?;
            self.host.wait_command(ticket, kind, u32::from(id))
        })?;
        self.with(|ctrl, idx| {
            let ring = ctrl.slots[idx].endpoints[dci].as_mut().filter(|r| owns(r)).ok_or(GONE)?;
            ring.cancelling = false;
            // A transfer completion may have won the race with Stop Endpoint.
            Ok(match core::mem::take(&mut ring.receive) {
                Receive::Ready(bytes) => Some(bytes),
                _ => None,
            })
        })
    }
}
