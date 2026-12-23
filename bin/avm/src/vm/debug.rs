//! Lets GDB control the whole machine. Its CPUs are the threads.
//!
//! Between two exits every CPU stands still, so stopping the machine only
//! means not to continue. Breakpoints are INT3 instructions in guest memory.
//! One whose address is not mapped yet waits for it, which makes it possible
//! to choose places in a kernel before the machine has loaded it.
//!
//! Many processes use the same addresses in user space. Those of a driver test
//! belong to its test program, whatever process runs at the moment.

use super::{driver::{Event, Library}, smp, VmError, VmExitInfo, VmInstance};
use alloc::{format, string::String, vec::Vec};
use anyos_std::{debug::DebugRegs, process};
use libavm::{AvmVcpu, AVM_DEBUG_ENABLE, AVM_DEBUG_PAGING, AVM_DEBUG_STEP};
use libgdbremote::{
    link::{Input, Link, Listener},
    registers::Registers,
    session::{Action, FpuState, Resume, Session, Target},
};

const SIGINT: u32 = 2;
const SIGTRAP: u32 = 5;
const SIGABRT: u32 = 6;
const SIGSEGV: u32 = 11;
const INT3: u8 = 0xcc;
const DB: u64 = 1;
const RFLAGS_TF: u64 = 1 << 8;
/// Behind the last address of user space.
const USER_END: u64 = 1 << 47;
/// DR6 bits for the guest's own breakpoints, and for a completed step.
const DR6_BREAKPOINTS: u64 = 15;
const DR6_STEP: u64 = 1 << 14;

#[derive(Clone, Copy)]
struct Breakpoint {
    addr: u64,
    /// Where it lies in guest memory, and the byte it replaces.
    place: Option<(usize, u8)>,
}

/// One instruction of one CPU, or several within a range.
struct Step {
    from: u64,
    range: Option<(u64, u64)>,
    leak: Option<Leak>,
}

/// Why the machine shall come to a place in the test program.
#[derive(Clone, Copy)]
enum Goal {
    /// It fails there with this signal.
    Fail(u32),
    /// The kernel had to do something first. The step begins again.
    Step(Option<(u64, u64)>),
    /// The step is over, unless there is more to do within the range.
    Arrive(Option<(u64, u64)>),
}

/// An own breakpoint that GDB does not know.
struct Temporary {
    addr: u64,
    place: usize,
    old: u8,
    goal: Goal,
}

/// Instructions that store RFLAGS would keep the trap flag of a step.
#[derive(Clone, Copy)]
enum Leak {
    Pushf,
    Syscall,
}

pub struct Debugger {
    listener: Listener,
    session: Option<Session>,
    breakpoints: Vec<Breakpoint>,
    stopped: bool,
    /// Only this CPU runs.
    only: Option<usize>,
    step: Option<Step>,
    temporary: Option<Temporary>,
    /// Some breakpoint has no memory yet.
    waiting: bool,
}

impl Debugger {
    /// Wait at a network port, or at a socket in the Linux environment.
    pub fn new(address: &str, wait: bool) -> Option<Self> {
        let listener = match address.parse() {
            Ok(port) => Listener::port(port)?,
            Err(_) => Listener::socket(address, true)?,
        };
        Some(Self { listener, session: None, breakpoints: Vec::new(), stopped: wait, only: None, step: None, temporary: None, waiting: false })
    }

    /// Take over a machine that has just been set up. After a reset it is a
    /// new one, for the same debugger.
    pub fn attach(&mut self, vm: &VmInstance) -> Result<(), VmError> {
        self.only = None;
        self.step = None;
        self.temporary = None;
        self.breakpoints.iter_mut().for_each(|b| b.place = None);
        self.waiting = !self.breakpoints.is_empty();
        vm.processors.iter().try_for_each(|cpu| guest_debug(&cpu.vcpu(), self.flags()))
    }

    /// Tell GDB that the machine is switched off.
    pub fn ended(&mut self) {
        if let Some(session) = self.session.as_mut().filter(|_| !self.stopped) {
            session.link.send("W00");
        }
    }

    pub fn connected(&self) -> bool {
        self.session.is_some()
    }

