// SPDX-License-Identifier: MIT
//! Work of programs, and what happens when the card hangs.
use super::{
    super::{
        abi_full::Place as Function,
        memory::residency::Step,
        schedule::{self, abi::*, Action, Item},
    },
    books::{Job, Trouble, WAITING},
    line::reached,
    windows, Engine, Error, Ground, Outcome, Result, INVALID, MOST_PRIVATE, NO_SPACE,
};
use alloc::{vec, vec::Vec};

/// What stands in all queues of one program together. Each context has a limit of its
/// own, see `schedule`.
const SLOTS: usize = 16_384;
/// How long others wait for work before it is asked to make room
const SHARE_MS: u64 = 100;

/// What has to leave the card
#[derive(Clone, Copy)]
pub(super) enum Wait {
    Program(u32),
    Node(u32),
}

/// Commands of a program and where they are. `idle`: the driver is only to act as if
/// the card did them.
#[derive(Clone, Copy)]
pub struct Order {
    pub address: u64,
    pub bytes: u32,
    pub idle: bool,
}

impl<G: Ground> Engine<G> {
    /// Commands at an address of the program. Returns the name of the work.
    pub fn submit(&mut self, program: u32, context: u32, address: u64, bytes: u32, private: Vec<u8>) -> Result<u64> {
        let from_program = private.len() as u32;
        self.start_work(program, context, (address, bytes), private, from_program)
    }

    /// The same work for each of these contexts, or for none of them
    pub fn submit_all(&mut self, program: u32, contexts: &[u32], order: Order, private: &[u8]) -> Result<()> {
        let twice = (1..contexts.len()).any(|i| contexts[..i].contains(&contexts[i]));
        if contexts.is_empty() || twice {
            return Err(INVALID);
        }
        let mut sum = 0;
        for context in contexts {
            sum += Job::bytes(self.room(program, *context, order, private.len())?);
            self.scheduler.room(*context)?;
        }
        self.may_wait(program, sum)?;
        self.may_line_up(program, contexts.len())?;
        // None of these can fail any more, because nothing starts before the last one.
        for context in contexts {
            self.line_up(program, *context, order, private.to_vec(), private.len() as u32)?;
        }
        self.turn();
        Ok(())
    }
    /// Whether the program may leave this much more here
    fn may_wait(&self, program: u32, bytes: usize) -> Result<()> {
        if self.program(program)?.waiting + bytes > WAITING { Err(schedule::Error::Full.into()) } else { Ok(()) }
    }
    /// The bytes of private data that the driver wants for it
    fn room(&self, program: u32, context: u32, order: Order, private: usize) -> Result<usize> {
        let wants = self.program(program)?.contexts.get(&context).ok_or(INVALID)?.wants;
        let room = private.max(wants.private_bytes as usize);
        // AMD's library sends an order without commands when it gives up a queue.
        let nothing = order.bytes == 0 && (order.address != 0 || private == 0);
        if room > MOST_PRIVATE || nothing { Err(INVALID) } else { Ok(room) }
    }

    /// `from_program`: how much of the private data the vendor's library has made
    pub(super) fn start_work(
        &mut self, program: u32, context: u32, (address, bytes): (u64, u32), private: Vec<u8>, from_program: u32,
    ) -> Result<u64> {
        let job = self.line_up(program, context, Order { address, bytes, idle: false }, private, from_program)?;
        self.turn();
        Ok(job)
    }
    /// Whether the program may have so much more in all its queues together
    pub(super) fn may_line_up(&self, program: u32, slots: usize) -> Result<()> {
        let now: usize = self.program(program)?.contexts.keys().map(|c| self.scheduler.waiting(*c)).sum();
        if now.saturating_add(slots) > SLOTS { Err(schedule::Error::Full.into()) } else { Ok(()) }
    }
    /// Into the queue of the context. Nothing starts yet.
    fn line_up(&mut self, program: u32, context: u32, order: Order, mut private: Vec<u8>, from_program: u32) -> Result<u64> {
        let room = self.room(program, context, order, private.len())?;
        self.may_wait(program, Job::bytes(room))?;
        let handle = self.program(program)?.contexts.get(&context).ok_or(INVALID)?.handle;
        self.may_line_up(program, 1)?;
        // The driver uses all of it, however little the program has sent.
        private.resize(room, 0);
        let Order { address, bytes, idle } = order;
        let job = self.next_job;
        self.scheduler.push(context, Item::Run { job })?;
        self.next_job += 1;
        if let Some(p) = self.books.programs.get_mut(&program) {
            p.waiting += Job::bytes(room);
        }
        self.jobs.insert(job, Job { program, context: handle, address, bytes, private, from_program, again: false, idle });
        Ok(job)
    }

