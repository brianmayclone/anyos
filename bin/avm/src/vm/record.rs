//! Records what a driver or a whole kernel does, for `avm`: where the guest's processor
//! spends its time, and what happens to the training device. The guest does not
//! notice. Blocks are those of `bin/profiler`, and two more:
//!
//! 6. name of a loaded driver and the addresses of its sections
//! 7. events, one per line: microseconds since the start, kind, addresses from
//!    the inside to the outside with commas between them or `-`, and a text
use super::driver::Library;
#[cfg(not(target_os = "linux"))]
use super::{debug, VmInstance};
use alloc::{format, string::String, vec::Vec};
use core::fmt::Write;

pub const HEAD: &[u8] = b"anyOSprofile 1\n\0";
const SAMPLES: u32 = 1;
const DRIVER: u32 = 6;
const EVENTS: u32 = 7;
/// Everything runs in the kernel, there are no system calls.
const IN_KERNEL: u32 = 0;
/// Callers worth knowing for an event.
const EVENT_DEPTH: usize = 4;
/// A driver that asks its device all the time would fill the disk.
const MOST_EVENTS: usize = 100_000;
const DEEPEST: usize = 64;
/// The lower half belongs to programs.
const KERNEL: u64 = 1 << 63;
/// Milliseconds after which something else has kept the guest from running.
const LONGEST: u32 = 50;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Recorder {
    /// Nothing is recorded before the first driver is there.
    waiting: bool,
    start: u32,
    /// Everything before has been recorded, or the guest was idle.
    last: u32,
    samples: Vec<u8>,
    drivers: Vec<Library>,
    blocks: Vec<u8>,
    events: String,
    count: usize,
}

fn block(out: &mut Vec<u8>, kind: u32, data: &[u8]) {
    out.extend_from_slice(&kind.to_le_bytes());
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(data);
}

/// Follows the frame pointers. `read` returns the caller's frame pointer and
/// the address after the call.
fn stack(rip: u64, mut frame: u64, read: impl Fn(u64) -> Option<[u64; 2]>) -> Vec<u64> {
    let mut out = alloc::vec![rip];
    while out.len() < DEEPEST && frame >= KERNEL && frame % 8 == 0 {
        let Some([next, caller]) = read(frame) else { break };
        if caller < KERNEL {
            break;
        }
        out.push(caller);
        // Callers lie higher on the stack.
        if next <= frame {
            break;
        }
        frame = next;
    }
    out
}

impl Recorder {
    pub fn new(now: u32, waiting: bool) -> Self {
        Self {
            waiting,
            start: now,
            last: now,
            samples: Vec::new(),
            drivers: Vec::new(),
            blocks: Vec::new(),
            events: String::new(),
            count: 0,
        }
    }

    pub fn idle(&mut self, now: u32) {
        self.last = now;
    }

    /// A driver stays known after it was unloaded, its samples need it.
    pub fn loaded(&mut self, list: &[Library], now: u32) {
        if self.waiting && !list.is_empty() {
            (self.waiting, self.start, self.last) = (false, now, now);
        }
        for library in list.iter().filter(|l| !self.drivers.contains(l)).cloned().collect::<Vec<_>>() {
            let places: Vec<_> = library.sections.iter().map(|at| format!("{at:x}")).collect();
            block(&mut self.blocks, DRIVER, format!("{} {}", library.name, places.join(",")).as_bytes());
            self.drivers.push(library);
        }
    }

    /// Whether time has passed that belongs to the code that runs now.
    fn due(&self, now: u32) -> bool {
        !self.waiting && now != self.last
    }

    fn time(&self, now: u32) -> u64 {
        now.wrapping_sub(self.start) as u64 * 1000
    }

    /// `kind` is one word.
    pub fn event(&mut self, now: u32, kind: &str, stack: &[u64], text: &str) {
        if self.waiting || self.count >= MOST_EVENTS {
            return;
        }
        self.count += 1;
        let time = self.time(now);
        let _ = write!(self.events, "{time} {kind} ");
        for (i, at) in stack.iter().enumerate() {
            let _ = write!(self.events, "{}{at:x}", if i > 0 { "," } else { "" });
        }
        self.events.push_str(if stack.is_empty() { "- " } else { " " });
        self.events.extend(text.chars().map(|c| if c.is_control() { ' ' } else { c }));
        self.events.push('\n');
    }

    fn sample(&mut self, now: u32, stack: &[u64]) {
        let ticks = now.wrapping_sub(self.last).min(LONGEST);
        self.last = now;
        self.samples.extend_from_slice(&self.time(now).to_le_bytes());
        for number in [1, ticks, IN_KERNEL, stack.len() as u32] {
            self.samples.extend_from_slice(&number.to_le_bytes());
        }
        stack.iter().for_each(|a| self.samples.extend_from_slice(&a.to_le_bytes()));
    }

    /// What was recorded since the last call, for the file.
    pub fn take(&mut self) -> Vec<u8> {
        let mut out = core::mem::take(&mut self.blocks);
        if !self.samples.is_empty() {
            block(&mut out, SAMPLES, &core::mem::take(&mut self.samples));
        }
        if !self.events.is_empty() {
            block(&mut out, EVENTS, core::mem::take(&mut self.events).as_bytes());
        }
        out
    }
}