    fn flags(&self) -> u32 {
        AVM_DEBUG_ENABLE | if self.waiting { AVM_DEBUG_PAGING } else { 0 }
    }

    /// After every exit. Memory for a breakpoint may have appeared. True if the
    /// machine stops, because GDB has to learn of a driver before it runs.
    pub(super) fn exited(&mut self, vm: &mut VmInstance) -> bool {
        if let Some(event) = vm.driver_test.event.take().filter(|_| self.session.is_some()) {
            match event {
                Event::Libraries => {
                    self.show_libraries(vm);
                    self.stop(vm, SIGTRAP, "library:;", true);
                }
                Event::Fault(regs) => {
                    // The handler does not go on. If the machine continues, the
                    // same instruction fails again.
                    if let Some(vcpu) = vm.processors.get(vm_cpu(vm)).map(|cpu| cpu.vcpu()) {
                        set_general(&vcpu, &regs);
                    }
                    self.stop(vm, SIGSEGV, "", true);
                }
                Event::Panic => self.stop(vm, SIGABRT, "", true),
                Event::Program => {
                    if vm.driver_test.space.is_none() {
                        self.forget_program(vm);
                    }
                    self.place_breakpoints(vm);
                    return false;
                }
                Event::Trap { at, signal, .. } => {
                    self.wait_at(vm, at, Goal::Fail(signal));
                    return false;
                }
            }
            return true;
        }
        if self.waiting && !self.stopped {
            self.place_breakpoints(vm);
        }
        false
    }

    /// The memory of the test program is about to be used for something else.
    fn forget_program(&mut self, vm: &mut VmInstance) {
        self.end_wait(vm);
        let mut machine = Machine { vm, breakpoints: &mut self.breakpoints };
        for i in 0..machine.breakpoints.len() {
            let b = machine.breakpoints[i];
            if MachineView(machine.vm).of_program(b.addr) {
                machine.restore(b);
                machine.breakpoints[i].place = None;
            }
        }
    }

    /// Lets the machine run until the test program comes to `addr`.
    fn wait_at(&mut self, vm: &VmInstance, addr: u64, goal: Goal) -> bool {
        self.end_wait(vm);
        let view = MachineView(vm);
        let Some(place) = view.find(vm_cpu(vm), addr).filter(|_| view.of_program(addr)) else { return false };
        self.temporary = Some(Temporary { addr, place, old: view.exchange(place, INT3), goal });
        true
    }

    fn end_wait(&mut self, vm: &VmInstance) -> Option<Goal> {
        let t = self.temporary.take()?;
        MachineView(vm).exchange(t.place, t.old);
        Some(t.goal)
    }

    fn show_libraries(&mut self, vm: &VmInstance) {
        if let Some(session) = &mut self.session {
            session.libraries = Some(libraries(&vm.driver_test.libraries));
        }
    }

    pub(super) fn only(&self) -> Option<usize> {
        self.only
    }

    pub(super) fn stepping(&self) -> bool {
        self.step.is_some()
    }

    /// Serve the debugger. True while the machine must not run.
    pub(super) fn poll(&mut self, vm: &mut VmInstance) -> bool {
        self.place_breakpoints(vm);
        if self.session.is_none() {
            let Some(link) = self.listener.try_accept() else {
                if self.stopped {
                    process::sleep(5);
                }
                return self.stopped;
            };
            // GDB expects to find its target stopped.
            self.session = Some(Session::new(link, Registers::machine(), 1));
            if vm.driver_test.active() {
                self.show_libraries(vm);
            }
            self.stop(vm, SIGINT, "", false);
        }
        // Requests come in quick succession, so nap only after a while.
        let mut idle = 0;
        while let Some(session) = &mut self.session {
            match session.link.poll() {
                Input::Packet(packet) if self.stopped => {
                    idle = 0;
                    let mut machine = Machine { vm, breakpoints: &mut self.breakpoints };
                    match session.packet(&packet, &mut machine) {
                        Action::Nothing => {}
                        Action::Resume(resume) => self.resume(vm, resume),
                        Action::Detach => {
                            session.answer(true);
                            self.leave(vm);
                        }
                        Action::Kill => {
                            self.leave(vm);
                            vm.platform_io.powered_off = true;
                            return true;
                        }
                    }
                }
                Input::Interrupt if !self.stopped => self.stop(vm, SIGINT, "", true),
                Input::Packet(_) | Input::Interrupt => {}
                Input::Closed => self.leave(vm),
                Input::Nothing if !self.stopped => break,
                Input::Nothing => {
                    idle += 1;
                    if idle > 200 {
                        process::sleep(2);
                        break;
                    }
                    process::yield_cpu();
                }
            }
        }
        self.stopped
    }

