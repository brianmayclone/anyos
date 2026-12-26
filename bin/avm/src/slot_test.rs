//! Part of `avm test`: memory that comes and goes while the guest runs, as that
//! of a graphics card does.
use super::{all_back, free_pages, kick_test::prepare, Machine, Result, TEST_RAM};
use anyos_std::{process, sys::uptime_ms, Vec};
use core::{
    ptr::{read_volatile, write_volatile},
    sync::atomic::{AtomicU32, AtomicU64, Ordering::*},
};
use libavm::*;
use libgpu_abi::vulkan;
use libsyscall::gpu_vulkan;

const RAM: usize = 0x1_0000;
/// Where the guest looks for the other memory, and what it stores from there.
const WINDOW: u64 = 0x4_0000;
const SEEN: usize = 0x2000;
const PAGE: usize = 4096;
const SLOTS: u32 = 512;
const ROUNDS: u32 = 200;
const WAIT_MS: u32 = 5000;
/// The guest touched an address without memory.
const NO_MEMORY: u32 = 48;

static VCPU: AtomicU64 = AtomicU64::new(0);
static STATE: AtomicU32 = AtomicU32::new(RUNNING);
const RUNNING: u32 = 0;
const STOP: u32 = 1;
const FAILED: u32 = 2;

/// Pages of this program
struct Pages(*mut u8, usize);

impl Pages {
    fn new(bytes: usize) -> Result<Self> {
        let at = process::mmap_large(bytes);
        if at.is_null() { Err("not enough memory") } else { Ok(Self(at, bytes)) }
    }
    fn filled(value: u32) -> Result<Self> {
        let pages = Self::new(PAGE)?;
        unsafe { write_volatile(pages.0.cast(), value) };
        Ok(pages)
    }
}

impl Drop for Pages {
    fn drop(&mut self) {
        process::munmap_large(self.0, self.1);
    }
}

fn place(machine: &Machine, slot: u32, at: u64, memory: u64) -> bool {
    machine
        .vm
        .set_user_memory_region(&AvmUserspaceMemoryRegion {
            slot,
            flags: 0,
            guest_phys_addr: at,
            memory_size: PAGE as u64,
            userspace_addr: memory,
        })
        .is_ok()
}

fn show(machine: &Machine, slot: u32, memory: u64) -> Result<()> {
    if place(machine, slot, WINDOW, memory) { Ok(()) } else { Err("cannot add memory to a machine") }
}

fn remove(machine: &Machine, slot: u32) -> Result<()> {
    machine.vm.remove_user_memory_region(slot).map_err(|_| "cannot take memory from a machine")
}

pub fn run() -> Result<()> {
    if !Avm::new().check_extension(AVM_EXT_REMOVE_MEMORY).unwrap_or(false) {
        return Ok(()); // Only AMD can do this yet.
    }
    let mut machine = Machine::new(RAM)?;
    // MOV AX,4000h, MOV DS,AX, then again and again:
    // MOV EAX,[0], MOV CS:[2000h],EAX, JMP
    machine.memory()[0x1000..0x1010]
        .copy_from_slice(&[0xb8, 0, 0x40, 0x8e, 0xd8, 0x66, 0xa1, 0, 0, 0x2e, 0x66, 0xa3, 0, 0x20, 0xeb, 0xf5]);
    let cpu = machine.cpu()?;
    prepare(&cpu, 0x1000)?;
    VCPU.store(cpu.raw_handle(), Release);
    STATE.store(RUNNING, Release);
    let thread = process::Thread::spawn(serve, "avm-test").map_err(|_| "cannot start a thread")?;
    let result = exchange(&machine).and_then(|()| given_back(&machine)).and_then(|()| graphics(&machine))
        .and_then(|()| strangers(&machine));
    STATE.compare_exchange(RUNNING, STOP, AcqRel, Acquire).ok();
    let _ = cpu.kick();
    thread.join();
    if STATE.load(Acquire) == FAILED {
        return Err("the guest ended in an unexpected way");
    }
    result?;
    all_slots(&machine)?;
    drop(machine);
    released()?;
    greedy()
}

/// Large slots come back after they are removed, and with their machine. The
/// program has given its addresses back before both.
fn released() -> Result<()> {
    let before = free_pages();
    let machine = Machine::new(RAM)?;
    for slot in [6, 44] {
        let pages = Pages::new(TEST_RAM)?;
        let region = AvmUserspaceMemoryRegion {
            slot,
            flags: 0,
            guest_phys_addr: slot as u64 * TEST_RAM as u64,
            memory_size: TEST_RAM as u64,
            userspace_addr: pages.0 as u64,
        };
        machine.vm.set_user_memory_region(&region).map_err(|_| "cannot add memory to a machine")?;
    }
    if before.saturating_sub(free_pages()) < (TEST_RAM / 4096) as u32 {
        return Err("a machine lost memory that it still has");
    }
    remove(&machine, 6)?;
    remove(&machine, 44)?;
    all_back(before)?;
    let pages = Pages::new(TEST_RAM)?;
    let region = AvmUserspaceMemoryRegion {
        slot: 45,
        flags: 0,
        guest_phys_addr: TEST_RAM as u64,
        memory_size: TEST_RAM as u64,
        userspace_addr: pages.0 as u64,
    };
    machine.vm.set_user_memory_region(&region).map_err(|_| "cannot add memory to a machine")?;
    drop(pages);
    drop(machine);
    all_back(before)
}