    pub fn add_fence(&mut self, value: u64) -> Result<u32> {
        let id = self.next;
        self.next = id.checked_add(1).ok_or(NO_SPACE)?;
        self.scheduler.add_fence(id, value)?;
        Ok(id)
    }
    pub fn remove_fence(&mut self, id: u32) {
        self.drop_seen(id);
        self.scheduler.remove_fence(id);
    }
    pub fn fence(&self, id: u32) -> Option<u64> {
        self.scheduler.fence(id)
    }
    pub fn signal(&mut self, id: u32, value: u64) -> Result<()> {
        self.scheduler.signal(id, value)?;
        self.compare();
        Ok(())
    }
    /// Exactly this value, also a smaller one
    pub fn set_fence(&mut self, id: u32, value: u64) -> Result<()> {
        // First what has been reached until now counts.
        self.turn();
        self.scheduler.set(id, value)?;
        self.compare();
        Ok(())
    }
    /// The context waits for a fence, or raises it, once it gets there.
    pub fn push(&mut self, program: u32, context: u32, item: Item) -> Result<()> {
        self.program(program)?.contexts.get(&context).ok_or(INVALID)?;
        if matches!(item, Item::Run { .. }) {
            return Err(INVALID);
        }
        self.may_line_up(program, 1)?;
        Ok(self.scheduler.push(context, item)?)
    }

    /// To be called several times a second while there is work. Returns what ended.
    pub fn poll(&mut self) -> Vec<(u64, Outcome)> {
        self.turn();
        for action in self.scheduler.check(self.ground.now()) {
            match action {
                Action::Preempt { engine } => self.ask(engine as u32),
                Action::Reset { .. } => {
                    self.reset(&[]);
                    break;
                }
            }
        }
        if self.deaf() {
            self.reset(&[]);
        }
        core::mem::take(&mut self.ended)
    }

    /// Takes in what the driver has reported.
    fn listen(&mut self) {
        let mut notices = core::mem::take(&mut self.line.late);
        while let Some(notice) = self.ground.notice() {
            notices.push(notice);
        }
        for notice in notices {
            match notice {
                Notice::Done { number, node, .. } => self.reached(node, number),
                Notice::Failed { number, status, .. } => {
                    self.blame(number, Trouble::Failed);
                    self.end_running(Outcome::Failed(status), |n, _| n == number);
                }
                Notice::PageFault { number, fault, .. } => {
                    self.blame(number, Trouble::Fault(fault));
                    self.end_running(Outcome::Fault(fault.address), |n, _| n == number);
                }
                Notice::Stopped { last, node, .. } => {
                    self.stopping.remove(&node);
                    self.reached(node, last);
                    // What was not finished goes on later.
                    while let Some(i) = self.running.iter().position(|r| r.1 == node as usize) {
                        let (_, engine, number, job) = self.running.swap_remove(i);
                        if let Some(job) = self.jobs.get_mut(&job) {
                            job.again = true;
                        }
                        if let Some(job) = self.scheduler.preempted(engine, number) {
                            self.finish(job, Outcome::Lost);
                        }
                    }
                }
            }
        }
    }
    /// Keeps what went wrong first for the program that this work belongs to.
    fn blame(&mut self, number: u32, trouble: Trouble) {
        let job = self.running.iter().find(|r| r.0 == number).and_then(|r| self.jobs.get(&r.3));
        if let Some(program) = job.and_then(|j| self.books.programs.get_mut(&j.program)) {
            program.trouble.get_or_insert(trouble);
        }
    }
    fn reached(&mut self, node: u32, last: u32) {
        self.end_running(Outcome::Done, |n, engine| engine == node as usize && reached(last, n));
    }

    /// Starts what can run now. Changes of addresses may let more of it run.
    pub(super) fn turn(&mut self) {
        self.start_next();
        while !self.off && self.stopping.is_empty() && self.change_next() {
            self.start_next();
        }
    }
    fn start_next(&mut self) {
        while self.start_ready() {}
    }
    /// True if some of it is over already, so that more may be ready.
    fn start_ready(&mut self) -> bool {
        self.listen();
        self.compare();
        if self.off || !self.stopping.is_empty() {
            return false;
        }
        let mut over = false;
        let next = self.scheduler.next(self.ground.now());
        // It has raised fences on the way.
        self.compare();
        // After that, so that a program that wakes up sees them.
        self.ring();
        for start in next {
            // A node has only one order at a time, so all before this one has ended. AMD's
            // driver crashes if a node for computing gets an order without commands.
            if self.jobs.get(&start.job).is_some_and(|job| job.bytes == 0) {
                self.scheduler.done(start.engine, start.number);
                self.finish(start.job, Outcome::Done);
                over = true;
                continue;
            }
            let number = self.line.number();
            self.running.push((number, start.engine, start.number, start.job));
            let Some(job) = self.jobs.get(&start.job) else { continue };
            let mut submit = SubmitVirtual {
                context: job.context,
                address: job.address,
                bytes: job.bytes,
                private: list(&job.private),
                private_bytes: job.private.len() as u32,
                program_private_bytes: job.from_program,
                number,
                node: start.engine as u32,
                flags: if job.again { SUBMIT_AGAIN } else { 0 } | if job.idle { SUBMIT_IDLE } else { 0 },
                ..Default::default()
            };
            if let Err(Error::Driver(status)) = self.call(Function::SubmitCommandVirtual, self.adapter, &mut submit) {
                self.end_running(Outcome::Failed(status), |n, _| n == number);
            }
        }
        over
    }

