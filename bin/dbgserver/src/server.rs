//! Commands of the GDB remote protocol.

use crate::{
    hex,
    link::{Input, Link},
    registers::{self, Registers},
    target::Target,
    unhex,
};
use anyos_std::{
    debug::{self, DebugEvent, DebugRegs, ThreadState},
    format, process, vec, String, Vec,
};

const SIGINT: u32 = 2;
const SIGILL: u32 = 4;
const SIGTRAP: u32 = 5;
const SIGBUS: u32 = 7;
const SIGFPE: u32 = 8;
const SIGKILL: u32 = 9;
const SIGSEGV: u32 = 11;
/// Longest packet, in hex digits.
const PACKET: usize = 0x8000;

struct Server {
    link: Link,
    target: Target,
    /// Thread of the last stop, and of the commands that name none.
    current: u32,
    /// Registers and memory of this thread.
    general: u32,
    /// Answer to `?`.
    reason: String,
    /// The current thread stands at a fault of its own.
    fault: bool,
    auxv: Vec<u8>,
    registers: Registers,
}

enum Next {
    Go,
    End(u32),
}

/// What `vCont` asks for.
struct Resume {
    tid: u32,
    step: bool,
    /// Step until the program leaves these addresses.
    range: Option<(u64, u64)>,
    only: bool,
    signal: u32,
}