    /// The debugger is gone, the machine continues as if it had never come.
    fn leave(&mut self, vm: &mut VmInstance) {
        let mut machine = Machine { vm, breakpoints: &mut self.breakpoints };
        while let Some(b) = machine.breakpoints.pop() {
            machine.restore(b);
        }
        self.session = None;
        self.stopped = false;
        self.only = None;
        self.end_step(vm);
        self.end_wait(vm);
        self.place_breakpoints(vm);
    }

    fn resume(&mut self, vm: &mut VmInstance, r: Resume) {
        let cpu = (r.thread as usize).wrapping_sub(1);
        if !vm.processors.get(cpu).is_some_and(|c| c.online()) {
            return self.stop(vm, SIGTRAP, "", true);
        }
        self.stopped = false;
        self.only = (r.only || r.step).then_some(cpu);
        if r.step {
            smp::select(vm, cpu);
            self.begin_step(vm, r.range);
        }
    }

    fn begin_step(&mut self, vm: &VmInstance, range: Option<(u64, u64)>) {
        let machine = MachineView(vm);
        let vcpu = machine.vcpu(vm.vcpu_id as usize);
        let from = pc(&vcpu);
        let mut code = [0; 4];
        machine.read(vm.vcpu_id as usize, from, &mut code);
        let leak = match code {
            [0x0f, 0x05, ..] | [0x48, 0x0f, 0x05, _] => Some(Leak::Syscall),
            [0x9c, ..] | [0x66 | 0x48, 0x9c, ..] => Some(Leak::Pushf),
            _ => None,
        };
        // In the kernel there is nothing to see for somebody in the program.
        if let (Some(Leak::Syscall), true) = (leak, machine.of_program(from)) {
            let len = if code[0] == 0x48 { 3 } else { 2 };
            if self.wait_at(vm, from + len, Goal::Arrive(range)) {
                return;
            }
        }
        self.step = Some(Step { from, range, leak });
        let _ = guest_debug(&vcpu, self.flags() | AVM_DEBUG_STEP);
    }

    fn end_step(&mut self, vm: &VmInstance) {
        let Some(step) = self.step.take() else { return };
        let cpu = vm.vcpu_id as usize;
        let vcpu = vm.processors[cpu].vcpu();
        let _ = guest_debug(&vcpu, self.flags());
        if pc(&vcpu) == step.from {
            return;
        }
        match (step.leak, vcpu.regs()) {
            (Some(Leak::Syscall), Ok(mut regs)) => {
                regs.r11 &= !RFLAGS_TF;
                let _ = vcpu.set_regs(&regs);
            }
            (Some(Leak::Pushf), Ok(regs)) => {
                let machine = MachineView(vm);
                let mut high = [0];
                // The trap flag is the lowest bit of the second byte.
                if machine.read(cpu, regs.rsp.wrapping_add(1), &mut high) == 1 {
                    machine.write(cpu, regs.rsp.wrapping_add(1), &[high[0] & !1]);
                }
            }
            _ => {}
        }
    }

    /// Stop with the current CPU as the reason.
    fn stop(&mut self, vm: &VmInstance, signal: u32, why: &str, report: bool) {
        self.end_step(vm);
        self.end_wait(vm);
        self.stopped = true;
        self.only = None;
        if let Some(session) = &mut self.session {
            session.stopped(signal, why, vm.vcpu_id + 1);
            if report {
                session.report();
            }
        }
    }

