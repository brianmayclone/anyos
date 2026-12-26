//! Commands of the GDB remote protocol while the target stands still.

use crate::{hex, link::Link, number, pair, registers::Registers, thread_id, unhex};
use anyos_std::{debug::DebugRegs, format, vec, String, Vec};

/// Longest packet, in hex digits.
const PACKET: usize = 0x8000;

pub type FpuState = [u8; 512];

/// What GDB examines and changes. Threads have numbers above zero.
pub trait Target {
    fn threads(&self) -> Vec<u32>;
    /// Text that the list of threads shows.
    fn describe(&self, thread: u32) -> String;
    fn registers(&self, thread: u32) -> Option<(DebugRegs, FpuState)>;
    fn set_registers(&mut self, thread: u32, regs: &DebugRegs) -> bool;
    fn set_fpu(&mut self, thread: u32, fpu: &FpuState) -> bool;
    /// Read from the start of the range. Returns how much is readable.
    fn read(&self, thread: u32, addr: u64, data: &mut [u8]) -> usize;
    fn write(&mut self, thread: u32, addr: u64, data: &[u8]) -> bool;
    fn set_breakpoint(&mut self, thread: u32, addr: u64, on: bool) -> bool;
    /// Stop after a write to this memory, with `reads` also after a read.
    /// `None` if the target cannot do that at all.
    fn set_watch(&mut self, _addr: u64, _len: u64, _reads: bool, _on: bool) -> Option<bool> {
        None
    }
    /// It ran before the debugger came and continues when it leaves.
    fn attached(&self) -> bool;
}

/// What `vCont` asks for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Resume {
    pub thread: u32,
    pub step: bool,
    /// Step until the program leaves these addresses.
    pub range: Option<(u64, u64)>,
    /// The other threads stay stopped.
    pub only: bool,
    pub signal: u32,
}

impl Resume {
    /// `ACTION[:THREAD]`, separated by semicolons. The first match counts.
    pub fn parse(actions: &str, current: u32) -> Self {
        let mut out = Self { thread: current, only: true, ..Self::default() };
        let mut named = false;
        for action in actions.split(';') {
            let (what, thread) = action.split_once(':').unwrap_or((action, ""));
            let Some(thread) = thread_id(thread).filter(|t| *t != 0) else {
                out.only = false;
                if !named {
                    out.action(what);
                }
                continue;
            };
            // Of several named threads, the one that steps matters.
            if !named || what.starts_with(['s', 'S', 'r']) {
                named = true;
                out.thread = thread;
                out.action(what);
            }
        }
        out
    }

    fn action(&mut self, what: &str) {
        self.step = what.starts_with(['s', 'S', 'r']);
        self.signal = what.strip_prefix(['S', 'C']).and_then(number).unwrap_or(0) as u32;
        self.range = what.strip_prefix('r').and_then(pair);
    }
}

/// What remains for the server to do after a packet.
pub enum Action {
    Nothing,
    Resume(Resume),
    Kill,
    /// Let the target go, then answer `OK`.
    Detach,
}

pub struct Session {
    pub link: Link,
    pub registers: Registers,
    /// Thread of the last stop, and of the commands that name none.
    pub current: u32,
    /// Registers and memory of this thread.
    general: u32,
    /// Answer to `?`.
    pub reason: String,
    pub auxv: Vec<u8>,
    /// XML list of code that was loaded later, if the target has any.
    pub libraries: Option<String>,
}

impl Session {
    pub fn new(link: Link, registers: Registers, current: u32) -> Self {
        Self { link, registers, current, general: current, reason: String::new(), auxv: Vec::new(), libraries: None }
    }

    /// Remember why `thread` has stopped. `why` is a stop reason of the
    /// protocol such as `swbreak:;`, or empty.
    pub fn stopped(&mut self, signal: u32, why: &str, thread: u32) {
        self.current = thread;
        self.general = thread;
        self.reason = format!("T{:02x}{}thread:{:x};", signal, why, thread);
    }

    /// Tell GDB, which waits for it since the last `Resume`.
    pub fn report(&mut self) {
        self.link.send(&self.reason);
    }

    pub fn answer(&mut self, ok: bool) {
        self.link.send(if ok { "OK" } else { "E01" });
    }

