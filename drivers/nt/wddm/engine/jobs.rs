// SPDX-License-Identifier: MIT
//! Work of programs, and what happens when the card hangs.
use super::{
    super::{
        abi_full::Place as Function,
        memory::{residency::Step, PAGE},
        schedule::{self, abi::*, Action, Item},
    },
    books::{Context, Job},
    line::reached,
    windows, Engine, Error, Ground, Outcome, Pages, Result, INVALID, MOST_PRIVATE, NO_SPACE,
};
use alloc::{vec, vec::Vec};

/// How long others wait for work before it is asked to make room
const SHARE_MS: u64 = 100;

/// What has to leave the card
#[derive(Clone, Copy)]
pub(super) enum Wait {
    Program(u32),
    Node(u32),
}

impl<G: Ground> Engine<G> {
    /// Commands at an address of the program. Returns the name of the work.
    pub fn submit(&mut self, program: u32, context: u32, address: u64, bytes: u32, private: Vec<u8>) -> Result<u64> {
        let from_program = private.len() as u32;
        self.start_work(program, context, (address, bytes), private, from_program)
    }

    /// `from_program`: how much of the private data the vendor's library has made
    pub(super) fn start_work(
        &mut self, program: u32, context: u32, (address, bytes): (u64, u32), mut private: Vec<u8>, from_program: u32,
    ) -> Result<u64> {
        let &Context { handle, wants } = self.program(program)?.contexts.get(&context).ok_or(INVALID)?;
        let room = private.len().max(wants.private_bytes as usize);
        if room > MOST_PRIVATE || bytes == 0 {
            return Err(INVALID);
        }
        // The driver uses all of it, however little the program has sent.
        private.resize(room, 0);
        let job = self.next_job;
        self.scheduler.push(context, Item::Run { job })?;
        self.next_job += 1;
        self.jobs.insert(job, Job { program, context: handle, address, bytes, private, from_program, again: false });
        self.turn();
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
    /// The context waits for a fence, or raises it, once it gets there.
    pub fn push(&mut self, program: u32, context: u32, item: Item) -> Result<()> {
        self.program(program)?.contexts.get(&context).ok_or(INVALID)?;
        if matches!(item, Item::Run { .. }) {
            return Err(INVALID);
        }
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
                Notice::Failed { number, status, .. } => self.end_running(Outcome::Failed(status), |n, _| n == number),
                Notice::PageFault { number, address, .. } => {
                    self.end_running(Outcome::Fault(address), |n, _| n == number);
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
    fn reached(&mut self, node: u32, last: u32) {
        self.end_running(Outcome::Done, |n, engine| engine == node as usize && reached(last, n));
    }

    /// Starts what can run now.
    fn turn(&mut self) {
        self.listen();
        self.compare();
        if self.off || !self.stopping.is_empty() {
            return;
        }
        let next = self.scheduler.next(self.ground.now());
        // It has raised fences on the way.
        self.compare();
        for start in next {
            let number = self.line.number();
            self.running.push((number, start.engine, start.number, start.job));
            let Some(job) = self.jobs.get(&start.job) else { continue };
            let mut submit = SubmitVirtual {
                context: job.context,
                address: job.address,
                bytes: job.bytes,
                private: job.private.as_ptr() as u64,
                private_bytes: job.private.len() as u32,
                program_private_bytes: job.from_program,
                number,
                node: start.engine as u32,
                flags: if job.again { SUBMIT_AGAIN } else { 0 },
                ..Default::default()
            };
            if let Err(Error::Driver(status)) = self.call(Function::SubmitCommandVirtual, self.adapter, &mut submit) {
                self.end_running(Outcome::Failed(status), |n, _| n == number);
            }
        }
    }

    fn end_running(&mut self, outcome: Outcome, which: impl Fn(u32, usize) -> bool) {
        while let Some(i) = self.running.iter().position(|r| which(r.0, r.1)) {
            let (_, engine, number, job) = self.running.swap_remove(i);
            self.scheduler.done(engine, number);
            self.finish(job, outcome);
        }
    }
    pub(super) fn finish(&mut self, job: u64, outcome: Outcome) {
        if self.jobs.remove(&job).is_some() {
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
                a.pages.iter().for_each(|p| unsafe { (p.address() as *mut u8).write_bytes(0, PAGE as usize) });
            }
        }
        while self.ground.notice().is_some() {}
        self.line.late.clear();
        let (jobs, again) = self.scheduler.reset(self.ground.now());
        self.running.clear();
        self.stopping.clear();
        jobs.into_iter().for_each(|job| self.finish(job, Outcome::Lost));
        self.books.programs.values_mut().for_each(|p| p.lost = true);
        // Whoever waits for them has to wake up and find out.
        self.end_fences();
        // The tables of the system come back at the same place.
        let place = self.memory.want(self.tables).ok().and_then(|_| self.memory.place(self.tables));
        self.off = status != 0 || !again || place != Some(self.books.base);
        if !self.off {
            self.off = self.ground.call(Function::RestartFromTimeout, self.adapter, 0) != 0
                || windows::show(&self.ground, self.adapter, &self.books.card, 0, &self.tables_shown).is_err()
                || self.bring_own_again().is_err()
                || self.write_system().is_err();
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