    /// Whether the current CPU has left the instruction it was to step. AVM
    /// carries out some itself, and those raise no trap. True if the machine
    /// stops.
    pub(super) fn moved(&mut self, vm: &VmInstance) -> bool {
        let at = pc(&vm.processors[vm.vcpu_id as usize].vcpu());
        self.step.as_ref().is_some_and(|s| s.from != at) && self.stepped(vm, at)
    }

    /// A step has ended at `at`. True if the machine stops.
    fn stepped(&mut self, vm: &VmInstance, at: u64) -> bool {
        let range = self.step.as_ref().and_then(|s| s.range);
        // A fault, perhaps because memory has to be provided. The program
        // tries the same instruction again.
        let view = MachineView(vm);
        if let Some(from) = self.step.as_ref().map(|s| s.from).filter(|from| view.of_program(*from) && !view.of_program(at)) {
            self.end_step(vm);
            if self.wait_at(vm, from, Goal::Step(range)) {
                return false;
            }
        }
        if range.is_some_and(|(start, end)| (start..end).contains(&at)) {
            self.end_step(vm);
            self.begin_step(vm, range);
            return false;
        }
        self.stop(vm, SIGTRAP, "", true);
        true
    }

    /// INT3 or #DB in the guest. True if the machine stops.
    pub(super) fn event(&mut self, vm: &mut VmInstance, exit: &VmExitInfo) -> Result<bool, VmError> {
        let vcpu = vm.processors[vm.vcpu_id as usize].vcpu();
        let mut sregs = vcpu.sregs().map_err(|_| VmError::BackendUnavailable("avm get_sregs failed"))?;
        let at = sregs.cs_base.wrapping_add(sregs.rip);
        if exit.io_data != DB {
            if self.temporary.as_ref().is_some_and(|t| t.addr == at) {
                // The kernel may have kept the trap flag of a step.
                sregs.rflags &= !RFLAGS_TF;
                vcpu.set_sregs(&sregs).map_err(|_| VmError::BackendUnavailable("avm set_sregs failed"))?;
                match self.end_wait(vm) {
                    Some(Goal::Fail(signal)) => self.stop(vm, signal, "", true),
                    Some(Goal::Arrive(range)) if !range.is_some_and(|(start, end)| (start..end).contains(&at)) => {
                        self.stop(vm, SIGTRAP, "", true)
                    }
                    Some(Goal::Arrive(range) | Goal::Step(range)) => self.begin_step(vm, range),
                    None => {}
                }
                return Ok(self.stopped);
            }
            if self.breakpoints.iter().any(|b| b.addr == at) {
                self.stop(vm, SIGTRAP, "swbreak:;", true);
                return Ok(true);
            }
            // One of the guest itself. It continues behind the instruction.
            sregs.rip = sregs.rip.wrapping_add(1);
        } else if exit.io_data2 & DR6_BREAKPOINTS == 0 {
            if self.step.is_some() {
                return Ok(self.stepped(vm, at));
            }
            if exit.io_data2 & DR6_STEP != 0 && sregs.cs_selector & 3 == 0 {
                // A fault during a step has saved its trap flag, and the
                // return from the handler brought it back.
                sregs.rflags &= !RFLAGS_TF;
                return vcpu.set_sregs(&sregs).map(|_| false).map_err(|_| VmError::BackendUnavailable("avm set_sregs failed"));
            }
        }
        vcpu.set_sregs(&sregs)
            .and_then(|_| vcpu.inject_exception(exit.io_data as u8, 0))
            .map_err(|_| VmError::BackendUnavailable("cannot deliver a debug exception"))?;
        Ok(false)
    }

    /// Write breakpoints whose memory has appeared or been replaced.
    fn place_breakpoints(&mut self, vm: &mut VmInstance) {
        for i in 0..self.breakpoints.len() {
            let mut machine = Machine { vm, breakpoints: &mut self.breakpoints };
            let b = machine.breakpoints[i];
            let place = b.place.map(|p| p.0).or_else(|| MachineView(machine.vm).find(vm_cpu(machine.vm), b.addr));
            let Some(place) = place else { continue };
            let byte = machine.byte(place);
            if *byte != INT3 || b.place.is_none() {
                let old = core::mem::replace(byte, INT3);
                machine.breakpoints[i].place = Some((place, old));
            }
        }
        // The kernel tells when the test program appears.
        let waiting = self.breakpoints.iter().any(|b| b.place.is_none() && !MachineView(vm).of_program(b.addr));
        if waiting != self.waiting {
            self.waiting = waiting;
            let step = if self.step.is_some() { AVM_DEBUG_STEP } else { 0 };
            for (cpu, processor) in vm.processors.iter().enumerate() {
                let step = if cpu == vm_cpu(vm) { step } else { 0 };
                let _ = guest_debug(&processor.vcpu(), self.flags() | step);
            }
        }
    }
}

