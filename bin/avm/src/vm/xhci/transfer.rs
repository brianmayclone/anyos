//! Transfers between the memory of the guest and a device, chapter 4.11.
use super::{
    device::{Answer, Ask},
    events::Event,
    ring::{self, Ring, Trb, CHAIN, DATA, EVENT_DATA, IMMEDIATE, NORMAL, QUIET, REPORT, SETUP, SHORT, STATUS},
    slot::{address, State, FAILED, LESS, REFUSED, SUCCESS, WRONG},
    Controller,
};
use alloc::vec::Vec;

/// Longest transfer, more than any driver asks for at once
const MOST: usize = 4 << 20;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Work {
    pub id: u64,
    pub trbs: Vec<Trb>,
    /// Where the ring goes on afterwards
    after: Ring,
    /// Arrived while the endpoint stood still
    pub answer: Option<Answer>,
}

fn place(ram_len: usize, trb: &Trb, length: usize) -> Option<core::ops::Range<usize>> {
    let start = usize::try_from(trb.parameter).ok()?;
    let end = start.checked_add(length)?;
    (end <= ram_len).then_some(start..end)
}

/// Collect what the guest sends. None if it points outside of its memory.
fn gather(trbs: &[Trb], ram: &[u8]) -> Option<Vec<u8>> {
    let mut data = Vec::with_capacity(total(trbs)?);
    for trb in trbs {
        let length = trb.length();
        if length == 0 {
            continue;
        }
        if trb.has(IMMEDIATE) {
            data.extend_from_slice(trb.parameter.to_le_bytes().get(..length)?);
        } else {
            data.extend_from_slice(&ram[place(ram.len(), trb, length)?]);
        }
    }
    Some(data)
}

fn scatter(trbs: &[Trb], ram: &mut [u8], mut data: &[u8]) -> Option<()> {
    for trb in trbs {
        let (part, rest) = data.split_at(trb.length().min(data.len()));
        if !part.is_empty() {
            let range = place(ram.len(), trb, part.len())?;
            ram[range].copy_from_slice(part);
        }
        data = rest;
    }
    Some(())
}

fn total(trbs: &[Trb]) -> Option<usize> {
    let sum = trbs.iter().map(Trb::length).sum();
    (sum <= MOST).then_some(sum)
}

/// What a control transfer asks of the device. The direction is in its first byte.
fn control(trbs: &[Trb], ram: &[u8]) -> Option<Ask> {
    let setup = trbs[0].parameter.to_le_bytes();
    let length = u16::from_le_bytes([setup[6], setup[7]]) as usize;
    let input = setup[0] & 0x80 != 0;
    let fits = trbs[0].kind() == SETUP
        && total(trbs)? == length
        // Bit 16 of the data says the direction once more.
        && trbs.iter().all(|t| t.kind() != DATA || t.has(1 << 16) == input);
    let data = if input { Vec::new() } else { gather(&trbs[1..], ram)? };
    fits.then_some(Ask::Control { setup, data })
}

impl Controller {
    /// Give the next transfer of an endpoint to the device.
    pub(super) fn start(&mut self, slot: usize, number: usize, ram: &mut [u8]) {
        let port = self.slots[slot].port;
        let next = self.next_id;
        let Some(endpoint) = &mut self.slots[slot].endpoints[number] else { return };
        if endpoint.state != State::Running || !endpoint.rung {
            return;
        }
        endpoint.resumed = false;
        let mut after = endpoint.ring;
        let trbs = ring::transfer(&mut after, ram, number == 1);
        if let Some(work) = &mut endpoint.work {
            // The device still works on this, unless the
            // guest has something else in mind now.
            let same = matches!(&trbs, Ok(Some(trbs)) if *trbs == work.trbs);
            let answer = work.answer.take();
            if same {
                if let Some(answer) = answer {
                    self.finish(slot, number, answer, ram);
                }
                return;
            }
            let id = work.id;
            endpoint.work = None;
            if answer.is_none() {
                self.ask(port, Ask::Cancel(id));
            }
        }
        let Some(endpoint) = &mut self.slots[slot].endpoints[number] else { return };
        let trbs = match trbs {
            Ok(Some(trbs)) => trbs,
            Ok(None) => {
                endpoint.rung = false;
                return;
            }
            Err(ring::Broken) => {
                endpoint.state = State::Error;
                let here = Trb { at: endpoint.ring.at, ..Trb::default() };
                self.report(slot, number, &here, 0, WRONG);
                self.show(slot, number, ram);
                return;
            }
        };
        let endpoint_address = address(number);
        let ask = if trbs.iter().all(|t| matches!(t.kind(), ring::NOTHING | EVENT_DATA)) {
            None
        } else if number == 1 {
            Some(control(&trbs, ram))
        } else if number & 1 != 0 {
            Some(total(&trbs).map(|length| Ask::Receive { endpoint: endpoint_address, length }))
        } else {
            Some(gather(&trbs, ram).map(|data| Ask::Send { endpoint: endpoint_address, data }))
        };
        endpoint.work = Some(Work { id: next, trbs, after, answer: None });
        self.next_id += 1;
        match ask {
            None => self.finish(slot, number, Answer::Sent(0), ram),
            Some(Some(ask)) if self.ports[port - 1].usable() => self.ask_as(port, next, ask),
            Some(Some(_)) => self.finish(slot, number, Answer::Failed, ram),
            Some(None) => self.end(slot, number, Vec::new(), 0, WRONG, ram),
        }
    }