fn serve() {
    let cpu = AvmVcpu::from_raw_handle(VCPU.load(Acquire));
    while STATE.load(Acquire) == RUNNING {
        let mut exit = AvmExitInfo::default();
        if cpu.run(&mut exit).is_err() || !matches!(exit.reason, 1 | 52 | NO_MEMORY) {
            STATE.store(FAILED, Release);
            return;
        }
        if exit.reason == NO_MEMORY {
            process::yield_cpu();
        }
    }
}

fn expect(machine: &Machine, value: u32) -> Result<()> {
    let start = uptime_ms();
    while unsafe { read_volatile(machine.ram.add(SEEN).cast::<u32>()) } != value {
        if uptime_ms().wrapping_sub(start) > WAIT_MS || STATE.load(Acquire) != RUNNING {
            return Err("the guest does not see the new memory");
        }
        core::hint::spin_loop();
    }
    Ok(())
}

/// The guest keeps running and sees the new memory in the same place. Slots with
/// and without a record of changes take turns.
fn exchange(machine: &Machine) -> Result<()> {
    let (mut time, mut longest) = (0, 0);
    for round in 1..=ROUNDS {
        let pages = Pages::filled(round)?;
        let slot = if round % 2 == 0 { 5 } else { 40 };
        show(machine, slot, pages.0 as u64)?;
        expect(machine, round)?;
        let start = uptime_ms();
        remove(machine, slot)?;
        let took = uptime_ms().wrapping_sub(start);
        (time, longest) = (time + took, longest.max(took));
        // Without a slot there is nothing to remove.
        if machine.vm.remove_user_memory_region(slot).is_ok() {
            return Err("memory left a machine twice");
        }
    }
    anyos_std::println!("AVM TEST: {} times memory taken from a running guest, {} ms together, {} ms at most", ROUNDS, time, longest);
    Ok(())
}

/// The program gives its addresses back while the guest still uses the memory.
fn given_back(machine: &Machine) -> Result<()> {
    drop({
        let pages = Pages::filled(0x1111)?;
        show(machine, 41, pages.0 as u64)?;
        pages
    });
    let other = Pages::new(1 << 20)?;
    unsafe { core::ptr::write_bytes(other.0, 0xee, other.1) };
    unsafe { write_volatile(machine.ram.add(SEEN).cast::<u32>(), 0) };
    expect(machine, 0x1111)?;
    remove(machine, 41)
}

/// Memory of the graphics service, and memory of this program after that.
fn graphics(machine: &Machine) -> Result<()> {
    let instance = gpu_vulkan(vulkan::OPEN, 0, 0, 0, 0) as u32;
    if instance == 0 {
        anyos_std::println!("AVM TEST: no graphics service, its memory is not tested");
        return Ok(());
    }
    let mut number = 0u32;
    let memory = gpu_vulkan(vulkan::MAP, instance, PAGE as u64, &mut number as *mut u32 as u64, 0);
    let result = if memory == 0 {
        Err("no memory from the graphics service")
    } else {
        unsafe { write_volatile(memory as *mut u32, 0x2222) };
        show(machine, 42, memory).and_then(|()| expect(machine, 0x2222)).and_then(|()| {
            // It goes away while the guest still sees it.
            if gpu_vulkan(vulkan::FREE, instance, memory, number as u64, 0) != 1 {
                return Err("the graphics service keeps its memory");
            }
            unsafe { write_volatile(machine.ram.add(SEEN).cast::<u32>(), 0) };
            expect(machine, 0x2222)?;
            remove(machine, 42)
        })
    };
    let result = result.and_then(|()| {
        // Another piece stays while memory of this program follows.
        if gpu_vulkan(vulkan::MAP, instance, PAGE as u64, &mut number as *mut u32 as u64, 0) == 0 {
            return Err("no memory from the graphics service");
        }
        let pages = Pages::filled(0x3333)?;
        show(machine, 43, pages.0 as u64)?;
        expect(machine, 0x3333)?;
        remove(machine, 43)
    });
    gpu_vulkan(vulkan::CLOSE, instance, 0, 0, 0);
    if result.is_ok() {
        anyos_std::println!("AVM TEST: a guest used memory of the graphics service");
    }
    result
}

const PIECE: u64 = 64 << 20;
/// The most that one program gets without a Vulkan object.
const MOST: u64 = 2 << 30;

/// Above the numbers that the kernel has given to other pieces
const FIRST: u64 = 1 << 30;

fn piece(instance: u32, number: u32) -> u64 {
    gpu_vulkan(vulkan::NUMBERED, instance, PIECE, FIRST + number as u64, 0)
}