fn set_general(vcpu: &AvmVcpu, r: &[u64; 18]) {
    let Ok(mut s) = vcpu.sregs() else { return };
    let regs = libavm::AvmRegs {
        rax: r[0], rbx: r[1], rcx: r[2], rdx: r[3], rsi: r[4], rdi: r[5], rbp: r[6], rsp: r[7],
        r8: r[8], r9: r[9], r10: r[10], r11: r[11], r12: r[12], r13: r[13], r14: r[14], r15: r[15],
    };
    (s.rsp, s.rip, s.rflags) = (r[7], r[16], r[17]);
    let _ = vcpu.set_regs(&regs).and_then(|_| vcpu.set_sregs(&s));
}

/// The document that `qXfer:libraries` answers with.
fn libraries(list: &[Library]) -> String {
    let mut out = String::from("<library-list>");
    for library in list {
        out.push_str(&format!("<library name=\"{}\">", library.name));
        for at in &library.sections {
            out.push_str(&format!("<section address=\"{:#x}\"/>", at));
        }
        out.push_str("</library>");
    }
    out.push_str("</library-list>");
    out
}

fn vm_cpu(vm: &VmInstance) -> usize {
    vm.vcpu_id as usize
}

fn guest_debug(vcpu: &AvmVcpu, flags: u32) -> Result<(), VmError> {
    vcpu.set_guest_debug(flags).map_err(|_| VmError::BackendUnavailable("guest debugging unavailable"))
}

/// Linear address of the next instruction.
fn pc(vcpu: &AvmVcpu) -> u64 {
    vcpu.sregs().map_or(0, |s| s.cs_base.wrapping_add(s.rip))
}

/// Follows 64-bit page tables in guest RAM of `size` bytes.
fn walk(space: u64, addr: u64, size: usize, entry: impl Fn(usize) -> u64) -> Option<usize> {
    const PLACE: u64 = 0x000f_ffff_ffff_f000;
    const PRESENT: u64 = 1;
    const LARGE: u64 = 1 << 7;
    let mut table = space & PLACE;
    for shift in [39, 30, 21, 12] {
        let at = (table + (addr >> shift & 511) * 8) as usize;
        let e = entry(Some(at).filter(|at| at + 8 <= size)?);
        if e & PRESENT == 0 {
            return None;
        }
        table = e & PLACE;
        if shift == 12 || e & LARGE != 0 && shift < 39 {
            let inside = (1 << shift) - 1;
            let place = (table & !inside | addr & inside) as usize;
            return (place < size).then_some(place);
        }
    }
    None
}

/// Memory as the CPUs see it.
struct MachineView<'a>(&'a VmInstance);

