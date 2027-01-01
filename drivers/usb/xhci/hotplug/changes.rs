// SPDX-License-Identifier: MIT
use crate::drivers::pci::PciDevice;
use crate::sync::spinlock::Spinlock;
use alloc::{collections::VecDeque, sync::Arc};

// The PCI worker holds the affected slot until every function replies.
// Cancellation and claiming a request use the same lock, never held over I/O.
enum State {
    Queued,
    Cancelled,
    Running,
    Done(bool),
}

#[derive(Clone)]
pub(crate) struct Request {
    pub pci: PciDevice,
    pub inserted: bool,
    state: Arc<Spinlock<State>>,
}

impl Request {
    pub fn cancel_insertion(&self) {
        let mut state = self.state.lock();
        if self.inserted && matches!(*state, State::Queued) {
            *state = State::Cancelled;
        }
    }

    pub fn result(&self) -> Option<bool> {
        match *self.state.lock() {
            State::Done(handled) => Some(handled),
            _ => None,
        }
    }
}

pub(super) struct Changes(Spinlock<VecDeque<Request>>);

impl Changes {
    pub const fn new() -> Self {
        Self(Spinlock::new(VecDeque::new()))
    }

    pub fn change(&self, pci: &PciDevice, inserted: bool) -> Option<Request> {
        if (pci.class_code, pci.subclass, pci.prog_if) != (0x0c, 3, 0x30) {
            return None;
        }
        let request = Request {
            pci: pci.clone(),
            inserted,
            state: Arc::new(Spinlock::new(State::Queued)),
        };
        self.0.lock().push_back(request.clone());
        Some(request)
    }

    pub fn service(&self, apply: impl FnOnce(PciDevice, bool) -> bool) {
        let next = self.0.lock().pop_front();
        let Some(Request { pci, inserted, state }) = next else { return };
        {
            let mut status = state.lock();
            if matches!(*status, State::Cancelled) {
                // Acknowledge without probing or requesting a driver package.
                *status = State::Done(true);
                return;
            }
            *status = State::Running;
        }
        let handled = apply(pci, inserted);
        *state.lock() = State::Done(handled);
    }
}
