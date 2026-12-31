// SPDX-License-Identifier: MIT
//! Which work of which program an engine of the card does next, for Windows
//! display drivers whose work the system hands out (no hardware scheduling).
//!
//! Only bookkeeping, like `memory`. The caller submits what comes back to the
//! driver and reports what the card has finished.
extern crate alloc;

pub mod abi;

use alloc::{
    collections::{BTreeMap, VecDeque},
    vec::Vec,
};
use core::cmp::Reverse;

/// Windows waits two seconds for a task, and as long again for the request to stop.
pub const PATIENCE_MS: u64 = 2_000;
/// More resets than this within a minute, and the card stays off.
pub const RESETS: usize = 2;
/// Work of low priority is not passed over for longer.
const HUNGER_MS: u64 = 500;
/// No program may fill the memory of the kernel with waiting work.
const WAITING: usize = 4_096;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Invalid,
    Full,
    /// The context was on the card when it was reset.
    Lost,
}

/// What a program puts into the queue of a context, in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    Wait { fence: u32, value: u64 },
    Signal { fence: u32, value: u64 },
    /// `job` is the caller's name for the work.
    Run { job: u64 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Start {
    pub engine: usize,
    pub context: u32,
    pub job: u64,
    /// SubmissionFenceId. Never 0 and never one that is still running.
    pub number: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Ask the driver to stop what runs on this engine.
    Preempt { engine: usize },
    /// The card hangs: DxgkDdiResetFromTimeout, then `reset`.
    Reset { engine: usize, context: u32 },
}

struct Context {
    engine: usize,
    priority: i32,
    items: VecDeque<Item>,
    /// Since when its next work could run.
    ready: Option<u64>,
    served: u64,
    lost: bool,
}

struct Running {
    start: Start,
    since: u64,
    asked: Option<u64>,
}

pub struct Scheduler {
    engines: Vec<Option<Running>>,
    contexts: BTreeMap<u32, Context>,
    fences: BTreeMap<u32, u64>,
    number: u32,
    turn: u64,
    resets: Vec<u64>,
}

impl Scheduler {
    pub fn new(engines: usize) -> Self {
        Self {
            engines: (0..engines).map(|_| None).collect(),
            contexts: BTreeMap::new(),
            fences: BTreeMap::new(),
            number: 0,
            turn: 0,
            resets: Vec::new(),
        }
    }

    pub fn add_context(&mut self, id: u32, engine: usize, priority: i32) -> Result<(), Error> {
        if engine >= self.engines.len() || self.contexts.contains_key(&id) {
            return Err(Error::Invalid);
        }
        let context =
            Context { engine, priority, items: VecDeque::new(), ready: None, served: self.turn, lost: false };
        self.contexts.insert(id, context);
        Ok(())
    }

    /// The jobs that will never run. One that runs already still has to end, and
    /// its memory stays until `done` or `reset` names it.
    pub fn remove_context(&mut self, id: u32) -> Vec<u64> {
        self.contexts.remove(&id).map_or(Vec::new(), |c| jobs(&c.items))
    }

    pub fn add_fence(&mut self, id: u32, value: u64) -> Result<(), Error> {
        if self.fences.contains_key(&id) {
            return Err(Error::Invalid);
        }
        self.fences.insert(id, value);
        Ok(())
    }

    /// Who waits for it would wait for ever, so it goes on instead.
    pub fn remove_fence(&mut self, id: u32) {
        self.fences.remove(&id);
    }

    pub fn fence(&self, id: u32) -> Option<u64> {
        self.fences.get(&id).copied()
    }

    /// From a program, or read from the memory of the fence after work has ended.
    /// A fence never goes back.
    pub fn signal(&mut self, id: u32, value: u64) -> Result<(), Error> {
        let fence = self.fences.get_mut(&id).ok_or(Error::Invalid)?;
        *fence = value.max(*fence);
        Ok(())
    }

    pub fn push(&mut self, context: u32, item: Item) -> Result<(), Error> {
        if let Item::Wait { fence, .. } | Item::Signal { fence, .. } = item {
            if !self.fences.contains_key(&fence) {
                return Err(Error::Invalid);
            }
        }
        let context = self.contexts.get_mut(&context).ok_or(Error::Invalid)?;
        if context.lost {
            return Err(Error::Lost);
        }
        if context.items.len() >= WAITING {
            return Err(Error::Full);
        }
        context.items.push_back(item);
        Ok(())
    }

    /// What the free engines start now. Fences that are signalled on the way are
    /// seen with `fence`, so programs that wait are to be looked at afterwards.
    pub fn next(&mut self, now: u64) -> Vec<Start> {
        self.settle(now);
        let mut starts = Vec::new();
        for engine in 0..self.engines.len() {
            if self.engines[engine].is_some() {
                continue;
            }
            let best = self
                .contexts
                .iter()
                .filter(|(_, c)| c.engine == engine)
                .filter_map(|(&id, c)| {
                    let ready = c.ready?;
                    // Of those that wait too long, the longest waiting, whatever its priority.
                    let hungry = now.saturating_sub(ready) >= HUNGER_MS;
                    let (priority, since) = if hungry { (0, ready) } else { (c.priority, 0) };
                    Some((hungry, priority, Reverse((since, c.served, id))))
                })
                .max();
            let Some((.., Reverse((.., id)))) = best else { continue };
            let Some(context) = self.contexts.get_mut(&id) else { continue };
            let Some(Item::Run { job }) = context.items.pop_front() else { continue };
            self.turn += 1;
            (context.served, context.ready) = (self.turn, None);
            self.number = self.number.checked_add(1).unwrap_or(1);
            let start = Start { engine, context: id, job, number: self.number };
            self.engines[engine] = Some(Running { start, since: now, asked: None });
            starts.push(start);
        }
        starts
    }

    /// The card has finished this number. None if it does not run, such as a late
    /// report after a reset.
    pub fn done(&mut self, engine: usize, number: u32) -> Option<Start> {
        let running = self.engines.get_mut(engine)?;
        if running.as_ref()?.start.number != number {
            return None;
        }
        running.take().map(|r| r.start)
    }

    /// The driver has stopped this number half-way. It comes first in its context.
    /// Returns its job if the context is gone meanwhile.
    pub fn preempted(&mut self, engine: usize, number: u32) -> Option<u64> {
        let start = self.done(engine, number)?;
        match self.contexts.get_mut(&start.context) {
            Some(context) => context.items.push_front(Item::Run { job: start.job }),
            None => return Some(start.job),
        }
        None
    }

    /// To be called several times a second while something runs.
    pub fn check(&mut self, now: u64) -> Vec<Action> {
        let mut actions = Vec::new();
        for (engine, running) in self.engines.iter_mut().enumerate() {
            let Some(r) = running else { continue };
            match r.asked {
                None if now.saturating_sub(r.since) >= PATIENCE_MS => {
                    r.asked = Some(now);
                    actions.push(Action::Preempt { engine });
                }
                Some(asked) if now.saturating_sub(asked) >= PATIENCE_MS => {
                    actions.push(Action::Reset { engine, context: r.start.context });
                }
                _ => {}
            }
        }
        actions
    }

    /// The card was reset and its memory is lost, and with it every context. The
    /// jobs never end now. False: it hangs too often and has to stay off.
    pub fn reset(&mut self, now: u64) -> (Vec<u64>, bool) {
        let mut gone: Vec<u64> = self.engines.iter_mut().filter_map(|e| Some(e.take()?.start.job)).collect();
        for context in self.contexts.values_mut() {
            gone.extend(jobs(&context.items));
            context.items.clear();
            (context.lost, context.ready) = (true, None);
        }
        self.resets.retain(|&at| now.saturating_sub(at) < 60_000);
        self.resets.push(now);
        (gone, self.resets.len() <= RESETS)
    }

    /// Passes waits and signals until every context stands at work or at a wait
    /// for something that has not happened.
    fn settle(&mut self, now: u64) {
        loop {
            let mut moved = false;
            for (&id, context) in &mut self.contexts {
                let busy = self.engines[context.engine].as_ref().is_some_and(|r| r.start.context == id);
                while let Some(&item) = context.items.front() {
                    match item {
                        Item::Wait { fence, value } if self.fences.get(&fence).is_some_and(|&f| f < value) => break,
                        Item::Wait { .. } => {}
                        // What it stands behind has to be finished, not only started.
                        Item::Signal { .. } if busy => break,
                        Item::Signal { fence, value } => {
                            if let Some(f) = self.fences.get_mut(&fence) {
                                *f = value.max(*f);
                            }
                        }
                        // It does not wait for its turn while it has it.
                        Item::Run { .. } if busy => break,
                        Item::Run { .. } => {
                            context.ready.get_or_insert(now);
                            break;
                        }
                    }
                    context.items.pop_front();
                    moved = true;
                }
            }
            if !moved {
                return;
            }
        }
    }
}

fn jobs(items: &VecDeque<Item>) -> Vec<u64> {
    items.iter().filter_map(|i| if let Item::Run { job } = i { Some(*job) } else { None }).collect()
}
