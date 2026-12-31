// SPDX-License-Identifier: MIT
//! Work of programs, and what happens when the card hangs.
use super::{
    super::{
        abi_full::Place as Function,
        memory::{residency::Step, PAGE},
        schedule::{self, abi::*, Action, Item},
    },
    books::Job,
    line::reached,
    Engine, Error, Ground, Outcome, Pages, Result, INVALID, MOST_PRIVATE, NO_SPACE,
};
use alloc::vec::Vec;

impl<G: Ground> Engine<G> {
    /// Commands at an address of the program. Returns the name of the work.
    pub fn submit(&mut self, program: u32, context: u32, address: u64, bytes: u32, private: Vec<u8>) -> Result<u64> {
        let &handle = self.program(program)?.contexts.get(&context).ok_or(INVALID)?;
        if private.len() > MOST_PRIVATE || bytes == 0 {
            return Err(INVALID);
        }
        let job = self.next_job;
        self.scheduler.push(context, Item::Run { job })?;
        self.next_job += 1;
        self.jobs.insert(job, Job { program, context: handle, address, bytes, private });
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
        self.scheduler.remove_fence(id);
    }
    pub fn fence(&self, id: u32) -> Option<u64> {
        self.scheduler.fence(id)
    }
    pub fn signal(&mut self, id: u32, value: u64) -> Result<()> {
        Ok(self.scheduler.signal(id, value)?)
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
                Action::Preempt { engine } => {
                    let number = self.line.number();
                    let mut stop = Preempt { number, node: engine as u32, ..Default::default() };
                    let _ = self.call(Function::PreemptCommand, self.adapter, &mut stop);
                }
                Action::Reset { .. } => {
                    self.reset(&[]);
                    break;
                }
            }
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
                    self.reached(node, last);
                    // What was not finished runs once more.
                    while let Some(i) = self.running.iter().position(|r| r.1 == node as usize) {
                        let (_, engine, number, _) = self.running.swap_remove(i);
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
        if self.off {
            return;
        }
        for start in self.scheduler.next(self.ground.now()) {
            let number = self.line.number();
            self.running.push((number, start.engine, start.number, start.job));
            let Some(job) = self.jobs.get(&start.job) else { continue };
            let mut submit = SubmitVirtual {
                context: job.context,
                address: job.address,
                bytes: job.bytes,
                private: job.private.as_ptr() as u64,
                private_bytes: job.private.len() as u32,
                program_private_bytes: job.private.len() as u32,
                number,
                node: start.engine as u32,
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

    /// Waits until nothing of this program is on the card. What still waits in
    /// its queues does not start before the control thread is free again.
    pub(super) fn quiet(&mut self, program: u32) {
        let start = self.ground.now();
        loop {
            self.listen();
            let busy = self.running.iter().any(|r| self.jobs.get(&r.3).is_some_and(|j| j.program == program));
            if !busy {
                return;
            }
            if self.ground.now().saturating_sub(start) >= 2 * schedule::PATIENCE_MS {
                self.reset(&[]);
                return;
            }
            self.ground.rest();
        }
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
        jobs.into_iter().for_each(|job| self.finish(job, Outcome::Lost));
        self.books.programs.values_mut().for_each(|p| p.lost = true);
        // The tables of the system come back at the same place.
        let place = self.memory.want(self.tables).ok().and_then(|_| self.memory.place(self.tables));
        self.off = status != 0 || !again || place != Some(self.books.base);
        if !self.off {
            self.off = self.ground.call(Function::RestartFromTimeout, self.adapter, 0) != 0 || self.write_system().is_err();
        }
        if !self.off {
            if let Some(root) = self.books.pager.as_ref().map(|p| p.tables().root()) {
                self.set_root(self.books.context, root);
            }
        }
        if self.off { Error::Off } else { Error::Lost }
    }
}