impl MachineView<'_> {
    fn vcpu(&self, cpu: usize) -> AvmVcpu {
        self.0.processors[cpu.min(self.0.processors.len() - 1)].vcpu()
    }

    fn of_program(&self, addr: u64) -> bool {
        self.0.driver_test.program && addr < USER_END
    }

    /// Position in guest RAM of code, also if another process runs.
    fn find(&self, cpu: usize, addr: u64) -> Option<usize> {
        if !self.of_program(addr) {
            return self.locate(cpu, addr);
        }
        // SAFETY: `walk` only asks for places within guest RAM.
        let entry = |place: usize| unsafe { ((self.0.guest_memory_addr + place) as *const u64).read_unaligned() };
        walk(self.0.driver_test.space?, addr, self.0.guest_memory_size, entry)
    }

    /// Puts a byte into guest RAM and returns the old one.
    fn exchange(&self, place: usize, byte: u8) -> u8 {
        // SAFETY: places come from `find`, which checks the size of RAM. No
        // CPU runs.
        unsafe { core::ptr::replace((self.0.guest_memory_addr + place) as *mut u8, byte) }
    }

    /// Position in guest RAM.
    fn locate(&self, cpu: usize, addr: u64) -> Option<usize> {
        const PAGING: u64 = 1 << 31;
        const LONG_MODE: u64 = 1 << 10;
        let vcpu = self.vcpu(cpu);
        let physical = match vcpu.translate(addr).ok()? {
            Some(physical) => physical,
            // Only 64-bit page tables are walked. Before them, firmware and
            // loaders use physical addresses.
            None => {
                let s = vcpu.sregs().ok()?;
                if s.cr0 & PAGING != 0 && s.efer & LONG_MODE != 0 {
                    return None;
                }
                addr
            }
        };
        (physical < self.0.guest_memory_size as u64).then_some(physical as usize)
    }

    /// Visit the parts of a range that lie next to each other in RAM.
    fn each(&self, cpu: usize, addr: u64, len: usize, mut f: impl FnMut(*mut u8, usize, usize)) -> usize {
        let mut done = 0;
        while done < len {
            let at = addr.wrapping_add(done as u64);
            let part = (4096 - (at as usize & 4095)).min(len - done);
            let Some(place) = self.locate(cpu, at).filter(|p| p + part <= self.0.guest_memory_size) else { break };
            f((self.0.guest_memory_addr + place) as *mut u8, done, part);
            done += part;
        }
        done
    }

    fn read(&self, cpu: usize, addr: u64, data: &mut [u8]) -> usize {
        // SAFETY: `each` stays within guest RAM and `data`. No CPU runs.
        self.each(cpu, addr, data.len(), |ram, done, len| unsafe {
            core::ptr::copy_nonoverlapping(ram, data[done..].as_mut_ptr(), len)
        })
    }

    fn write(&self, cpu: usize, addr: u64, data: &[u8]) -> bool {
        // SAFETY: as above.
        self.each(cpu, addr, data.len(), |ram, done, len| unsafe {
            core::ptr::copy_nonoverlapping(data[done..].as_ptr(), ram, len)
        }) == data.len()
    }
}

/// Reads guest memory as this CPU sees it. Returns how much there is.
pub(super) fn read(vm: &VmInstance, cpu: usize, addr: u64, data: &mut [u8]) -> usize {
    MachineView(vm).read(cpu, addr, data)
}

struct Machine<'a> {
    vm: &'a mut VmInstance,
    breakpoints: &'a mut Vec<Breakpoint>,
}

impl Machine<'_> {
    fn cpu(&self, thread: u32) -> Option<usize> {
        let cpu = (thread as usize).checked_sub(1)?;
        (cpu < self.vm.processors.len()).then_some(cpu)
    }

    fn byte(&mut self, place: usize) -> &mut u8 {
        // SAFETY: places come from `locate`, which checks the size of RAM.
        unsafe { &mut *((self.vm.guest_memory_addr + place) as *mut u8) }
    }

    fn restore(&mut self, b: Breakpoint) {
        if let Some((place, old)) = b.place {
            let byte = self.byte(place);
            // The guest may have loaded something else there since.
            if *byte == INT3 {
                *byte = old;
            }
        }
    }
}

