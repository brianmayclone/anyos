// SPDX-License-Identifier: MIT
//! Addresses without memory, and changes of addresses in line with work. Everything that
//! a program names here has to be its own, and on the same card.
use super::super::objects::How;
use super::{context, on, scheduler, Kind, Program, Result, View, BUSY, GONE, INVALID_PARAMETER, STATE};
use super::super::{change::Change, ranges::{Ranges, Turn}};
use alloc::vec::Vec;

impl Ranges for Program<'_> {
    fn set_aside(&self, queue: u32, v: View, zero: bool) -> Result<u64> {
        let (luid, program) = self.space(queue)?;
        on(luid, move |e| e.set_aside(program, v.bytes, (v.at, v.low, v.high), zero, v.protection))
    }
    fn change(&self, device: u32, context: u32, turn: Turn, mut list: Vec<Change>) -> Result<()> {
        let (luid, program) = self.device(device)?;
        let (other, _, id) = self.context(context)?;
        let fence = {
            let state = STATE.lock();
            if other != luid || !self.seen_in(&state, turn.fence)? {
                return Err(INVALID_PARAMETER);
            }
            for change in &mut list {
                if let Change::Map { allocation, .. } = change {
                    *allocation = state.allocation(self.owner, luid, *allocation)?;
                }
            }
            state.fence(self.owner, luid, turn.fence)?
        };
        loop {
            let list = list.clone();
            match on(luid, move |e| e.change(program, id, (fence, turn.value, turn.wait), list)) {
                // Too many stand in line. The thread waits, as in Windows.
                Err(BUSY) if !scheduler::user_retirement_requested() => context::pause(1),
                Err(BUSY) => return Err(GONE),
                done => return done,
            }
        }
    }
    fn meet(&self, contexts: &[u32], list: &[(u32, u64)], how: How) -> Result<()> {
        let (luid, program, contexts) = self.contexts(contexts)?;
        let items: Vec<_> = {
            let state = STATE.lock();
            list.iter().map(|(number, value)| self.item(&state, luid, *number, Some(*value), Some(how))).collect::<Result<_>>()?
        };
        on(luid, move |e| e.meet(program, &contexts, &items))
    }
    fn seen(&self, fence: u32) -> Result<bool> {
        self.seen_in(&STATE.lock(), fence)
    }
}
impl Program<'_> {
    fn seen_in(&self, state: &super::State, fence: u32) -> Result<bool> {
        match state.get(self.owner, fence)?.kind {
            Kind::Fence { of_queue: false, .. } => Ok(true),
            Kind::Object { .. } => Ok(false),
            _ => Err(INVALID_PARAMETER),
        }
    }
}