/// Takes pieces until the graphics service refuses. Returns their addresses.
fn take_all(instance: u32) -> Result<Vec<u64>> {
    let pieces: Vec<u64> = (1..=1 + (MOST / PIECE) as u32).map(|n| piece(instance, n)).take_while(|&at| at != 0).collect();
    match pieces.len() as u64 * PIECE {
        0 => Err("no memory from the graphics service"),
        bytes if bytes > MOST => Err("a program gets too much memory of the graphics service"),
        _ => Ok(pieces),
    }
}

/// One program cannot take all memory through the graphics service.
fn greedy() -> Result<()> {
    let instance = gpu_vulkan(vulkan::OPEN, 0, 0, 0, 0) as u32;
    if instance == 0 {
        return Ok(());
    }
    let before = free_pages();
    let mut pieces = take_all(instance)?;
    let give = |number: usize, at: u64| gpu_vulkan(vulkan::FREE, instance, at, FIRST + number as u64, 0) == 1;
    let other = Pages::new(PAGE)?;
    if give(1, other.0 as u64) || pieces.len() > 1 && give(1, pieces[1]) || piece(instance, 100) != 0 {
        return Err("memory of the graphics service is given back with a wrong address");
    }
    if !give(1, pieces[0]) {
        return Err("the graphics service keeps its memory");
    }
    pieces[0] = piece(instance, 1);
    if pieces[0] == 0 || piece(instance, 100) != 0 {
        return Err("the graphics service counts its memory wrongly");
    }
    // Also after the end of the instance
    gpu_vulkan(vulkan::CLOSE, instance, 0, 0, 0);
    if !pieces.iter().enumerate().all(|(i, &at)| give(i + 1, at)) {
        return Err("the graphics service keeps memory of a closed instance");
    }
    all_back(before)?;
    // A program that crashes with all of it
    let child = process::spawn("/System/bin/avm", "avm test hoard");
    // 0 and 1 are the ends of `main`.
    if child == u32::MAX || process::waitpid(child) < 2 {
        return Err("another program gets no memory of the graphics service");
    }
    all_back(before)?;
    let instance = gpu_vulkan(vulkan::OPEN, 0, 0, 0, 0) as u32;
    let again = take_all(instance)?;
    for (i, &at) in again.iter().enumerate() {
        gpu_vulkan(vulkan::FREE, instance, at, FIRST + i as u64 + 1, 0);
    }
    gpu_vulkan(vulkan::CLOSE, instance, 0, 0, 0);
    anyos_std::println!("AVM TEST: a program gets {} MiB of the graphics service and no more", pieces.len() as u64 * PIECE >> 20);
    if again.len() == pieces.len() { Ok(()) } else { Err("memory of a program that ended still counts") }
}

/// The other program, see `greedy`. Uses its memory and then crashes.
pub fn hoard() -> Result<()> {
    for at in take_all(gpu_vulkan(vulkan::OPEN, 0, 0, 0, 0) as u32)? {
        for page in (at..at + PIECE).step_by(1 << 20) {
            unsafe { write_volatile(page as *mut u32, 1) };
        }
    }
    unsafe { write_volatile(core::ptr::null_mut::<u32>(), 1) };
    Ok(())
}

/// Another program cannot take memory from this machine.
fn strangers(machine: &Machine) -> Result<()> {
    let pages = Pages::filled(0x5555)?;
    show(machine, 44, pages.0 as u64)?;
    expect(machine, 0x5555)?;
    let child = process::spawn("/System/bin/avm", &alloc::format!("avm test stranger {}", machine.vm.raw_handle()));
    if child == u32::MAX || process::waitpid(child) != 0 {
        return Err("another program changed the memory of a machine");
    }
    unsafe { write_volatile(machine.ram.add(SEEN).cast::<u32>(), 0) };
    expect(machine, 0x5555)?;
    remove(machine, 44)
}

/// The other program, see `strangers`. Succeeds if everything is refused.
pub fn stranger(handle: u64) -> Result<()> {
    let vm = AvmVm::from_raw_handle(handle);
    let pages = Pages::filled(0x6666)?;
    let region = AvmUserspaceMemoryRegion {
        slot: 45,
        flags: 0,
        guest_phys_addr: WINDOW + 0x1000,
        memory_size: PAGE as u64,
        userspace_addr: pages.0 as u64,
    };
    if vm.remove_user_memory_region(44).is_ok()
        || vm.remove_user_memory_region(0).is_ok()
        || vm.set_user_memory_region(&region).is_ok()
    {
        return Err("a program can change the machine of another one");
    }
    Ok(())
}

fn all_slots(machine: &Machine) -> Result<()> {
    let pages = Pages::new(SLOTS as usize * PAGE)?;
    let at = |slot: u32| (0x10_0000 + slot as u64 * PAGE as u64, pages.0 as u64 + slot as u64 * PAGE as u64);
    // The first one holds the memory of the guest.
    for slot in 1..SLOTS {
        if !place(machine, slot, at(slot).0, at(slot).1) {
            return Err("a machine has too few places for memory");
        }
    }
    if place(machine, SLOTS, at(0).0, at(0).1) || place(machine, 7, at(0).0, at(0).1) {
        return Err("a machine took more memory than it has places for");
    }
    for slot in 1..SLOTS {
        remove(machine, slot)?;
    }
    Ok(())
}
