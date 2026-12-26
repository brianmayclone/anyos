//! Part of `avm test`: two processors run at the same time, and the news from
//! one of them reaches the other without delay and without loss.
use super::{Machine, Result};
use anyos_std::process;
use core::{
    ptr::{read_volatile, write_volatile},
    sync::atomic::{AtomicU32, AtomicU64, Ordering},
};
use libavm::*;

const RAM: usize = 0x20_0000;
const ROUNDS: u32 = 2000;
/// What the second processor sees, and its answer.
const QUESTION: usize = 0x2000;
const ANSWER: usize = 0x2004;

static VCPU: AtomicU64 = AtomicU64::new(0);
static EXITS: AtomicU32 = AtomicU32::new(0);
static STATE: AtomicU32 = AtomicU32::new(RUNNING);
const RUNNING: u32 = 0;
const STOP: u32 = 1;
const FAILED: u32 = 2;

pub fn prepare(cpu: &AvmVcpu, at: u64) -> Result<()> {
    let mut s = cpu.sregs().map_err(|_| "cannot read CPU state")?;
    s.cs_selector = 0;
    s.cs_base = 0;
    s.rip = at;
    cpu.set_sregs(&s).map_err(|_| "cannot initialize CPU")
}

pub fn run() -> Result<()> {
    if !Avm::new().check_extension(AVM_EXT_KICK).unwrap_or(false) {
        return Ok(());
    }
    let mut machine = Machine::new(RAM)?;
    // MOV EAX,[2000h], MOV [2004h],EAX, JMP to the start
    machine.memory()[0x1000..0x100a]
        .copy_from_slice(&[0x66, 0xa1, 0, 0x20, 0x66, 0xa3, 4, 0x20, 0xeb, 0xf6]);
    // HLT
    machine.memory()[0x1100] = 0xf4;
    let first = machine.cpu()?;
    once(&first)?;

    let second = machine.vm.create_vcpu(1).map_err(|_| "could not create the second CPU")?;
    prepare(&second, 0x1000)?;
    VCPU.store(second.raw_handle(), Ordering::Release);
    let thread = process::Thread::spawn(serve, "avm-test").map_err(|_| "cannot start a thread")?;
    let result = both(&first, &machine);
    STATE.compare_exchange(RUNNING, STOP, Ordering::AcqRel, Ordering::Acquire).ok();
    let _ = second.kick();
    thread.join();
    if STATE.load(Ordering::Acquire) == FAILED {
        return Err("the second CPU failed");
    }
    result
}

/// A kick before the run ends exactly one run.
fn once(cpu: &AvmVcpu) -> Result<()> {
    for _ in 0..3 {
        prepare(cpu, 0x1100)?;
        // Several of them count as one.
        for _ in 0..2 {
            cpu.kick().map_err(|_| "cannot kick a CPU")?;
        }
        let mut exit = AvmExitInfo::default();
        cpu.run(&mut exit).map_err(|_| "VM entry failed")?;
        if exit.reason != 1 || cpu.sregs().map_err(|_| "cannot read CPU state")?.rip != 0x1100 {
            return Err("a kick did not end the next run");
        }
        // Interrupts of this computer may end a run as well.
        let halted = (0..64).any(|_| {
            let mut exit = AvmExitInfo::default();
            cpu.run(&mut exit).is_ok() && matches!(exit.reason, 12 | 0x105)
        });
        if !halted {
            return Err("a kick ended more than one run");
        }
        cpu.set_mp_state(0).map_err(|_| "cannot wake a CPU")?;
    }
    Ok(())
}

/// The second CPU answers while the first one runs, and leaves the guest once
/// for each kick.
fn both(first: &AvmVcpu, machine: &Machine) -> Result<()> {
    let word = |at: usize| unsafe { machine.ram.add(at).cast::<u32>() };
    for round in 1..=ROUNDS {
        unsafe { write_volatile(word(QUESTION), round) };
        let start = anyos_std::sys::uptime_ms();
        while unsafe { read_volatile(word(ANSWER)) } != round {
            if anyos_std::sys::uptime_ms().wrapping_sub(start) > 5000 {
                return Err("the second CPU does not run");
            }
            core::hint::spin_loop();
        }
        let before = EXITS.load(Ordering::Acquire);
        AvmVcpu::from_raw_handle(VCPU.load(Ordering::Acquire)).kick().map_err(|_| "cannot kick a running CPU")?;
        while EXITS.load(Ordering::Acquire) == before {
            if anyos_std::sys::uptime_ms().wrapping_sub(start) > 5000 {
                return Err("a kick did not reach a running CPU");
            }
            core::hint::spin_loop();
        }
        if round % 100 == 0 {
            once(first)?;
        }
    }
    Ok(())
}

fn serve() {
    let cpu = AvmVcpu::from_raw_handle(VCPU.load(Ordering::Acquire));
    while STATE.load(Ordering::Acquire) == RUNNING {
        let mut exit = AvmExitInfo::default();
        if cpu.run(&mut exit).is_err() || exit.reason != 1 {
            STATE.store(FAILED, Ordering::Release);
            return;
        }
        EXITS.fetch_add(1, Ordering::AcqRel);
    }
}
