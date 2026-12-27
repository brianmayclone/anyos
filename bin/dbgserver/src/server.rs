//! Serves one debugger for the program.

use crate::target::Target;
use anyos_std::{
    debug::{self, DebugEvent},
    format, process, String,
};
use libgdbremote::{
    link::{Input, Link},
    registers::{self, Registers},
    session::{Action, Resume, Session, Target as _},
};

const SIGINT: u32 = 2;
const SIGILL: u32 = 4;
const SIGTRAP: u32 = 5;
const SIGBUS: u32 = 7;
const SIGFPE: u32 = 8;
const SIGKILL: u32 = 9;
const SIGSEGV: u32 = 11;

struct Server {
    session: Session,
    target: Target,
    /// The current thread stands at a fault of its own.
    fault: bool,
}

enum Next {
    Go,
    End(u32),
}

/// Serve one debugger. Returns the exit status for this program.
pub fn run(link: Link, target: Target) -> u32 {
    let leader = target.leader;
    let session = Session::new(link, Registers::new(true), leader);
    let mut s = Server { session, target, fault: false };
    // The first stop, of the start or of `attach`.
    for _ in 0..100 {
        if let Some(event) = s.target.wait(100) {
            let _ = s.stopped(event);
            break;
        }
    }
    let wide = s.target.registers(leader).is_none_or(|(regs, _)| registers::is_wide(&regs));
    if !wide {
        s.session.registers = Registers::new(false);
    }
    s.session.auxv = s.target.auxv(wide);
    loop {
        match s.session.link.next() {
            Input::Packet(p) => {
                if let Next::End(code) = s.packet(&p) {
                    return code;
                }
            }
            Input::Closed => {
                s.leave();
                return 0;
            }
            _ => {}
        }
    }
}

impl Server {
    /// The debugger has gone. A program it started goes with it.
    fn leave(&self) {
        if self.target.attached {
            debug::detach(self.target.leader);
        } else {
            self.target.kill();
        }
    }

    fn packet(&mut self, p: &[u8]) -> Next {
        match self.session.packet(p, &mut self.target) {
            Action::Nothing => Next::Go,
            Action::Resume(resume) => self.resume(resume),
            Action::Kill => {
                self.target.kill();
                Next::End(0)
            }
            Action::Detach => {
                debug::detach(self.target.leader);
                self.session.answer(true);
                // Our end would take a program down that we have started.
                Next::End(self.target.finish())
            }
        }
    }

    fn resume(&mut self, r: Resume) -> Next {
        let mut flags = if r.only { debug::ONLY } else { 0 };
        // Without a signal, the program must not learn about the fault.
        if self.fault && r.signal == 0 && r.thread == self.session.current {
            flags |= debug::DISCARD_FAULT;
        }
        self.fault = false;
        loop {
            let ok = if r.step { debug::single_step(r.thread, flags) } else { debug::resume(r.thread, flags) };
            if !ok && self.target.alive() {
                self.session.answer(false);
                return Next::Go;
            }
            let event = self.wait();
            let Some(event) = event else {
                self.leave();
                return Next::End(0);
            };
            if let (Some((start, end)), debug::EVENT_SINGLE_STEP) = (r.range, event.event_type) {
                if event.tid == r.thread && (start..end).contains(&event.addr) {
                    if !matches!(self.session.link.poll(), Input::Interrupt) {
                        flags &= !debug::DISCARD_FAULT;
                        continue;
                    }
                }
            }
            let next = self.stopped(event);
            self.session.report();
            return next;
        }
    }

    /// Next event. `None` if the debugger is gone.
    fn wait(&mut self) -> Option<DebugEvent> {
        loop {
            if let Some(event) = self.target.wait(20) {
                return Some(event);
            }
            match self.session.link.poll() {
                Input::Interrupt => {
                    debug::suspend(self.target.leader);
                }
                Input::Closed => return None,
                _ => {}
            }
        }
    }

    fn stopped(&mut self, event: DebugEvent) -> Next {
        if event.event_type == debug::EVENT_EXIT {
            return self.ended(event.code);
        }
        self.fault = event.event_type == debug::EVENT_FAULT;
        let signal = match event.event_type {
            debug::EVENT_PAUSED => SIGINT,
            debug::EVENT_FAULT => match event.code {
                0 | 16 | 19 => SIGFPE,
                6 => SIGILL,
                12 | 17 => SIGBUS,
                _ => SIGSEGV,
            },
            _ => SIGTRAP,
        };
        let why = match event.event_type {
            debug::EVENT_BREAKPOINT => String::from("swbreak:;"),
            debug::EVENT_WATCH => format!("watch:{:x};", event.addr),
            _ => String::new(),
        };
        self.session.stopped(signal, &why, event.tid);
        Next::Go
    }

    fn ended(&mut self, code: u64) -> Next {
        // Encoding of the kernel for programs that a signal ended.
        const BY_SIGNAL: u64 = 0x5343_0000;
        let code = code as u32 as u64;
        let signal = if (BY_SIGNAL..BY_SIGNAL + 32).contains(&code) {
            Some(code as u32 & 0xff)
        } else {
            (code >= u32::MAX as u64 - 1).then_some(SIGKILL)
        };
        self.session.reason = match signal {
            Some(signal) => format!("X{signal:02x}"),
            None => format!("W{:02x}", code & 0xff),
        };
        process::sleep(10);
        // Like a shell, 128 and the number of the signal.
        Next::End(signal.map_or(code as u32 & 0xff, |signal| 128 + signal))
    }
}
