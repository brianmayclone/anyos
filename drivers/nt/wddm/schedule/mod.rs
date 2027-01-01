// SPDX-License-Identifier: MIT
//! Which work of which program an engine of the card does next, for Windows
//! display drivers whose work the system hands out (no hardware scheduling).
//!
//! Only bookkeeping, like `memory`. The caller submits what comes back to the
//! driver and reports what the card has finished.
extern crate alloc;

pub mod abi;

use alloc::{
    collections::{BTreeMap, BTreeSet, VecDeque},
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
    /// The same with the flags of a program. `early`: what it stands behind only has to be
    /// started. `back`: a smaller value than the present one counts as well. Whoever stands
    /// at a wait for the present one goes on first.
    SignalAs { fence: u32, value: u64, early: bool, back: bool },
    /// Goes on with one of what the gate has, and waits until there is one.
    Take { gate: u32 },
    /// One more for the gate
    Give { gate: u32 },
    /// Tells the program without a value: the caller finds it with `rung`.
    Ring { bell: u32 },
    /// What comes of it happens when the last of several contexts is there, see `meet`.
    /// `signals`: how many come of it.
    Meet { meeting: u64, signals: u32 },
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
    /// Signals of the meetings that it has in there
    signals: usize,
    /// Since when its next work could run.
    ready: Option<u64>,
    served: u64,
    lost: bool,
}

/// A mutex or a semaphore
struct Gate {
    free: u32,
    most: u32,
    /// Only of a mutex: which context has it. If that ends, the next one gets it.
    mutex: bool,
    owner: Option<u32>,
    /// Contexts that stand here, the longest waiting first
    line: VecDeque<u32>,
}

