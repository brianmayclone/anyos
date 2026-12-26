//! Part of `avm test`: the breakpoint registers belong to each guest alone, and
//! the program that runs a guest keeps its own.
use super::{kick_test::prepare, Machine, Result};
use anyos_std::{debug, println, process, Vec};
use core::cell::UnsafeCell;
use libavm::*;

const RAM: usize = 0x1_0000;
const CODE: usize = 0x1000;
/// Counts the breakpoints that the guest has met.
const HANDLER: usize = 0x1800;
const HITS: usize = 0x2010;
/// What the guest reads from DR0 to DR3
const SEEN: usize = 0x2000;
/// The guest writes here with a breakpoint on it.
const PLACE: u32 = 0x3000;
const ROUNDS: usize = 20;
const COMMAND: &str = "/System/bin/avm test watched";

/// MOV EAX,value
fn load(code: &mut Vec<u8>, value: u32) {
    code.extend([0x66, 0xb8]);
    code.extend(value.to_le_bytes());
}

/// MOV DRn,EAX
fn give(code: &mut Vec<u8>, register: u8) {
    code.extend([0x0f, 0x23, 0xc0 | register << 3]);
}

/// OUT E9h,AL lets the other guest run.
const PAUSE: [u8; 2] = [0xe6, 0xe9];

fn guest(places: [u32; 4]) -> Result<(Machine, AvmVcpu)> {
    let mut code = Vec::new();
    for (i, place) in places.into_iter().enumerate() {
        load(&mut code, place);
        give(&mut code, i as u8);
        code.extend(PAUSE);
    }
    for i in 0..4 {
        // MOV EAX,DRn and MOV [SEEN + 4n],EAX
        code.extend([0x0f, 0x21, 0xc0 | i << 3, 0x66, 0xa3, SEEN as u8 + 4 * i, (SEEN >> 8) as u8]);
    }
    // Stop after a write of one byte at DR0.
    load(&mut code, 0x0001_0402);
    give(&mut code, 7);
    code.extend(PAUSE);
    // MOV [PLACE],AL
    code.extend([0xa2, PLACE as u8, (PLACE >> 8) as u8]);
    code.extend(PAUSE);
    load(&mut code, 0x400);
    give(&mut code, 7);
    // JMP to the start
    let back = -(code.len() as i16 + 3);
    code.push(0xe9);
    code.extend(back.to_le_bytes());

    let mut machine = Machine::new(RAM)?;
    let memory = machine.memory();
    memory[CODE..CODE + code.len()].copy_from_slice(&code);
    // INC WORD [HITS], IRET
    memory[HANDLER..HANDLER + 5].copy_from_slice(&[0xff, 0x06, HITS as u8, (HITS >> 8) as u8, 0xcf]);
    memory[4..8].copy_from_slice(&(HANDLER as u32).to_le_bytes());
    let cpu = machine.cpu()?;
    prepare(&cpu, CODE as u64)?;
    let mut regs = cpu.regs().map_err(|_| "cannot read CPU state")?;
    regs.rsp = 0x8000;
    cpu.set_regs(&regs).map_err(|_| "cannot initialize CPU")?;
    Ok((machine, cpu))
}

/// Until the guest pauses.
fn turn(cpu: &AvmVcpu, exit: &mut AvmExitInfo) -> Result<()> {
    for _ in 0..1000 {
        cpu.run(exit).map_err(|_| "VM entry failed")?;
        match exit.reason {
            1 | 52 | 0x106 => {}
            30 if exit.io_port == 0xe9 => {
                let mut s = cpu.sregs().map_err(|_| "cannot read CPU state")?;
                s.rip += PAUSE.len() as u64;
                return cpu.set_sregs(&s).map_err(|_| "cannot resume CPU");
            }
            _ => return Err("a guest with breakpoints ended in an unexpected way"),
        }
    }
    Err("a guest with breakpoints does not go on")
}

fn word(machine: &mut Machine, at: usize) -> u32 {
    u32::from_le_bytes(machine.memory()[at..at + 4].try_into().unwrap_or_default())
}

pub fn run() -> Result<()> {
    let places = [[PLACE, 0x1111_1111, 0x2222_2222, 0x3333_3333], [PLACE + 1, 0x4444_4444, 0x5555_5555, 0x6666_6666]];
    let mut guests = [guest(places[0])?, guest(places[1])?];
    let mut exit = AvmExitInfo::default();
    // Each one stops six times per round.
    for _ in 0..6 * ROUNDS {
        for (_, cpu) in &guests {
            turn(cpu, &mut exit)?;
        }
    }
    for ((machine, _), places) in guests.iter_mut().zip(places) {
        if (0..4).any(|i| word(machine, SEEN + i * 4) != places[i]) {
            return Err("a guest sees the breakpoints of another one");
        }
    }
    // Only the first one writes where its breakpoint is.
    if word(&mut guests[0].0, HITS) != ROUNDS as u32 || word(&mut guests[1].0, HITS) != 0 {
        return Err("a breakpoint in a guest does not work");
    }
    println!("AVM TEST: two guests have their own breakpoints");
    watch()
}

/// The kernel writes here when a guest stops. The program is always at the same
/// place, so both processes know the address.
struct Exit(UnsafeCell<AvmExitInfo>);
unsafe impl Sync for Exit {}
static EXIT: Exit = Exit(UnsafeCell::new(unsafe { core::mem::zeroed() }));

/// A debugger watches memory of a program that runs a guest. The write comes in
/// the same system call as the guest.
fn watch() -> Result<()> {
    let Ok((leader, child)) = debug::launch(COMMAND, None) else {
        println!("AVM TEST: no right to debug, watching a program is not tested");
        return Ok(());
    };
    let mut event = debug::DebugEvent::default();
    let place = EXIT.0.get() as u64;
    let result = (|| {
        if debug::wait_event(leader, &mut event, 5000) != debug::EVENT_PROGRAM {
            return Err("the watched program does not start");
        }
        if !debug::set_watch(leader, place, 4, false, true) {
            return Err("cannot watch memory");
        }
        for _ in 0..ROUNDS {
            if !debug::resume(leader, 0) || debug::wait_event(leader, &mut event, 5000) != debug::EVENT_WATCH || event.addr != place {
                return Err("a guest takes the watched memory from the debugger");
            }
        }
        Ok(())
    })();
    debug::detach(leader);
    let code = process::waitpid(child);
    result?;
    if code != 0 {
        return Err("the watched program failed");
    }
    println!("AVM TEST: a debugger still sees what the program of a guest does");
    Ok(())
}

/// The watched program, see `watch`.
pub fn watched() -> Result<()> {
    let (_machine, cpu) = guest([PLACE, 1, 2, 3])?;
    for _ in 0..6 * ROUNDS {
        // SAFETY: this process has one thread, and nobody else holds a reference.
        turn(&cpu, unsafe { &mut *EXIT.0.get() })?;
    }
    Ok(())
}