/// Whether the function around `rip` was called just before `caller`. `code`
/// is the call. Small functions have no frame that could tell.
fn called_from(rip: u64, caller: u64, code: [u8; 5]) -> bool {
    const LARGEST: u64 = 4096;
    let distance = i32::from_le_bytes([code[1], code[2], code[3], code[4]]);
    let target = caller.wrapping_add_signed(distance as i64);
    code[0] == 0xe8 && rip.checked_sub(target).is_some_and(|inside| inside < LARGEST)
}

/// Where the processor is, and who has called that.
#[cfg(not(target_os = "linux"))]
pub(super) fn position(vm: &VmInstance) -> Vec<u64> {
    let vcpu = libavm::AvmVcpu::from_raw_handle(vm.vcpu_handle);
    let (Ok(regs), Ok(sregs)) = (vcpu.regs(), vcpu.sregs()) else { return Vec::new() };
    chain(vm, sregs.rip, regs.rbp, regs.rsp)
}

/// The same for given registers.
#[cfg(not(target_os = "linux"))]
pub(super) fn chain(vm: &VmInstance, rip: u64, rbp: u64, rsp: u64) -> Vec<u64> {
    let cpu = vm.vcpu_id as usize;
    let mut out = stack(rip, rbp, |at| {
        let mut data = [0; 16];
        (debug::read(vm, cpu, at, &mut data) == 16)
            .then(|| [0, 8].map(|i| u64::from_le_bytes(data[i..i + 8].try_into().unwrap())))
    });
    let (mut top, mut code) = ([0; 8], [0; 5]);
    if rsp >= KERNEL && debug::read(vm, cpu, rsp, &mut top) == 8 {
        let caller = u64::from_le_bytes(top);
        if caller > KERNEL
            && debug::read(vm, cpu, caller - 5, &mut code) == 5
            // A call to a null pointer has not got anywhere.
            && (rip < KERNEL || called_from(rip, caller, code))
            && out.get(1) != Some(&caller)
        {
            out.insert(1, caller);
        }
    }
    out
}

/// The host's timer has interrupted the guest. Exits that the guest causes
/// itself would only ever show the same places.
#[cfg(not(target_os = "linux"))]
pub(super) fn interrupted(vm: &mut VmInstance, now: u32) {
    let Some(recorder) = &mut vm.recorder else { return };
    recorder.loaded(&vm.driver_test.libraries, now);
    if !recorder.due(now) {
        return;
    }
    let stack = position(vm);
    if let Some(recorder) = vm.recorder.as_mut().filter(|_| !stack.is_empty()) {
        recorder.sample(now, &stack);
    }
}

/// The running code uses a register of the training device.
#[cfg(not(target_os = "linux"))]
pub(super) fn access(vm: &mut VmInstance, now: u32, kind: &str, text: &str) {
    let Some(recorder) = &mut vm.recorder else { return };
    recorder.loaded(&vm.driver_test.libraries, now);
    let mut stack = position(vm);
    stack.truncate(EVENT_DEPTH);
    if let Some(recorder) = &mut vm.recorder {
        recorder.event(now, kind, &stack, text);
    }
}

#[test]
fn a_recording_has_drivers_and_samples() {
    let mut recorder = Recorder::new(100, true);
    let demo = Library { name: "demo".into(), sections: alloc::vec![0x1000, 0x2000] };
    recorder.event(99, "text", &[], "early");
    assert!(!recorder.due(99));
    recorder.loaded(&[], 99);
    recorder.loaded(&[demo.clone()], 100);
    recorder.loaded(&[demo], 101);
    assert!(!recorder.due(100));
    recorder.event(102, "read", &[16, 32], "0x8 = 5");
    recorder.event(103, "text", &[], "a\nb");
    recorder.idle(105);
    recorder.sample(107, &[5, 6]);
    let data = recorder.take();
    let mut expected = Vec::new();
    block(&mut expected, 6, b"demo 1000,2000");
    let mut sample = 7000u64.to_le_bytes().to_vec();
    [1u32, 2, 0, 2].iter().for_each(|n| sample.extend_from_slice(&n.to_le_bytes()));
    [5u64, 6].iter().for_each(|n| sample.extend_from_slice(&n.to_le_bytes()));
    block(&mut expected, 1, &sample);
    block(&mut expected, 7, b"2000 read 10,20 0x8 = 5\n3000 text - a b\n");
    assert_eq!(data, expected);
    assert!(recorder.take().is_empty());
}

#[test]
fn a_call_leads_to_the_function() {
    // call -0x20, which ends at 0x1000
    let code = [0xe8, 0xe0, 0xff, 0xff, 0xff];
    assert!(called_from(0xfe0, 0x1000, code) && called_from(0xff0, 0x1000, code));
    assert!(!called_from(0xfdf, 0x1000, code) && !called_from(0x3000, 0x1000, code));
    assert!(!called_from(0xfe0, 0x1000, [0xff, 0xe0, 0xff, 0xff, 0xff]));
}

#[test]
fn frames_are_followed_upwards_only() {
    let k = |n: u64| KERNEL + n;
    let read = |at: u64| match at - KERNEL {
        16 => Some([k(64), k(1)]),
        64 => Some([k(32), k(2)]),
        _ => None,
    };
    assert_eq!(stack(k(9), k(16), read), [k(9), k(1), k(2)]);
    assert_eq!(stack(k(9), 16, read), [k(9)]);
    assert_eq!(stack(k(9), k(17), read), [k(9)]);
    assert_eq!(stack(k(9), k(16), |_| Some([k(64), 7])), [k(9)]);
}
