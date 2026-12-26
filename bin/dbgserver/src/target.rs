//! The debugged process.

use anyos_std::{
    debug::{self, DebugEvent, DebugRegs, MemoryRegion, ThreadState},
    process, vec, String, Vec,
};
use libgdbremote::session::{self, FpuState};

pub struct Target {
    pub leader: u32,
    /// The program this server has started.
    child: Option<u32>,
    pub attached: bool,
}

impl Target {
    pub fn attached(leader: u32) -> Self {
        Self { leader, child: None, attached: true }
    }

    pub fn launched(leader: u32, child: u32) -> Self {
        Self { leader, child: Some(child), attached: false }
    }

    pub fn alive(&self) -> bool {
        !debug::threads(self.leader).is_empty()
    }

    pub fn kill(&self) {
        debug::detach(self.leader);
        process::kill(self.leader);
        if let Some(child) = self.child.filter(|c| *c != self.leader) {
            process::kill(child);
        }
    }

    /// Wait for the program this server has started. Returns its status.
    pub fn finish(&self) -> u32 {
        self.child.map_or(0, process::waitpid)
    }

    /// Next event, or `None` after `timeout` ms.
    pub fn wait(&self, timeout: u32) -> Option<DebugEvent> {
        let mut event = DebugEvent::default();
        match debug::wait_event(self.leader, &mut event, timeout) {
            0 => None,
            u32::MAX => {
                Some(DebugEvent { event_type: debug::EVENT_EXIT, tid: self.leader, addr: 0, code: u64::MAX })
            }
            _ => Some(event),
        }
    }

    /// What the system told a Linux program about itself, for its load
    /// address. It lies above the environment at the start of the stack.
    pub fn auxv(&self, wide: bool) -> Vec<u8> {
        let mut regions = vec![MemoryRegion::default(); 512];
        let n = debug::get_memory_map(self.leader, &mut regions);
        let mut regs = DebugRegs::default();
        if !debug::get_regs(self.leader, &mut regs) {
            return Vec::new();
        }
        let Some(stack) = regions[..n].iter().rev().find(|r| r.start <= regs.rsp && regs.rsp < r.end) else {
            return Vec::new();
        };
        const MOST: u64 = 256 * 1024;
        let start = stack.start.max(stack.end.saturating_sub(MOST)) & !15;
        let mut data = vec![0; (stack.end - start) as usize];
        let mut got = 0;
        while got < data.len() {
            let end = data.len().min(got + 65536);
            let n = debug::read_mem(self.leader, start + got as u64, &mut data[got..end]);
            if n == 0 {
                return Vec::new();
            }
            got += n;
        }
        find_auxv(&data, if wide { 8 } else { 4 })
    }
}

impl session::Target for Target {
    fn threads(&self) -> Vec<u32> {
        debug::threads(self.leader).iter().map(|t| t.0).collect()
    }

    fn describe(&self, tid: u32) -> String {
        let mut info = debug::ThreadInfoEx::default();
        debug::thread_info_ex(tid, &mut info);
        let name = info.name.split(|b| *b == 0).next().unwrap_or(&[]);
        let mut out = String::from_utf8_lossy(name).into_owned();
        if debug::threads(self.leader).contains(&(tid, ThreadState::Waiting)) {
            out.push_str(" (waiting)");
        }
        out
    }

    fn registers(&self, tid: u32) -> Option<(DebugRegs, FpuState)> {
        let mut regs = DebugRegs::default();
        let mut fpu = [0; 512];
        // A thread may just be on its way into its stop.
        for _ in 0..50 {
            if debug::get_regs(tid, &mut regs) {
                debug::get_fpu(tid, &mut fpu);
                return Some((regs, fpu));
            }
            process::sleep(1);
        }
        None
    }

    fn set_registers(&mut self, tid: u32, regs: &DebugRegs) -> bool {
        debug::set_regs(tid, regs)
    }

    fn set_fpu(&mut self, tid: u32, fpu: &FpuState) -> bool {
        debug::set_fpu(tid, fpu)
    }

    fn read(&self, _: u32, addr: u64, data: &mut [u8]) -> usize {
        debug::read_mem(self.leader, addr, data)
    }

    fn write(&mut self, _: u32, addr: u64, data: &[u8]) -> bool {
        debug::write_mem(self.leader, addr, data) == data.len()
    }

    fn set_breakpoint(&mut self, _: u32, addr: u64, on: bool) -> bool {
        if on { debug::set_breakpoint(self.leader, addr) } else { debug::clear_breakpoint(self.leader, addr) }
    }

    fn set_watch(&mut self, addr: u64, len: u64, reads: bool, on: bool) -> Option<bool> {
        let set = |place: (u64, u64), on| debug::set_watch(self.leader, place.0, place.1, reads, on);
        let Some(places) = places(addr, len) else { return Some(false) };
        if !on {
            return Some(places.iter().fold(true, |ok, p| set(*p, false) && ok));
        }
        // All of it or nothing.
        let done = places.iter().take_while(|p| set(**p, true)).count();
        if done < places.len() {
            places[..done].iter().for_each(|p| {
                set(*p, false);
            });
        }
        Some(done == places.len())
    }

    fn attached(&self) -> bool {
        self.attached
    }
}

/// The processor watches 1, 2, 4 or 8 bytes at a multiple of that, four times.
fn places(mut addr: u64, len: u64) -> Option<Vec<(u64, u64)>> {
    let end = addr.checked_add(len)?;
    let mut out = Vec::new();
    while addr < end {
        if out.len() == 4 {
            return None;
        }
        let size = [8, 4, 2, 1].into_iter().find(|s| addr % s == 0 && addr + s <= end)?;
        out.push((addr, size));
        addr += size;
    }
    Some(out)
}

/// The list holds the page size and ends with an empty entry.
fn find_auxv(stack: &[u8], size: usize) -> Vec<u8> {
    let word = |i: usize| {
        let mut value = [0; 8];
        value[..size].copy_from_slice(&stack[i * size..(i + 1) * size]);
        u64::from_le_bytes(value)
    };
    let words = stack.len() / size;
    const LAST_KEY: u64 = 64;
    for i in (0..words.saturating_sub(1)).rev() {
        if word(i) != 6 || word(i + 1) != 4096 {
            continue;
        }
        let (mut first, mut end) = (i, i);
        while first >= 2 && (1..=LAST_KEY).contains(&word(first - 2)) {
            first -= 2;
        }
        while end + 1 < words && (1..=LAST_KEY).contains(&word(end)) {
            end += 2;
        }
        // The program header address and the entry point must be there, too.
        let has = |key| (first..end).step_by(2).any(|k| word(k) == key);
        if end + 1 < words && word(end) == 0 && has(3) && has(9) {
            return stack[first * size..(end + 2) * size].to_vec();
        }
    }
    Vec::new()
}