impl Target for Machine<'_> {
    fn threads(&self) -> Vec<u32> {
        (1..).zip(&self.vm.processors).filter(|(_, cpu)| cpu.online()).map(|(id, _)| id).collect()
    }

    fn describe(&self, thread: u32) -> String {
        let Some(cpu) = self.cpu(thread) else { return String::new() };
        format!("CPU {}{}", cpu, if self.vm.processors[cpu].halted { " (idle)" } else { "" })
    }

    fn registers(&self, thread: u32) -> Option<(DebugRegs, FpuState)> {
        let vcpu = self.vm.processors[self.cpu(thread)?].vcpu();
        let (r, s) = (vcpu.regs().ok()?, vcpu.sregs().ok()?);
        let regs = DebugRegs {
            rax: r.rax, rbx: r.rbx, rcx: r.rcx, rdx: r.rdx, rsi: r.rsi, rdi: r.rdi, rbp: r.rbp,
            r8: r.r8, r9: r.r9, r10: r.r10, r11: r.r11, r12: r.r12, r13: r.r13, r14: r.r14, r15: r.r15,
            rsp: s.rsp, rip: s.rip, rflags: s.rflags, cs: s.cs_selector as u64, ss: s.ss_selector as u64,
            fs_base: s.fs_base, gs_base: s.gs_base,
        };
        Some((regs, vcpu.fpu().ok()?.fxsave))
    }

    fn set_registers(&mut self, thread: u32, d: &DebugRegs) -> bool {
        let Some(cpu) = self.cpu(thread) else { return false };
        let vcpu = self.vm.processors[cpu].vcpu();
        let Ok(mut s) = vcpu.sregs() else { return false };
        let regs = libavm::AvmRegs {
            rax: d.rax, rbx: d.rbx, rcx: d.rcx, rdx: d.rdx, rsi: d.rsi, rdi: d.rdi, rbp: d.rbp, rsp: d.rsp,
            r8: d.r8, r9: d.r9, r10: d.r10, r11: d.r11, r12: d.r12, r13: d.r13, r14: d.r14, r15: d.r15,
        };
        (s.rsp, s.rip, s.rflags) = (d.rsp, d.rip, d.rflags);
        (s.fs_base, s.gs_base) = (d.fs_base, d.gs_base);
        vcpu.set_regs(&regs).and_then(|_| vcpu.set_sregs(&s)).is_ok()
    }

    fn set_fpu(&mut self, thread: u32, fpu: &FpuState) -> bool {
        let state = libavm::AvmFpuState { fxsave: *fpu };
        self.cpu(thread).is_some_and(|cpu| self.vm.processors[cpu].vcpu().set_fpu(&state).is_ok())
    }

    fn read(&self, thread: u32, addr: u64, data: &mut [u8]) -> usize {
        let Some(cpu) = self.cpu(thread) else { return 0 };
        let n = MachineView(self.vm).read(cpu, addr, data);
        for b in self.breakpoints.iter() {
            let Some((_, old)) = b.place else { continue };
            let at = b.addr.wrapping_sub(addr);
            if at < n as u64 && data[at as usize] == INT3 {
                data[at as usize] = old;
            }
        }
        n
    }

    fn write(&mut self, thread: u32, addr: u64, data: &[u8]) -> bool {
        let Some(cpu) = self.cpu(thread) else { return false };
        // Breakpoints within the range are written again before the machine
        // continues, and then replace the new bytes.
        MachineView(self.vm).write(cpu, addr, data)
    }

    fn set_breakpoint(&mut self, thread: u32, addr: u64, on: bool) -> bool {
        let known = self.breakpoints.iter().position(|b| b.addr == addr);
        match (known, on) {
            (None, true) => {
                let cpu = self.cpu(thread).unwrap_or(0);
                let place = MachineView(self.vm).find(cpu, addr).map(|place| {
                    (place, core::mem::replace(self.byte(place), INT3))
                });
                self.breakpoints.push(Breakpoint { addr, place });
            }
            (Some(i), false) => {
                let b = self.breakpoints.swap_remove(i);
                self.restore(b);
            }
            _ => {}
        }
        true
    }

    fn attached(&self) -> bool {
        true
    }
}

#[test]
fn addresses_of_a_process_lead_to_memory() {
    let mut ram = [0u64; 5 * 512];
    // 0x401234 with small pages, 0x600000 with a large one
    (ram[512], ram[2 * 512], ram[3 * 512 + 2], ram[3 * 512 + 3]) = (0x2003, 0x3003, 0x4003, 0x20_0083);
    ram[4 * 512 + 1] = 0x8000_0000_0000_1003;
    let find = |addr, size| walk(0x1000, addr, size, |place| ram[place / 8]);
    assert_eq!(find(0x401234, 0x40_0000), Some(0x1234));
    assert_eq!(find(0x612345, 0x40_0000), Some(0x21_2345));
    assert_eq!(find(0x612345, 0x20_0000), None);
    assert_eq!(find(0x402000, 0x40_0000), None);
    assert_eq!(find(0x401234, 0x4000), None);
}