/// Serve one debugger. Returns the exit status for this program.
pub fn run(link: Link, target: Target) -> u32 {
    let leader = target.leader;
    let mut s = Server {
        link,
        target,
        current: leader,
        general: leader,
        reason: String::new(),
        fault: false,
        auxv: Vec::new(),
        registers: Registers::new(true),
    };
    // The first stop, of the start or of `attach`.
    for _ in 0..100 {
        if let Some(event) = s.target.wait(100) {
            let _ = s.stopped(event);
            break;
        }
    }
    let wide = s.target.registers(leader).is_none_or(|(regs, _)| registers::is_wide(&regs));
    if !wide {
        s.registers = Registers::new(false);
    }
    s.auxv = s.target.auxv(wide);
    loop {
        match s.link.next() {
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

    fn ok(&mut self, ok: bool) -> Next {
        self.link.send(if ok { "OK" } else { "E01" });
        Next::Go
    }

    fn packet(&mut self, p: &[u8]) -> Next {
        // Only `X` carries binary data, which it takes from `p`.
        let text = String::from_utf8_lossy(p);
        let Some(&command) = p.first() else { return self.unknown() };
        let rest = &text[1.min(text.len())..];
        match command {
            b'?' => {
                let reason = self.reason.clone();
                self.link.send(&reason);
            }
            b'q' => self.query(rest),
            b'Q' if rest == "StartNoAckMode" => {
                self.link.send("OK");
                self.link.acks = false;
            }
            b'H' => {
                let tid = thread_id(&rest[1.min(rest.len())..]);
                if rest.starts_with('g') {
                    self.general = tid.filter(|t| *t != 0).unwrap_or(self.current);
                }
                return self.ok(true);
            }
            b'T' => {
                let tid = thread_id(rest);
                let alive = self.target.threads().iter().any(|t| Some(t.0) == tid);
                return self.ok(alive);
            }
            b'g' | b'p' => {
                let Some((regs, fpu)) = self.target.registers(self.general) else { return self.ok(false) };
                let all = self.registers.all(regs, &fpu);
                let mut out = String::new();
                if command == b'g' {
                    all.iter().for_each(|r| hex(r, &mut out));
                } else {
                    match number(rest).and_then(|n| all.get(n as usize)) {
                        Some(r) => hex(r, &mut out),
                        None => return self.ok(false),
                    }
                }
                self.link.send(&out);
            }
            b'G' => {
                let data = unhex(rest.as_bytes()).unwrap_or_default();
                let ok = self.change(|r, f| self.registers.set_all(r, f, &data));
                return self.ok(ok);
            }
            b'P' => {
                let ok = rest.split_once('=').is_some_and(|(n, value)| {
                    let (Some(n), Some(data)) = (number(n), unhex(value.as_bytes())) else { return false };
                    self.change(|r, f| self.registers.set(r, f, n as usize, &data))
                });
                return self.ok(ok);
            }
            b'm' => {
                let Some((addr, len)) = pair(rest) else { return self.ok(false) };
                let mut data = vec![0; (len as usize).min(PACKET / 2 - 16)];
                let n = debug::read_mem(self.target.leader, addr, &mut data);
                if n == 0 && len != 0 {
                    return self.ok(false);
                }
                let mut out = String::with_capacity(n * 2);
                hex(&data[..n], &mut out);
                self.link.send(&out);
            }
            b'M' | b'X' => {
                let Some(colon) = p.iter().position(|&b| b == b':') else { return self.ok(false) };
                let Some((addr, len)) = core::str::from_utf8(&p[1..colon]).ok().and_then(pair) else {
                    return self.ok(false);
                };
                let data = if command == b'X' { Some(p[colon + 1..].to_vec()) } else { unhex(&p[colon + 1..]) };
                let ok = data.is_some_and(|d| {
                    d.len() as u64 == len && debug::write_mem(self.target.leader, addr, &d) == d.len()
                });
                return self.ok(ok);
            }
            b'Z' | b'z' => {
                // Only software breakpoints. GDB does the rest itself.
                let Some(addr) = rest.strip_prefix("0,").and_then(|r| r.split(',').next()).and_then(number) else {
                    return self.unknown();
                };
                let ok = if command == b'Z' {
                    debug::set_breakpoint(self.target.leader, addr)
                } else {
                    debug::clear_breakpoint(self.target.leader, addr)
                };
                return self.ok(ok);
            }
            b'v' if rest == "Cont?" => self.link.send("vCont;c;C;s;S;r"),
            b'v' if rest.starts_with("Cont;") => {
                let resume = self.parse_resume(&rest[5..]);
                return self.resume(resume);
            }
            b'v' if rest.starts_with("Kill") => {
                self.target.kill();
                self.link.send("OK");
                return Next::End(0);
            }
            b'c' | b's' => {
                let resume = Resume { tid: self.current, step: command == b's', range: None, only: false, signal: 0 };
                return self.resume(resume);
            }
            b'C' | b'S' => {
                let signal = number(rest).unwrap_or(0) as u32;
                let resume = Resume { tid: self.current, step: command == b'S', range: None, only: false, signal };
                return self.resume(resume);
            }
            b'k' => {
                self.target.kill();
                return Next::End(0);
            }
            b'D' => {
                debug::detach(self.target.leader);
                self.link.send("OK");
                // Our end would take a program down that we have started.
                return Next::End(self.target.finish());
            }
            _ => return self.unknown(),
        }
        Next::Go
    }

    fn unknown(&mut self) -> Next {
        self.link.send("");
        Next::Go
    }

    fn change(&self, f: impl FnOnce(&mut DebugRegs, &mut [u8; 512]) -> bool) -> bool {
        let Some((mut regs, mut fpu)) = self.target.registers(self.general) else { return false };
        let before = (regs, fpu);
        f(&mut regs, &mut fpu)
            && (regs == before.0 || debug::set_regs(self.general, &regs))
            && (fpu == before.1 || debug::set_fpu(self.general, &fpu))
    }

    fn query(&mut self, q: &str) {
        let answer = if q.starts_with("Supported") {
            format!(
                "PacketSize={:x};QStartNoAckMode+;qXfer:features:read+;qXfer:auxv:read+;swbreak+;vContSupported+",
                PACKET
            )
        } else if q == "C" {
            format!("QC{:x}", self.current)
        } else if q == "fThreadInfo" {
            let ids: Vec<String> = self.target.threads().iter().map(|t| format!("{:x}", t.0)).collect();
            format!("m{}", ids.join(","))
        } else if q == "sThreadInfo" {
            String::from("l")
        } else if let Some(id) = q.strip_prefix("ThreadExtraInfo,") {
            let mut out = String::new();
            let tid = thread_id(id).unwrap_or(0);
            let mut info = debug::ThreadInfoEx::default();
            debug::thread_info_ex(tid, &mut info);
            let name = info.name.split(|b| *b == 0).next().unwrap_or(&[]);
            hex(name, &mut out);
            if self.target.threads().iter().any(|t| *t == (tid, ThreadState::Waiting)) {
                hex(b" (waiting)", &mut out);
            }
            out
        } else if q == "Attached" {
            String::from(if self.target.attached { "1" } else { "0" })
        } else if let Some(range) = q.strip_prefix("Xfer:features:read:target.xml:") {
            // Contains none of the characters that need an escape.
            slice(self.registers.description.as_bytes(), range)
        } else if let Some(range) = q.strip_prefix("Xfer:auxv:read::") {
            return self.send_binary(range);
        } else if q.starts_with("Symbol") {
            String::from("OK")
        } else {
            String::new()
        };
        self.link.send(&answer);
    }

    fn send_binary(&mut self, range: &str) {
        let Some((offset, len)) = pair(range) else { return self.link.send("E01") };
        let start = (offset as usize).min(self.auxv.len());
        let end = self.auxv.len().min(start + len as usize);
        let more = if end < self.auxv.len() { b'm' } else { b'l' };
        let mut out = vec![more];
        for &b in &self.auxv[start..end] {
            if matches!(b, b'#' | b'$' | b'}' | b'*') {
                out.extend([b'}', b ^ 0x20]);
            } else {
                out.push(b);
            }
        }
        self.link.send_bytes(&out);
    }

    /// `ACTION[:THREAD]`, separated by semicolons. The first match counts.
    fn parse_resume(&self, actions: &str) -> Resume {
        let mut out = Resume { tid: self.current, step: false, range: None, only: true, signal: 0 };
        let mut named = false;
        for action in actions.split(';') {
            let (what, thread) = action.split_once(':').unwrap_or((action, ""));
            let tid = thread_id(thread).filter(|t| *t != 0);
            let Some(tid) = tid else {
                out.only = false;
                if !named {
                    self.action(what, &mut out);
                }
                continue;
            };
            // Of several named threads, the one that steps matters.
            if !named || what.starts_with(['s', 'S', 'r']) {
                named = true;
                out.tid = tid;
                self.action(what, &mut out);
            }
        }
        out
    }

    fn action(&self, what: &str, out: &mut Resume) {
        out.step = what.starts_with(['s', 'S', 'r']);
        out.signal = what.strip_prefix(['S', 'C']).and_then(number).unwrap_or(0) as u32;
        out.range = what.strip_prefix('r').and_then(pair);
    }

    fn resume(&mut self, r: Resume) -> Next {
        let mut flags = if r.only { debug::ONLY } else { 0 };
        // Without a signal, the program must not learn about the fault.
        if self.fault && r.signal == 0 && r.tid == self.current {
            flags |= debug::DISCARD_FAULT;
        }
        self.fault = false;
        loop {
            let ok = if r.step { debug::single_step(r.tid, flags) } else { debug::resume(r.tid, flags) };
            if !ok && self.target.alive() {
                return self.ok(false);
            }
            let event = self.wait();
            let Some(event) = event else {
                self.leave();
                return Next::End(0);
            };
            if let (Some((start, end)), debug::EVENT_SINGLE_STEP) = (r.range, event.event_type) {
                if event.tid == r.tid && (start..end).contains(&event.addr) {
                    if !matches!(self.link.poll(), Input::Interrupt) {
                        flags &= !debug::DISCARD_FAULT;
                        continue;
                    }
                }
            }
            let next = self.stopped(event);
            let reason = self.reason.clone();
            self.link.send(&reason);
            return next;
        }
    }

    /// Next event. `None` if the debugger is gone.
    fn wait(&mut self) -> Option<DebugEvent> {
        loop {
            if let Some(event) = self.target.wait(20) {
                return Some(event);
            }
            match self.link.poll() {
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
        self.current = event.tid;
        self.general = event.tid;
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
        let why = if event.event_type == debug::EVENT_BREAKPOINT { "swbreak:;" } else { "" };
        self.reason = format!("T{:02x}{}thread:{:x};", signal, why, event.tid);
        Next::Go
    }

    fn ended(&mut self, code: u64) -> Next {
        // Encoding of the kernel for programs that a signal ended.
        const BY_SIGNAL: u64 = 0x5343_0000;
        let code = code as u32 as u64;
        self.reason = if (BY_SIGNAL..BY_SIGNAL + 32).contains(&code) {
            format!("X{:02x}", code & 0xff)
        } else if code >= u32::MAX as u64 - 1 {
            format!("X{:02x}", SIGKILL)
        } else {
            format!("W{:02x}", code & 0xff)
        };
        process::sleep(10);
        Next::End((code & 0xff) as u32)
    }
}

fn number(text: &str) -> Option<u64> {
    u64::from_str_radix(text, 16).ok()
}

fn pair(text: &str) -> Option<(u64, u64)> {
    let (a, b) = text.split_once(',')?;
    Some((number(a)?, number(b)?))
}

/// Zero stands for any thread, `None` for all of them.
fn thread_id(text: &str) -> Option<u32> {
    number(text).and_then(|n| u32::try_from(n).ok())
}

fn slice(data: &[u8], range: &str) -> String {
    let (offset, len) = pair(range).unwrap_or((0, 0));
    let start = (offset as usize).min(data.len());
    let end = data.len().min(start + len as usize);
    let more = if end < data.len() { 'm' } else { 'l' };
    format!("{}{}", more, core::str::from_utf8(&data[start..end]).unwrap_or(""))
}
