//! Where a network card of the guest is plugged in: the way out through this
//! computer, or a network that only machines on this computer share.
use alloc::{collections::VecDeque, rc::Rc, vec::Vec};
use crate::errors::VmError;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::vm) struct Cable {
    port: Option<Rc<libavm::lan::Port>>,
    last: u32,
}

impl Cable {
    /// 1 leads out, the numbers after it are shared networks.
    pub fn open(mode: u8) -> Result<Self, VmError> {
        let port = match mode {
            0 => return Err(VmError::InvalidArgument("invalid LAN")),
            1 => None,
            _ => Some(Rc::new(libavm::lan::Port::open(mode - 1).ok_or(
                VmError::BackendUnavailable("cannot connect to virtual LAN"),
            )?)),
        };
        Ok(Self { port, last: 0 })
    }

    pub fn mac(&self) -> [u8; 6] {
        self.port.as_ref().map_or(super::GUEST_MAC, |port| port.mac())
    }

    /// Passes on `outgoing` and returns up to `room` received frames.
    pub fn exchange(&mut self, now: u32, outgoing: &mut VecDeque<Vec<u8>>, room: usize) -> Vec<Vec<u8>> {
        let mut received = Vec::new();
        if now == self.last && outgoing.is_empty() && !(self.port.is_none() && super::host::waiting()) {
            return received;
        }
        self.last = now;
        let Some(port) = &self.port else {
            outgoing.retain(|frame| match super::local(frame) {
                Some(reply) => {
                    received.push(reply);
                    false
                }
                None => true,
            });
            let room = room.saturating_sub(received.len());
            super::host::exchange(outgoing, room, |frame| received.push(frame));
            return received;
        };
        for frame in outgoing.drain(..) {
            match super::private(&frame, port.mac()) {
                Some(reply) => received.push(reply),
                None => {
                    port.send(&frame);
                }
            }
        }
        let mut buffer = [0u8; 1518];
        while received.len() < room.min(32) {
            match port.receive(&mut buffer) {
                0 => break,
                n => received.push(buffer[..n].to_vec()),
            }
        }
        received
    }
}
