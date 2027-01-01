// SPDX-License-Identifier: MIT
//! What work waits for without a value in memory: mutexes, semaphores and the older
//! fences. Only the order of the work knows them, the driver does not. And events, which
//! the program itself waits for.
use super::{
    super::{objects::Object, schedule::{self, Item}},
    Bell, Engine, Error, Ground, Result, Sound, INVALID, NO_SPACE,
};
use alloc::{sync::Arc, vec::Vec};

const MOST: usize = 4096;

impl<G: Ground> Engine<G> {
    pub fn add_object(&mut self, program: u32, object: Object) -> Result<u32> {
        self.program(program)?;
        if self.full(program) {
            return Err(NO_SPACE);
        }
        let id = match object {
            Object::Fence { value } => self.add_fence(value)?,
            Object::Mutex { owned } => self.add_gate(u32::from(!owned), 1, true)?,
            Object::Semaphore { most, free } => self.add_gate(free, most, false)?,
        };
        self.unseen.insert(id, program);
        Ok(id)
    }
    fn full(&self, program: u32) -> bool {
        self.unseen.values().filter(|owner| **owner == program).count() >= MOST
    }
    /// An event that contexts can signal as often as they want
    pub fn add_event(&mut self, program: u32, sound: Arc<dyn Sound>) -> Result<u32> {
        self.add_bell(program, sound, Vec::new())
    }
    /// Sets this event once all of these contexts are there.
    pub fn tell(&mut self, program: u32, contexts: &[u32], sound: Arc<dyn Sound>) -> Result<()> {
        let bell = self.add_bell(program, sound, contexts.to_vec())?;
        let item = Item::Ring { bell };
        let done = match *contexts {
            [context] => self.push_all(program, context, &[item]),
            _ => self.meet(program, contexts, &[item]),
        };
        done.inspect_err(|_| self.remove_object(bell))
    }
    fn add_bell(&mut self, program: u32, sound: Arc<dyn Sound>, once: Vec<u32>) -> Result<u32> {
        self.program(program)?;
        if self.full(program) {
            return Err(if once.is_empty() { NO_SPACE } else { Error::Schedule(schedule::Error::Full) });
        }
        let id = self.next;
        self.next = id.checked_add(1).ok_or(NO_SPACE)?;
        self.bells.insert(id, Bell { owner: program, sound, once });
        self.unseen.insert(id, program);
        Ok(id)
    }
    /// Those that contexts have reached
    pub(super) fn ring(&mut self) {
        for id in self.scheduler.rung() {
            let Some(bell) = self.bells.get(&id) else { continue };
            let (sound, once) = (bell.sound.clone(), !bell.once.is_empty());
            #[cfg(not(test))]
            told(id, once);
            sound.ring();
            if once {
                self.remove_object(id);
            }
        }
    }
    /// The work of this program, or of all, is lost. Whoever waits has to wake up and find out.
    pub(super) fn ring_all(&mut self, program: Option<u32>) {
        let own = self.bells.iter().filter(|(_, b)| program.is_none_or(|p| p == b.owner));
        own.clone().for_each(|(_, b)| b.sound.clone().ring());
        let once: Vec<u32> = own.filter(|(_, b)| !b.once.is_empty()).map(|(&id, _)| id).collect();
        once.into_iter().for_each(|id| self.remove_object(id));
    }
    /// The context never gets there, so nothing is signalled, as with a fence.
    pub(super) fn end_bells(&mut self, context: u32) {
        let gone: Vec<u32> = self.bells.iter().filter(|(_, b)| b.once.contains(&context)).map(|(&id, _)| id).collect();
        gone.into_iter().for_each(|id| self.remove_object(id));
    }
    /// Gates and fences share their numbers.
    fn add_gate(&mut self, free: u32, most: u32, mutex: bool) -> Result<u32> {
        let id = self.next;
        self.next = id.checked_add(1).ok_or(NO_SPACE)?;
        self.scheduler.add_gate(id, free, most, mutex)?;
        Ok(id)
    }
    pub fn remove_object(&mut self, id: u32) {
        if self.unseen.remove(&id).is_some() {
            self.scheduler.remove_gate(id);
            self.scheduler.remove_fence(id);
            self.bells.remove(&id);
        }
    }
    /// All of them or none
    pub fn push_all(&mut self, program: u32, context: u32, items: &[Item]) -> Result<()> {
        self.program(program)?.contexts.get(&context).ok_or(INVALID)?;
        if items.iter().any(|i| matches!(i, Item::Run { .. })) || !self.have_bells(program, items) {
            return Err(INVALID);
        }
        self.may_line_up(program, items.len())?;
        Ok(self.scheduler.push_all(context, items)?)
    }
    fn have_bells(&self, program: u32, items: &[Item]) -> bool {
        let own = |bell| self.bells.get(bell).is_some_and(|b: &Bell| b.owner == program);
        items.iter().all(|i| if let Item::Ring { bell } = i { own(bell) } else { true })
    }
    /// Signals once all of these contexts are there.
    pub fn meet(&mut self, program: u32, contexts: &[u32], items: &[Item]) -> Result<()> {
        let own = &self.program(program)?.contexts;
        if !contexts.iter().all(|c| own.contains_key(c)) || !self.have_bells(program, items) {
            return Err(INVALID);
        }
        self.may_line_up(program, contexts.len().saturating_mul(items.len() + 1))?;
        Ok(self.scheduler.meet(contexts, items)?)
    }
}

/// When events were set. Nobody has written down what an object of this kind does, so the
/// first ones show it with the calls around them.
#[cfg(not(test))]
fn told(bell: u32, once: bool) {
    use core::sync::atomic::{AtomicU32, Ordering};
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let count = COUNT.fetch_add(1, Ordering::Relaxed);
    if count < 40 || count % 1000 == 0 {
        let kind = if once { "without an object" } else { "of an object" };
        crate::serial_println!("NT display: event {} {} set, {} so far", bell, kind, count.saturating_add(1));
    }
}