/// Signals of several contexts together
struct Meeting {
    missing: usize,
    items: Vec<Item>,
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
    /// What those had that got a smaller value, until the caller has asked
    backwards: BTreeMap<u32, u64>,
    gates: BTreeMap<u32, Gate>,
    meetings: BTreeMap<u64, Meeting>,
    /// Of the last meeting
    met: u64,
    /// Bells that the caller has to ring. Twice before it looks is once.
    rung: BTreeSet<u32>,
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
            backwards: BTreeMap::new(),
            gates: BTreeMap::new(),
            meetings: BTreeMap::new(),
            met: 0,
            rung: BTreeSet::new(),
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
            Context { engine, priority, items: VecDeque::new(), signals: 0, ready: None, served: self.turn, lost: false };
        self.contexts.insert(id, context);
        Ok(())
    }

    /// The jobs that will never run. One that runs already still has to end, and
    /// its memory stays until `done` or `reset` names it.
    pub fn remove_context(&mut self, id: u32) -> Vec<u64> {
        self.gates.values_mut().for_each(|g| g.line.retain(|c| *c != id));
        // Its work that still runs may use what the mutex is for.
        if !self.engines.iter().flatten().any(|r| r.start.context == id) {
            self.let_go(id);
        }
        let Some(context) = self.contexts.remove(&id) else { return Vec::new() };
        // It never gets there, so nothing is signalled, as for a context alone.
        for item in &context.items {
            if let Item::Meet { meeting, .. } = item {
                self.meetings.remove(meeting);
            }
        }
        jobs(&context.items)
    }

    /// The context stays, but does nothing any more. Returns the jobs that will never
    /// run, as above.
    pub fn lose(&mut self, id: u32) -> Vec<u64> {
        let Some(engine) = self.contexts.get(&id).map(|c| c.engine) else { return Vec::new() };
        let jobs = self.remove_context(id);
        let context = Context { engine, priority: 0, items: VecDeque::new(), signals: 0, ready: None, served: 0, lost: true };
        self.contexts.insert(id, context);
        jobs
    }

    /// This context has ended. The next one gets its mutexes.
    fn let_go(&mut self, id: u32) {
        for gate in self.gates.values_mut().filter(|g| g.owner == Some(id)) {
            (gate.free, gate.owner) = (1, None);
        }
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
        self.backwards.remove(&id);
    }

    pub fn fence(&self, id: u32) -> Option<u64> {
        self.fences.get(&id).copied()
    }

    /// A mutex has room for one.
    pub fn add_gate(&mut self, id: u32, free: u32, most: u32, mutex: bool) -> Result<(), Error> {
        if most == 0 || free > most || (mutex && most != 1) || self.gates.contains_key(&id) {
            return Err(Error::Invalid);
        }
        self.gates.insert(id, Gate { free, most, mutex, owner: None, line: VecDeque::new() });
        Ok(())
    }
    /// Who waits for it goes on, as with a fence.
    pub fn remove_gate(&mut self, id: u32) {
        self.gates.remove(&id);
    }

    /// From a program, or read from the memory of the fence after work has ended.
    /// The fence does not go back.
    pub fn signal(&mut self, id: u32, value: u64) -> Result<(), Error> {
        let fence = self.fences.get_mut(&id).ok_or(Error::Invalid)?;
        *fence = value.max(*fence);
        Ok(())
    }

    /// Exactly this value. Only the highest one of all stays: the card has lost its work.
    pub fn set(&mut self, id: u32, value: u64) -> Result<(), Error> {
        lower(&mut self.fences, &mut self.backwards, id, value).ok_or(Error::Invalid)
    }
    /// The highest value that it had before it got a smaller one, if that has happened since
    /// this was asked the last time
    pub fn went_back(&mut self, id: u32) -> Option<u64> {
        self.backwards.remove(&id)
    }

    pub fn push(&mut self, context: u32, item: Item) -> Result<(), Error> {
        self.push_all(context, &[item])
    }
    /// Whether one more would fit
    pub fn room(&self, context: u32) -> Result<(), Error> {
        match self.contexts.get(&context) {
            None => Err(Error::Invalid),
            Some(c) if c.lost => Err(Error::Lost),
            Some(c) if c.items.len() + c.signals >= WAITING => Err(Error::Full),
            _ => Ok(()),
        }
    }
    /// All of them or none
    pub fn push_all(&mut self, context: u32, items: &[Item]) -> Result<(), Error> {
        if !items.iter().all(|i| self.knows(i)) {
            return Err(Error::Invalid);
        }
        let context = self.contexts.get_mut(&context).ok_or(Error::Invalid)?;
        if context.lost {
            return Err(Error::Lost);
        }
        if context.items.len() + context.signals + items.len() > WAITING {
            return Err(Error::Full);
        }
        context.items.extend(items);
        Ok(())
    }
    fn knows(&self, item: &Item) -> bool {
        match item {
            Item::Wait { fence, .. } | Item::Signal { fence, .. } | Item::SignalAs { fence, .. } => self.fences.contains_key(fence),
            Item::Take { gate } | Item::Give { gate } => self.gates.contains_key(gate),
            Item::Meet { .. } => false,
            // Only the caller knows its bells.
            Item::Ring { .. } | Item::Run { .. } => true,
        }
    }
    /// For tests: each context with work, what it stands at, the value that this fence has,
    /// and how much is behind it
    #[cfg(feature = "display-real-card-test")]
    pub fn stands(&self) -> Vec<(u32, usize, Item, Option<u64>, usize)> {
        let all = self.contexts.iter().filter_map(|(&id, c)| Some((id, c, *c.items.front()?)));
        all.map(|(id, c, item)| {
            let now = match item {
                Item::Wait { fence, .. } | Item::Signal { fence, .. } | Item::SignalAs { fence, .. } => self.fence(fence),
                _ => None,
            };
            (id, c.engine, item, now, c.items.len())
        }).collect()
    }
    /// What stands in the queue of this context, with all that comes of it
    pub fn waiting(&self, context: u32) -> usize {
        self.contexts.get(&context).map_or(0, |c| c.items.len() + c.signals)
    }
    /// Signals once all of these contexts have finished what is in their queues now.
    /// None of them waits for the others.
    pub fn meet(&mut self, contexts: &[u32], items: &[Item]) -> Result<(), Error> {
        let signals = |i: &Item| {
            matches!(i, Item::Signal { .. } | Item::SignalAs { .. } | Item::Give { .. } | Item::Ring { .. }) && self.knows(i)
        };
        let twice = (1..contexts.len()).any(|i| contexts[..i].contains(&contexts[i]));
        if contexts.is_empty() || twice || !items.iter().all(signals) {
            return Err(Error::Invalid);
        }
        for id in contexts {
            self.room(*id)?;
            if self.waiting(*id) + items.len() > WAITING {
                return Err(Error::Full);
            }
        }
        self.met += 1;
        self.meetings.insert(self.met, Meeting { missing: contexts.len(), items: items.to_vec() });
        for id in contexts {
            if let Some(c) = self.contexts.get_mut(id) {
                c.items.push_back(Item::Meet { meeting: self.met, signals: items.len() as u32 });
                c.signals += items.len();
            }
        }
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

    /// The bells that contexts have reached since the last time
    pub fn rung(&mut self) -> BTreeSet<u32> {
        core::mem::take(&mut self.rung)
    }

    /// The card has finished this number. None if it does not run, such as a late
    /// report after a reset.
    pub fn done(&mut self, engine: usize, number: u32) -> Option<Start> {
        let running = self.engines.get_mut(engine)?;
        if running.as_ref()?.start.number != number {
            return None;
        }
        let start = running.take()?.start;
        if self.contexts.get(&start.context).is_none_or(|c| c.lost) {
            self.let_go(start.context);
        }
        Some(start)
    }

    /// The driver has stopped this number half-way. It comes first in its context.
    /// Returns its job if the context is gone meanwhile.
    pub fn preempted(&mut self, engine: usize, number: u32) -> Option<u64> {
        let start = self.done(engine, number)?;
        match self.contexts.get_mut(&start.context).filter(|c| !c.lost) {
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
            context.signals = 0;
            (context.lost, context.ready) = (true, None);
        }
        self.meetings.clear();
        for gate in self.gates.values_mut() {
            gate.line.clear();
            if gate.owner.take().is_some() {
                gate.free = 1;
            }
        }
        self.resets.retain(|&at| now.saturating_sub(at) < 60_000);
        self.resets.push(now);
        (gone, self.resets.len() <= RESETS)
    }

    /// Passes waits and signals until every context stands at work or at a wait
    /// for something that has not happened.
    fn settle(&mut self, now: u64) {
        // The one that may make a fence smaller now, because nothing else moves any more
        let mut turn = None;
        loop {
            let (mut moved, mut lowers) = (false, None);
            for (&id, context) in &mut self.contexts {
                let busy = self.engines[context.engine].as_ref().is_some_and(|r| r.start.context == id);
                while let Some(&item) = context.items.front() {
                    let starts = busy && !matches!(item, Item::SignalAs { early: true, .. });
                    let smaller = !starts && goes_back(&item, &self.fences, &self.meetings);
                    if smaller && turn != Some(id) {
                        lowers.get_or_insert(id);
                        break;
                    }
                    match item {
                        Item::Wait { fence, value } if self.fences.get(&fence).is_some_and(|&f| f < value) => break,
                        Item::Wait { .. } => {}
                        Item::Take { gate } => {
                            if let Some(g) = self.gates.get_mut(&gate) {
                                if g.free == 0 || g.line.front().is_some_and(|first| *first != id) {
                                    if !g.line.contains(&id) {
                                        g.line.push_back(id);
                                    }
                                    break;
                                }
                                g.line.retain(|c| *c != id);
                                (g.free, g.owner) = (g.free - 1, g.mutex.then_some(id));
                            }
                        }
                        // What it stands behind has to be finished, not only started.
                        Item::Signal { .. } | Item::SignalAs { .. } | Item::Give { .. } | Item::Ring { .. } | Item::Meet { .. }
                            if starts => break,
                        Item::Signal { .. } | Item::SignalAs { .. } | Item::Give { .. } | Item::Ring { .. } => {
                            happen(item, &mut self.fences, &mut self.backwards, &mut self.gates, &mut self.rung);
                        }
                        Item::Meet { meeting, signals } => {
                            context.signals -= signals as usize;
                            if let Some(m) = self.meetings.get_mut(&meeting) {
                                m.missing -= 1;
                                if m.missing == 0 {
                                    m.items.iter().for_each(|i| happen(*i, &mut self.fences, &mut self.backwards, &mut self.gates, &mut self.rung));
                                    self.meetings.remove(&meeting);
                                }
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
                    if smaller {
                        turn = None;
                    }
                }
            }
            if !moved {
                if lowers.is_none() || turn.is_some() {
                    return;
                }
                turn = lowers;
            }
        }
    }
}

/// Whether a fence gets a smaller value by this, now that it is its turn
fn goes_back(item: &Item, fences: &BTreeMap<u32, u64>, meetings: &BTreeMap<u64, Meeting>) -> bool {
    match item {
        Item::SignalAs { fence, value, back: true, .. } => fences.get(fence).is_some_and(|now| value < now),
        Item::Meet { meeting, .. } => {
            let last = meetings.get(meeting).filter(|m| m.missing == 1);
            last.is_some_and(|m| m.items.iter().any(|i| goes_back(i, fences, meetings)))
        }
        _ => false,
    }
}
fn lower(fences: &mut BTreeMap<u32, u64>, backwards: &mut BTreeMap<u32, u64>, id: u32, value: u64) -> Option<()> {
    let fence = fences.get_mut(&id)?;
    if *fence != u64::MAX {
        if value < *fence {
            let highest = backwards.entry(id).or_insert(0);
            *highest = (*highest).max(*fence);
        }
        *fence = value;
    }
    Some(())
}

fn happen(
    signal: Item, fences: &mut BTreeMap<u32, u64>, backwards: &mut BTreeMap<u32, u64>, gates: &mut BTreeMap<u32, Gate>,
    rung: &mut BTreeSet<u32>,
) {
    match signal {
        Item::Ring { bell } => {
            rung.insert(bell);
        }
        Item::Give { gate } => {
            if let Some(g) = gates.get_mut(&gate) {
                (g.free, g.owner) = (g.most.min(g.free.saturating_add(1)), None);
            }
        }
        Item::SignalAs { fence, value, back: true, .. } => _ = lower(fences, backwards, fence, value),
        Item::Signal { fence, value } | Item::SignalAs { fence, value, .. } => {
            if let Some(f) = fences.get_mut(&fence) {
                *f = value.max(*f);
            }
        }
        _ => {}
    }
}

fn jobs(items: &VecDeque<Item>) -> Vec<u64> {
    items.iter().filter_map(|i| if let Item::Run { job } = i { Some(*job) } else { None }).collect()
}