    pub fn packet(&mut self, p: &[u8], target: &mut dyn Target) -> Action {
        // Only `X` carries binary data, which it takes from `p`.
        let text = String::from_utf8_lossy(p);
        let command = p.first().copied().unwrap_or(0);
        let mut chars = text.chars();
        chars.next();
        let rest = chars.as_str();
        let thread = self.general;
        let ok = match command {
            b'?' => {
                self.report();
                return Action::Nothing;
            }
            b'q' => {
                self.query(rest, target);
                return Action::Nothing;
            }
            b'Q' if rest == "StartNoAckMode" => {
                self.link.send("OK");
                self.link.acks = false;
                return Action::Nothing;
            }
            b'H' => {
                if let Some(id) = rest.strip_prefix('g') {
                    self.general = thread_id(id).filter(|t| *t != 0).unwrap_or(self.current);
                }
                true
            }
            b'T' => thread_id(rest).is_some_and(|t| target.threads().contains(&t)),
            b'g' | b'p' => {
                let mut out = String::new();
                if let Some((regs, fpu)) = target.registers(thread) {
                    let all = self.registers.all(regs, &fpu);
                    if command == b'g' {
                        all.iter().for_each(|r| hex(r, &mut out));
                    } else if let Some(r) = number(rest).and_then(|n| all.get(n as usize)) {
                        hex(r, &mut out);
                    }
                }
                self.link.send(if out.is_empty() { "E01" } else { &out });
                return Action::Nothing;
            }
            b'G' => {
                let data = unhex(rest.as_bytes()).unwrap_or_default();
                change(target, thread, |r, f| self.registers.set_all(r, f, &data))
            }
            b'P' => rest.split_once('=').is_some_and(|(n, value)| {
                let (Some(n), Some(data)) = (number(n), unhex(value.as_bytes())) else { return false };
                change(target, thread, |r, f| self.registers.set(r, f, n as usize, &data))
            }),
            b'm' => {
                let Some((addr, len)) = pair(rest) else {
                    self.answer(false);
                    return Action::Nothing;
                };
                let mut data = vec![0; (len as usize).min(PACKET / 2 - 16)];
                let n = target.read(thread, addr, &mut data);
                if n == 0 && len != 0 {
                    false
                } else {
                    let mut out = String::with_capacity(n * 2);
                    hex(&data[..n], &mut out);
                    self.link.send(&out);
                    return Action::Nothing;
                }
            }
            b'M' | b'X' => p.iter().position(|&b| b == b':').is_some_and(|colon| {
                let place = core::str::from_utf8(&p[1..colon]).ok().and_then(pair);
                let data = &p[colon + 1..];
                let data = if command == b'X' { Some(data.to_vec()) } else { unhex(data) };
                place.zip(data).is_some_and(|((addr, len), data)| {
                    data.len() as u64 == len && target.write(thread, addr, &data)
                })
            }),
            b'Z' | b'z' if rest.starts_with("0,") => rest[2..]
                .split(',')
                .next()
                .and_then(number)
                .is_some_and(|addr| target.set_breakpoint(thread, addr, command == b'Z')),
            b'Z' | b'z' if rest.starts_with(['2', '4']) => {
                let done = pair(rest.get(2..).unwrap_or(""))
                    .and_then(|(addr, len)| target.set_watch(addr, len, rest.starts_with('4'), command == b'Z'));
                match done {
                    Some(ok) => ok,
                    None => {
                        self.link.send("");
                        return Action::Nothing;
                    }
                }
            }
            b'v' if rest == "Cont?" => {
                self.link.send("vCont;c;C;s;S;r");
                return Action::Nothing;
            }
            b'v' if rest.starts_with("Cont;") => return Action::Resume(Resume::parse(&rest[5..], self.current)),
            b'v' if rest.starts_with("Kill") => {
                self.link.send("OK");
                return Action::Kill;
            }
            b'c' | b's' | b'C' | b'S' => {
                let signal = if command.is_ascii_uppercase() { number(rest).unwrap_or(0) as u32 } else { 0 };
                let step = command.eq_ignore_ascii_case(&b's');
                return Action::Resume(Resume { thread: self.current, step, signal, ..Resume::default() });
            }
            b'k' => return Action::Kill,
            b'D' => return Action::Detach,
            _ => {
                self.link.send("");
                return Action::Nothing;
            }
        };
        self.answer(ok);
        Action::Nothing
    }

    fn query(&mut self, q: &str, target: &dyn Target) {
        let answer = if q.starts_with("Supported") {
            let auxv = if self.auxv.is_empty() { "" } else { "qXfer:auxv:read+;" };
            let libraries = if self.libraries.is_some() { "qXfer:libraries:read+;" } else { "" };
            format!(
                "PacketSize={:x};QStartNoAckMode+;qXfer:features:read+;{}{}swbreak+;vContSupported+",
                PACKET, auxv, libraries
            )
        } else if q == "C" {
            format!("QC{:x}", self.current)
        } else if q == "fThreadInfo" {
            let ids: Vec<String> = target.threads().iter().map(|t| format!("{:x}", t)).collect();
            format!("m{}", ids.join(","))
        } else if q == "sThreadInfo" {
            String::from("l")
        } else if let Some(id) = q.strip_prefix("ThreadExtraInfo,") {
            let mut out = String::new();
            hex(target.describe(thread_id(id).unwrap_or(0)).as_bytes(), &mut out);
            out
        } else if q == "Attached" {
            String::from(if target.attached() { "1" } else { "0" })
        } else if let Some(range) = q.strip_prefix("Xfer:features:read:target.xml:") {
            // Contains none of the characters that need an escape.
            slice(self.registers.description.as_bytes(), range)
        } else if let (Some(list), Some(range)) = (&self.libraries, q.strip_prefix("Xfer:libraries:read::")) {
            slice(list.as_bytes(), range)
        } else if let Some(range) = q.strip_prefix("Xfer:auxv:read::") {
            return self.send_auxv(range);
        } else if q.starts_with("Symbol") {
            String::from("OK")
        } else {
            String::new()
        };
        self.link.send(&answer);
    }

    fn send_auxv(&mut self, range: &str) {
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
}

fn change(
    target: &mut dyn Target,
    thread: u32,
    f: impl FnOnce(&mut DebugRegs, &mut FpuState) -> bool,
) -> bool {
    let Some((mut regs, mut fpu)) = target.registers(thread) else { return false };
    let before = (regs, fpu);
    f(&mut regs, &mut fpu)
        && (regs == before.0 || target.set_registers(thread, &regs))
        && (fpu == before.1 || target.set_fpu(thread, &fpu))
}

fn slice(data: &[u8], range: &str) -> String {
    let (offset, len) = pair(range).unwrap_or((0, 0));
    let start = (offset as usize).min(data.len());
    let end = data.len().min(start + len as usize);
    let more = if end < data.len() { 'm' } else { 'l' };
    format!("{}{}", more, core::str::from_utf8(&data[start..end]).unwrap_or(""))
}