    fn end_running(&mut self, outcome: Outcome, which: impl Fn(u32, usize) -> bool) {
        while let Some(i) = self.running.iter().position(|r| which(r.0, r.1)) {
            let (_, engine, number, job) = self.running.swap_remove(i);
            self.scheduler.done(engine, number);
            self.finish(job, outcome);
        }
    }
    pub(super) fn finish(&mut self, job: u64, outcome: Outcome) {
        if let Some(old) = self.jobs.remove(&job) {
            if let Some(p) = self.books.programs.get_mut(&old.program) {
                p.waiting = p.waiting.saturating_sub(Job::bytes(old.private.len()));
            }
            self.done += u64::from(outcome == Outcome::Done);
            self.ended.push((job, outcome));
        }
    }

    /// Asks the driver to stop what this node does. It answers in any case, even
    /// if the work has just ended, and until then the node gets nothing new: the
    /// driver could throw that away as well.
    fn ask(&mut self, node: u32) {
        if self.stopping.contains_key(&node) {
            return;
        }
        let number = self.line.number();
        self.stopping.insert(node, self.ground.now());
        let _ = self.call(Function::PreemptCommand, self.adapter, &mut Preempt { number, node, ..Default::default() });
    }
    /// It was asked to stop, and does not even answer that.
    fn deaf(&self) -> bool {
        self.stopping.values().any(|&since| self.ground.now().saturating_sub(since) >= schedule::PATIENCE_MS)
    }

    /// The nodes that `wait` is about and that are not free yet
    fn busy(&self, wait: Wait) -> Vec<u32> {
        match wait {
            Wait::Program(program) => {
                let own = |job: &u64| self.jobs.get(job).is_some_and(|j| j.program == program);
                self.running.iter().filter(|r| own(&r.3)).map(|r| r.1 as u32).collect()
            }
            Wait::Node(node) => {
                let taken = self.stopping.contains_key(&node) || self.running.iter().any(|r| r.1 == node as usize);
                if taken { vec![node] } else { Vec::new() }
            }
        }
    }
    /// Waits for that. Long work is stopped and goes on later, and only a card
    /// that does not listen is reset. `open`: steps that would be lost with it.
    pub(super) fn wait(&mut self, wait: Wait, open: &[Step]) -> Result<()> {
        let start = self.ground.now();
        loop {
            self.listen();
            let nodes = self.busy(wait);
            if nodes.is_empty() {
                return Ok(());
            }
            if self.deaf() {
                return Err(self.reset(open));
            }
            if self.ground.now().saturating_sub(start) >= SHARE_MS {
                nodes.into_iter().for_each(|node| self.ask(node));
            }
            self.ground.rest();
        }
    }
    /// Nothing of this program is on the card afterwards. What waits in its queues
    /// does not start before the control thread is free again.
    pub(super) fn quiet(&mut self, program: u32) {
        // After a reset nothing of it is there either.
        let _ = self.wait(Wait::Program(program), &[]);
    }

    /// The card has lost all its memory, so every program has to start anew. Only
    /// the system goes on. Returns what the caller tells its program.
    pub(super) fn reset(&mut self, open: &[Step]) -> Error {
        if self.off {
            return Error::Off;
        }
        let status = self.ground.call(Function::ResetFromTimeout, self.adapter, 0);
        for id in self.memory.forget(open) {
            if let Some(a) = self.books.allocations.get(&id) {
                // An old copy would show up again in an aperture.
                a.clear();
            }
        }
        while self.ground.notice().is_some() {}
        self.line.late.clear();
        let (jobs, again) = self.scheduler.reset(self.ground.now());
        self.running.clear();
        self.stopping.clear();
        self.changes.clear();
        jobs.into_iter().for_each(|job| self.finish(job, Outcome::Lost));
        self.books.programs.values_mut().for_each(|p| p.lost = true);
        // Whoever waits for them has to wake up and find out.
        self.end_fences();
        self.ring_all(None);
        // The tables of the system come back at the same place.
        let same = self.tables.iter().all(|&(id, place)| self.memory.want(id).is_ok() && self.memory.place(id) == Some(place));
        self.off = status != 0 || !again || !same;
        if !self.off {
            self.off = self.ground.call(Function::RestartFromTimeout, self.adapter, 0) != 0
                || self.tables_shown.is_some_and(|s| windows::show(&self.ground, self.adapter, &self.books.card, 0, &s).is_err())
                || self.bring_own_again().is_err()
                || self.write_system(true).is_err();
        }
        if !self.off {
            if let Some(root) = self.books.pager.as_ref().map(|p| p.tables().root()) {
                self.set_root(self.books.context, root);
            }
            // If the card hangs again here, it comes back to this place and gives up.
            self.off = core::mem::replace(&mut self.again, true) || self.fill_own().is_err();
            self.again = false;
        }
        if self.off { Error::Off } else { Error::Lost }
    }
}