    /// The device answered the request `id`.
    pub(in crate::vm) fn answer(&mut self, id: u64, answer: Answer, ram: &mut [u8]) {
        for slot in 0..self.slots.len() {
            for number in 1..32 {
                let Some(endpoint) = &mut self.slots[slot].endpoints[number] else { continue };
                let Some(work) = endpoint.work.as_mut().filter(|w| w.id == id) else { continue };
                if endpoint.state == State::Running {
                    self.finish(slot, number, answer, ram);
                } else {
                    work.answer = Some(answer);
                }
                return;
            }
        }
    }

    fn finish(&mut self, slot: usize, number: usize, answer: Answer, ram: &mut [u8]) {
        match answer {
            Answer::Sent(bytes) => self.end(slot, number, Vec::new(), bytes, SUCCESS, ram),
            Answer::Received(data) => {
                let bytes = data.len();
                self.end(slot, number, data, bytes, SUCCESS, ram)
            }
            Answer::Refused => self.end(slot, number, Vec::new(), 0, REFUSED, ram),
            Answer::Failed => self.end(slot, number, Vec::new(), 0, FAILED, ram),
        }
    }

    /// Report the transfer as the guest wants it and go on.
    fn end(&mut self, slot: usize, number: usize, data: Vec<u8>, bytes: usize, code: u8, ram: &mut [u8]) {
        let Some(endpoint) = &mut self.slots[slot].endpoints[number] else { return };
        let Some(work) = endpoint.work.take() else { return };
        let code = if scatter(&work.trbs, ram, &data).is_none() { WRONG } else { code };
        let failed = code != SUCCESS;
        if failed {
            endpoint.state = if code == WRONG { State::Error } else { State::Halted };
        } else {
            endpoint.ring = work.after;
        }
        let mut sum = endpoint.sum;
        let mut left = bytes;
        // The part with the data and the status each report once at most.
        let (mut less, mut reported) = (false, false);
        let mut reports = Vec::new();
        for (index, trb) in work.trbs.iter().enumerate() {
            if trb.kind() == STATUS {
                (less, reported) = (false, false);
            }
            let moved = trb.length().min(left);
            left -= moved;
            sum += moved as u32;
            less |= moved < trb.length();
            // The error is where the device stopped, or at the very end.
            let here = failed && (matches!(trb.kind(), NORMAL | DATA | STATUS) && left == 0 || index + 1 == work.trbs.len());
            let wanted = trb.has(REPORT) || less && trb.has(SHORT) && trb.kind() != EVENT_DATA;
            if trb.kind() == EVENT_DATA {
                if trb.has(REPORT) || here {
                    let code = if failed { code } else if less { LESS } else { SUCCESS };
                    reports.push((*trb, sum & 0xff_ffff, code));
                }
                sum = 0;
            } else if here || wanted && !reported {
                let code = if failed { code } else if less { LESS } else { SUCCESS };
                reports.push((*trb, (trb.length() - moved) as u32, code));
                reported = true;
            }
            if here {
                break;
            }
            if !trb.has(CHAIN) {
                sum = 0;
            }
        }
        if let Some(endpoint) = &mut self.slots[slot].endpoints[number] {
            endpoint.sum = 0;
        }
        for (trb, length, code) in reports {
            self.report(slot, number, &trb, length, code);
        }
        self.show(slot, number, ram);
    }

    pub(super) fn report(&mut self, slot: usize, number: usize, trb: &Trb, length: u32, code: u8) {
        let sum = trb.kind() == EVENT_DATA;
        self.events.push(Event {
            parameter: if sum { trb.parameter } else { trb.at },
            status: length | (code as u32) << 24,
            control: 32 << 10 | (sum as u32) << 2 | (number as u32) << 16 | (slot as u32 + 1) << 24 | trb.control & QUIET,
        });
    }
}
