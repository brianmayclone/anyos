//! NVMe (Non-Volatile Memory Express) storage driver.
//!
//! Every processor has its own pair of queues, as far as the drive offers
//! them, and answers arrive with an interrupt. A drive without that is asked
//! in a loop, as is every drive during boot.
//!
//! Tested with VirtualBox NVMe (`80EE:4E56`) and QEMU NVMe.

use crate::drivers::pci::{pci_config_read32, pci_config_write32, PciDevice};
#[cfg(target_arch = "x86_64")]
use crate::drivers::{pci_msi, pci_msix::Msix};
use crate::memory::address::{PhysAddr, VirtAddr};
use crate::memory::{physical, physmap, virtual_mem};
use crate::sync::{mutex::Mutex, spinlock::Spinlock};
use crate::task::scheduler;
use alloc::{boxed::Box, vec::Vec};
use core::sync::atomic::{fence, AtomicBool, AtomicPtr, AtomicU32, AtomicUsize, Ordering};

#[cfg(target_arch = "aarch64")]
mod arm;
#[cfg(target_arch = "aarch64")]
pub use arm::{check_secondary, init_and_register, probe};
mod queue;
mod ranges;
use queue::{Queue, LOST, SLOTS};
#[cfg(feature = "kunit")]
pub(crate) use ranges::test_ranges;

// ── NVMe Controller Registers ───────────────────────

const REG_CAP: u64 = 0x00; // Controller Capabilities (64-bit)
const REG_VS: u64 = 0x08; // Version
const REG_INTMS: u64 = 0x0C; // Interrupt Mask Set
const REG_INTMC: u64 = 0x10; // Interrupt Mask Clear
const REG_CC: u64 = 0x14; // Controller Configuration
const REG_CSTS: u64 = 0x1C; // Controller Status
const REG_AQA: u64 = 0x24; // Admin Queue Attributes
const REG_ASQ: u64 = 0x28; // Admin Submission Queue Base (64-bit)
const REG_ACQ: u64 = 0x30; // Admin Completion Queue Base (64-bit)

// CC register fields
const CC_EN: u32 = 1 << 0; // Enable
const CC_CSS_NVM: u32 = 0 << 4; // NVM Command Set
const CC_MPS_4K: u32 = 0 << 7; // Memory Page Size = 4 KiB (2^(12+0))
const CC_AMS_RR: u32 = 0 << 11; // Round Robin arbitration
const CC_IOSQES: u32 = 6 << 16; // I/O SQ entry size = 2^6 = 64 bytes
const CC_IOCQES: u32 = 4 << 20; // I/O CQ entry size = 2^4 = 16 bytes

// CSTS register fields
const CSTS_RDY: u32 = 1 << 0; // Ready

// Admin commands
const ADMIN_IDENTIFY: u8 = 0x06;
const ADMIN_CREATE_IO_CQ: u8 = 0x05;
const ADMIN_CREATE_IO_SQ: u8 = 0x01;
const ADMIN_SET_FEATURES: u8 = 0x09;

// NVM I/O commands
const NVM_CMD_READ: u8 = 0x02;
const NVM_CMD_WRITE: u8 = 0x01;


// ── Data Structures ─────────────────────────────────

/// NVMe Submission Queue Entry (64 bytes).
#[repr(C)]
#[derive(Clone, Copy)]
struct Command {
    opcode: u8,
    flags: u8,
    id: u16,
    nsid: u32,
    reserved: [u32; 2],
    metadata: u64,
    prp1: u64,
    prp2: u64,
    cdw10: u32,
    cdw11: u32,
    cdw12: u32,
    cdw13: u32,
    cdw14: u32,
    cdw15: u32,
}
const _: () = assert!(core::mem::size_of::<Command>() == 64);

impl Command {
    const fn zeroed() -> Self {
        Self {
            opcode: 0,
            flags: 0,
            id: 0,
            nsid: 0,
            reserved: [0; 2],
            metadata: 0,
            prp1: 0,
            prp2: 0,
            cdw10: 0,
            cdw11: 0,
            cdw12: 0,
            cdw13: 0,
            cdw14: 0,
            cdw15: 0,
        }
    }
    fn transfer(opcode: u8, lba: u64, sectors: u32) -> Self {
        Self {
            opcode,
            nsid: 1,
            cdw10: lba as u32,
            cdw11: (lba >> 32) as u32,
            cdw12: sectors - 1,
            ..Self::zeroed()
        }
    }
}

/// NVMe Completion Queue Entry (16 bytes).
#[repr(C)]
#[derive(Clone, Copy)]
struct Completion {
    result: u32, // Command-specific result
    reserved: u32,
    sq_head: u16, // SQ head pointer
    sq_id: u16,   // SQ identifier
    id: u16,      // Command ID
    status: u16,  // Status field (bit 0 = phase tag, bits 1-15 = status)
}

/// Queues for starting the drive and its other queues
struct Admin {
    commands: u64,
    answers: u64,
    tail: u16,
    head: u16,
    phase: bool,
}

enum Interrupts {
    /// Answers are looked for in a loop.
    None,
    /// One message for all queues
    Single,
    /// One for each queue
    #[cfg(target_arch = "x86_64")]
    Each(Msix),
    #[cfg(target_arch = "aarch64")]
    Table,
}

struct Drive {
    registers: u64,
    stride: u64,
    /// Number of the disk. The first drive is disk 0.
    disk: u8,
    sectors: u64,
    model: [u8; 40],
    /// Maximum number of 512-byte sectors per I/O command.
    max_sectors: u32,
    /// The drive keeps written data in memory that needs power.
    volatile_cache: bool,
    admin: Mutex<Admin>,
    interrupts: Spinlock<Interrupts>,
    queues: Vec<Queue>,
    /// How many of the queues the drive accepted
    used: AtomicUsize,
    ranges: ranges::Ranges,
    /// Memory for buffers that the drive cannot use directly
    bounce: Mutex<u64>,
    /// Takes requests
    alive: AtomicBool,
    /// Requests under way
    active: AtomicUsize,
    paused: AtomicBool,
    recovering: AtomicBool,
    /// Starts without a successful request since
    strikes: AtomicU32,
}

enum Failure {
    /// The drive refused it.
    Refused,
    /// The drive was silent and started again. Its commands are lost.
    Lost,
}

const MAX_DRIVES: usize = 4;
static DRIVES: [AtomicPtr<Drive>; MAX_DRIVES] = [const { AtomicPtr::new(core::ptr::null_mut()) }; MAX_DRIVES];

/// Drives stay for good.
fn drives() -> impl Iterator<Item = &'static Drive> {
    DRIVES.iter().filter_map(|d| unsafe { d.load(Ordering::Acquire).as_ref() })
}
fn drive(disk: u8) -> Option<&'static Drive> {
    drives().find(|d| d.disk == disk)
}
/// An NVMe drive has this disk number.
pub(crate) fn owns(disk: u8) -> bool {
    drive(disk).is_some()
}

// Queue size (entries)
const ADMIN_QUEUE_SIZE: u16 = 16;
const IO_QUEUE_SIZE: u16 = 64;
const MAX_QUEUES: usize = 8;
/// Vectors are few. Further drives leave them to other devices.
const QUEUES_OF_FURTHER_DRIVES: usize = 2;

// Bounce buffer: 128 KiB (256 sectors of 512 bytes)
const BOUNCE_SECTORS: u32 = 256;
const BOUNCE_PAGES: usize = BOUNCE_SECTORS as usize / 8;
const PRP_LIST_ENTRIES: usize = 512; // one 4 KiB page of u64 PRP entries
/// A long transfer is split into commands that the drive works on side by side.
const COMMAND_SECTORS: u32 = 128;
const COMMANDS_AT_ONCE: usize = 8;
// CDW12.NLB is a 16-bit zero-based block count.
const MAX_COMMAND_SECTORS: u32 = 65536;

/// MDTS is measured in units of the controller's minimum memory page
/// size (CAP.MPSMIN), even when the configured page size is different.
fn max_transfer_sectors(mdts: u8, mpsmin: u8) -> u32 {
    if mdts == 0 {
        return MAX_COMMAND_SECTORS;
    }
    // All registered namespaces use 512-byte sectors: 2^(12 + MPSMIN)
    // bytes per minimum memory page gives 2^(3 + MPSMIN) sectors.
    1u32.checked_shl(3 + u32::from(mpsmin) + u32::from(mdts))
        .unwrap_or(u32::MAX)
        .min(MAX_COMMAND_SECTORS)
}

/// Time in units of 100 ns. Runs on with interrupts off, unlike the tick counter.
fn now() -> u64 {
    crate::arch::hal::timer_elapsed_100ns()
}
const MS: u64 = 10_000;
/// A drive may take seconds after long writes or when it leaves a power state.
/// Other systems wait just as long.
const IO_TIMEOUT: u64 = 30_000 * MS;
/// Most answers come within this time. Sleeping would take longer.
const SPIN: u64 = 200; // 20 us

/// Let others run while this thread waits for one of them.
fn pause(attempts: &mut u32) {
    if scheduler::current_tid() > 0 && crate::arch::hal::interrupts_enabled() {
        scheduler::contention_backoff(attempts);
    } else {
        spin();
    }
}

/// Without interrupts this processor still has to answer the others, which may
/// wait for it before they release what is missing here.
fn spin() {
    #[cfg(target_arch = "x86_64")]
    if !crate::arch::hal::interrupts_enabled() {
        crate::arch::x86::smp::poll_tlb_shootdown();
    }
    core::hint::spin_loop();
}

/// The controller publishes a slot by flipping its phase bit. A volatile
/// struct read can load the previous command ID before seeing the new phase.
unsafe fn read_completion(slot: *const Completion, phase: bool) -> Option<Completion> {
    let status = core::ptr::read_volatile(core::ptr::addr_of!((*slot).status));
    if (status & 1 != 0) != phase {
        return None;
    }
    #[cfg(target_arch = "aarch64")]
    arm::after_read();
    fence(Ordering::Acquire);
    Some(core::ptr::read_volatile(slot))
}

// ── Starting and stopping ───────────────────────────

impl Drive {
    fn read32(&self, at: u64) -> u32 {
        unsafe { ((self.registers + at) as *const u32).read_volatile() }
    }
    fn write32(&self, at: u64, value: u32) {
        #[cfg(target_arch = "aarch64")]
        arm::before_mmio();
        unsafe { ((self.registers + at) as *mut u32).write_volatile(value) }
    }
    // NVMe allows 64-bit registers to be used as two of 32 bits.
    fn read64(&self, at: u64) -> u64 {
        u64::from(self.read32(at)) | u64::from(self.read32(at + 4)) << 32
    }
    fn write64(&self, at: u64, value: u64) {
        self.write32(at, value as u32);
        self.write32(at + 4, (value >> 32) as u32);
    }
    fn queues(&self) -> &[Queue] {
        &self.queues[..self.used.load(Ordering::Acquire)]
    }

    /// Wait until the controller runs or stands, as long as it asks for.
    fn ready(&self, want: bool) -> bool {
        let limit = ((self.read64(REG_CAP) >> 24 & 0xFF) * 500).max(1000) * MS;
        let start = now();
        while (self.read32(REG_CSTS) & CSTS_RDY != 0) != want {
            if now().wrapping_sub(start) >= limit {
                return false;
            }
            core::hint::spin_loop();
        }
        #[cfg(target_arch = "aarch64")]
        arm::after_read();
        true
    }
    fn halt(&self) -> bool {
        let config = self.read32(REG_CC);
        if config & CC_EN != 0 {
            self.write32(REG_CC, config & !CC_EN);
        }
        // Until then the drive may use the memory of the queues.
        self.ready(false)
    }

    /// Reset the controller and give it empty queues.
    fn start(&self) -> bool {
        if !self.halt() {
            return false;
        }
        {
            let mut admin = self.admin.lock();
            for page in [admin.commands, admin.answers] {
                unsafe { core::ptr::write_bytes(physmap::ptr::<u8>(page), 0, 4096) };
            }
            (admin.tail, admin.head, admin.phase) = (0, 0, true);
            fence(Ordering::SeqCst);
            // The mask registers are not for drives with a message table.
            match &*self.interrupts.lock() {
                Interrupts::None => self.write32(REG_INTMS, u32::MAX),
                #[cfg(target_arch = "aarch64")]
                Interrupts::Single => self.write32(REG_INTMS, u32::MAX),
                #[cfg(target_arch = "x86_64")]
                Interrupts::Single => self.write32(REG_INTMC, u32::MAX),
                #[cfg(target_arch = "x86_64")]
                Interrupts::Each(_) => {}
                #[cfg(target_arch = "aarch64")]
                Interrupts::Table => {}
            }
            self.write32(REG_AQA, u32::from(ADMIN_QUEUE_SIZE - 1) << 16 | u32::from(ADMIN_QUEUE_SIZE - 1));
            self.write64(REG_ASQ, admin.commands);
            self.write64(REG_ACQ, admin.answers);
        }
        self.write32(REG_CC, CC_EN | CC_CSS_NVM | CC_MPS_4K | CC_AMS_RR | CC_IOSQES | CC_IOCQES);
        self.ready(true)
    }

    fn admin(&self, mut command: Command) -> Option<Completion> {
        let mut admin = self.admin.lock();
        command.id = admin.tail;
        let bell = |head: u16, value| self.write32(0x1000 + u64::from(head) * self.stride, u32::from(value));
        unsafe {
            physmap::ptr::<Command>(admin.commands + u64::from(admin.tail) * 64).write_volatile(command);
        }
        admin.tail = (admin.tail + 1) % ADMIN_QUEUE_SIZE;
        fence(Ordering::SeqCst);
        bell(0, admin.tail);
        let start = now();
        loop {
            let at = physmap::ptr::<Completion>(admin.answers + u64::from(admin.head) * 16);
            if let Some(answer) = unsafe { read_completion(at, admin.phase) } {
                admin.head = (admin.head + 1) % ADMIN_QUEUE_SIZE;
                if admin.head == 0 {
                    admin.phase = !admin.phase;
                }
                bell(1, admin.head);
                return (answer.status >> 1 == 0).then_some(answer);
            }
            if now().wrapping_sub(start) >= 5000 * MS {
                crate::serial_println!("NVMe: no answer to command {:#x}", command.opcode);
                return None;
            }
            core::hint::spin_loop();
        }
    }

    /// The drive forgets its queues with every start.
    fn create_queues(&self) -> bool {
        let wanted = self.queues.len() as u32 - 1;
        let granted = self
            .admin(Command {
                opcode: ADMIN_SET_FEATURES,
                cdw10: 7, // Number of Queues
                cdw11: wanted << 16 | wanted,
                ..Command::zeroed()
            })
            .map_or(0, |a| (a.result & 0xFFFF).min(a.result >> 16)) as usize
            + 1;
        let (each, any) = match &*self.interrupts.lock() {
            Interrupts::None => (0, false),
            Interrupts::Single => (0, true),
            #[cfg(target_arch = "x86_64")]
            Interrupts::Each(msix) => (msix.vectors().count(), true),
            #[cfg(target_arch = "aarch64")]
            Interrupts::Table => (1, true),
        };
        let mut used = 0;
        for (i, queue) in self.queues.iter().enumerate().take(granted) {
            queue.reset();
            let size = u32::from(queue.entries - 1) << 16 | u32::from(queue.id);
            let vector = if each > 0 { i % each } else { 0 } as u32;
            // The completion queue comes first. The other one names it.
            let answers = Command {
                opcode: ADMIN_CREATE_IO_CQ,
                prp1: queue.answers,
                cdw10: size,
                cdw11: vector << 16 | u32::from(any) << 1 | 1, // contiguous
                ..Command::zeroed()
            };
            let commands = Command {
                opcode: ADMIN_CREATE_IO_SQ,
                prp1: queue.commands,
                cdw10: size,
                cdw11: u32::from(queue.id) << 16 | 1,
                ..Command::zeroed()
            };
            if self.admin(answers).is_none() || self.admin(commands).is_none() {
                break;
            }
            queue.interrupts.store(any, Ordering::Relaxed);
            queue.open();
            used += 1;
        }
        if used > 0 {
            self.used.store(used, Ordering::Release);
            #[cfg(target_arch = "aarch64")]
            if matches!(*self.interrupts.lock(), Interrupts::Single) {
                self.write32(REG_INTMC, 1);
            }
        }
        used > 0
    }

    /// Ask for interrupts. The drive must stand or have no queues yet.
    #[cfg(target_arch = "x86_64")]
    fn enable_interrupts(&'static self, pci: &PciDevice) {
        let found = if let Some(msix) = Msix::new(pci, self.queues.len(), interrupt) {
            let count = msix.vectors().count();
            for (i, vector) in msix.vectors().enumerate() {
                // Queues share a vector if there are fewer.
                let queue = if count == self.queues.len() { i as u32 } else { u32::MAX };
                listen(vector, self, queue);
            }
            Interrupts::Each(msix)
        } else if let Some(vector) = pci_msi::enable_msi(pci) {
            pci_msi::register_msi_handler(vector, interrupt);
            listen(vector, self, u32::MAX);
            self.write32(REG_INTMC, u32::MAX);
            Interrupts::Single
        } else {
            return;
        };
        *self.interrupts.lock() = found;
    }

    /// Tell the drive that its power goes.
    fn power_down(&self) -> bool {
        if !self.alive.load(Ordering::Acquire) {
            return true;
        }
        if (cfg!(target_arch = "aarch64") || self.volatile_cache) && self.flush().is_err() {
            return false;
        }
        #[cfg(target_arch = "aarch64")]
        self.mask_before_close();
        for queue in &self.queues {
            queue.close();
        }
        let config = self.read32(REG_CC);
        self.write32(REG_CC, config & !(3 << 14) | 1 << 14);
        let start = now();
        while self.read32(REG_CSTS) >> 2 & 3 != 2 {
            if now() - start > 10_000 * MS {
                crate::serial_println!("NVMe: the drive did not confirm the shutdown");
                break;
            }
            core::hint::spin_loop();
        }
        true
    }

    /// The drive could still write to memory that its commands name. Stop it
    /// before anybody uses that memory again. After a fresh start it gets the
    /// requests once more.
    fn recover(&self, queue: &Queue, mask: u32) {
        let mut attempts = 0;
        while self.recovering.swap(true, Ordering::AcqRel) {
            pause(&mut attempts);
        }
        if queue.ended(mask) == 0 {
            #[cfg(target_arch = "aarch64")]
            self.mask_before_close();
            for queue in &self.queues {
                queue.close();
            }
            let again = self.strikes.fetch_add(1, Ordering::AcqRel) == 0;
            if !self.halt() {
                crate::serial_println!("NVMe: the drive does not stop");
            }
            for queue in &self.queues {
                queue.lose_all();
            }
            let back = again && self.start() && self.create_queues();
            if !back {
                self.alive.store(false, Ordering::Release);
                self.halt();
            }
            let what = if back { "restarted" } else { "stopped" };
            crate::serial_println!("NVMe: no answer for {} s, drive {}", IO_TIMEOUT / MS / 1000, what);
        }
        self.recovering.store(false, Ordering::Release);
    }
}

// ── Interrupts ──────────────────────────────────────

struct Listener {
    drive: AtomicPtr<Drive>,
    /// `u32::MAX` stands for all.
    queue: AtomicU32,
}
static LISTENERS: [Listener; 256] =
    [const { Listener { drive: AtomicPtr::new(core::ptr::null_mut()), queue: AtomicU32::new(0) } }; 256];

fn listen(vector: u8, drive: &'static Drive, queue: u32) {
    let listener = &LISTENERS[usize::from(vector)];
    listener.queue.store(queue, Ordering::Relaxed);
    listener.drive.store(drive as *const Drive as *mut Drive, Ordering::Release);
}
fn interrupt(vector: u8) {
    let listener = &LISTENERS[usize::from(vector)];
    let Some(drive) = (unsafe { listener.drive.load(Ordering::Acquire).as_ref() }) else { return };
    match drive.queues().get(listener.queue.load(Ordering::Relaxed) as usize) {
        Some(queue) => queue.interrupted(),
        None => drive.queues().iter().for_each(Queue::interrupted),
    }
}
/// All processors run now. Each gets the answers to its own requests.
pub(crate) fn spread_interrupts() {
    for drive in drives() {
        #[cfg(target_arch = "x86_64")]
        if let Interrupts::Each(msix) = &mut *drive.interrupts.lock() {
            msix.spread(crate::arch::x86::smp::lapic_id_for_cpu);
        }
        let how = match &*drive.interrupts.lock() {
            Interrupts::None => "no interrupts",
            Interrupts::Single => "one interrupt",
            #[cfg(target_arch = "x86_64")]
            Interrupts::Each(_) => "an interrupt each",
            #[cfg(target_arch = "aarch64")]
            Interrupts::Table => "one MSI-X interrupt",
        };
        crate::serial_println!("NVMe: disk {}: {} queues, {}", drive.disk, drive.queues().len(), how);
    }
}

// ── Memory of a request ─────────────────────────────

/// PRP1 allows an offset within the first page, but its low two bits
/// must be zero. Unaligned buffers must use the aligned bounce buffer.
fn direct_prp1(start: usize) -> Option<u64> {
    virtual_mem::virt_to_phys(VirtAddr::new(start as u64)).filter(|phys| phys & 3 == 0)
}

unsafe fn set_pages(
    cmd: &mut Command,
    ptr: *const u8,
    byte_count: usize,
    list_phys: u64,
) -> bool {
    if byte_count == 0 {
        return false;
    }

    let start = ptr as usize;
    let first_phys = match direct_prp1(start) {
        Some(phys) => phys,
        None => return false,
    };

    cmd.prp1 = first_phys;
    cmd.prp2 = 0;

    let first_page_left = 4096 - (start & 0xFFF);
    if byte_count <= first_page_left {
        return true;
    }

    let mut remaining = byte_count - first_page_left;
    let mut virt = start + first_page_left;
    let pages_after_first = (remaining + 4095) / 4096;
    if pages_after_first == 0 {
        return true;
    }
    if pages_after_first > PRP_LIST_ENTRIES {
        return false;
    }

    let second_phys = match virtual_mem::virt_to_phys(VirtAddr::new(virt as u64)) {
        Some(phys) => phys,
        None => return false,
    };
    if pages_after_first == 1 {
        cmd.prp2 = second_phys;
        return true;
    }

    let list = physmap::ptr::<u64>(list_phys);
    core::ptr::write_bytes(list, 0, PRP_LIST_ENTRIES);
    core::ptr::write_volatile(list, second_phys);
    remaining = remaining.saturating_sub(4096);
    virt += 4096;

    let mut idx = 1usize;
    while remaining > 0 {
        if idx >= PRP_LIST_ENTRIES {
            return false;
        }
        let phys = match virtual_mem::virt_to_phys(VirtAddr::new(virt as u64)) {
            Some(phys) => phys,
            None => return false,
        };
        core::ptr::write_volatile(list.add(idx), phys);
        idx += 1;
        let step = remaining.min(4096);
        remaining -= step;
        virt += step;
    }

    cmd.prp2 = list_phys;
    true
}

fn direct_prps_mappable(ptr: *const u8, byte_count: usize) -> bool {
    if byte_count == 0 {
        return false;
    }

    let start = ptr as usize;
    if direct_prp1(start).is_none() {
        return false;
    }

    let first_page_left = 4096 - (start & 0xFFF);
    if byte_count <= first_page_left {
        return true;
    }

    let pages_after_first = (byte_count - first_page_left + 4095) / 4096;
    if pages_after_first > PRP_LIST_ENTRIES {
        return false;
    }

    let mut remaining = byte_count - first_page_left;
    let mut virt = start + first_page_left;
    while remaining > 0 {
        if virtual_mem::virt_to_phys(VirtAddr::new(virt as u64)).is_none() {
            return false;
        }
        let step = remaining.min(4096);
        remaining -= step;
        virt += step;
    }

    true
}

#[cfg(feature = "kunit")]
pub(crate) fn test_prp_alignment(ctx: &mut crate::kunit::TestContext) {
    let buffer = [0u32; 130];
    for offset in 0..8 {
        let ptr = unsafe { buffer.as_ptr().cast::<u8>().add(offset) };
        let aligned = offset % 4 == 0;
        ctx.expect_eq(
            direct_prps_mappable(ptr, 512),
            aligned,
            "direct preflight requires DWORD alignment",
        );
        let mut cmd = Command::zeroed();
        ctx.expect_eq(
            unsafe { set_pages(&mut cmd, ptr, 512, 0) },
            aligned,
            "direct PRP construction requires DWORD alignment",
        );
        if aligned {
            ctx.expect_eq(cmd.prp1 & 3, 0, "PRP1 reserved low bits are zero");
        }
    }
}

// ── Requests ────────────────────────────────────────

/// A request under way. The drive does not go to sleep meanwhile.
struct Active<'a>(&'a Drive);
impl Drop for Active<'_> {
    fn drop(&mut self) {
        self.0.active.fetch_sub(1, Ordering::AcqRel);
    }
}

impl Drive {
    fn enter(&self) -> Active<'_> {
        let mut attempts = 0;
        loop {
            self.active.fetch_add(1, Ordering::SeqCst);
            let active = Active(self);
            if !self.paused.load(Ordering::SeqCst) {
                return active;
            }
            drop(active);
            pause(&mut attempts);
        }
    }

    /// Wait until one of the commands has ended.
    fn wait(&self, queue: &Queue, mask: u32) {
        let mut start = now();
        let sleeps = scheduler::current_tid() > 0 && crate::arch::hal::interrupts_enabled();
        let mut round = 0u32;
        while queue.ended(mask) == 0 {
            queue.reap(false);
            if queue.ended(mask) != 0 {
                break;
            }
            let waited = now().wrapping_sub(start);
            if waited >= IO_TIMEOUT {
                self.recover(queue, mask);
                start = now();
            } else if waited < SPIN || !sleeps {
                spin();
            } else if queue.interrupts.load(Ordering::Relaxed) {
                queue.sleep(mask);
            } else {
                round += 1;
                if round % 256 == 0 {
                    scheduler::schedule();
                } else {
                    core::hint::spin_loop();
                }
            }
        }
    }

    /// Run commands until `next` has no more. It gets the page for the list of
    /// memory pages. A `None` inside means that the memory is unusable.
    fn run(&self, mut next: impl FnMut(u64) -> Option<Option<Command>>) -> Result<(), Failure> {
        let queue = &self.queues()[crate::arch::hal::cpu_id() % self.queues().len()];
        let (mut busy, mut more, mut attempts) = (0u32, true, 0);
        let mut outcome = Ok(());
        // After an error nothing new starts, but every command has to end,
        // because the drive uses the memory of the caller until then.
        loop {
            let mut batch = [(0usize, Command::zeroed()); COMMANDS_AT_ONCE];
            let mut count = 0;
            while more && outcome.is_ok() && busy.count_ones() as usize + count < COMMANDS_AT_ONCE {
                let Some(slot) = queue.claim() else { break };
                match next(queue.list(slot)) {
                    Some(Some(command)) => {
                        batch[count] = (slot, command);
                        count += 1;
                    }
                    end => {
                        queue.release(slot);
                        more = false;
                        if end.is_some() {
                            outcome = Err(Failure::Refused);
                        }
                    }
                }
            }
            if count > 0 {
                queue.push(&batch[..count]);
                busy = batch[..count].iter().fold(busy, |all, (slot, _)| all | 1 << slot);
            }
            if busy == 0 {
                if !more || outcome.is_err() {
                    return outcome;
                }
                // Other threads use all slots.
                queue.reap(false);
                pause(&mut attempts);
                continue;
            }
            // With nothing left to start, only the last command matters.
            let last = 1 << (31 - busy.leading_zeros());
            self.wait(queue, if more { busy } else { last });
            let ended = queue.ended(busy);
            for slot in (0..SLOTS).filter(|s| ended & 1 << s != 0) {
                match queue.result(slot) {
                    0 => {}
                    LOST => outcome = Err(Failure::Lost),
                    status => {
                        crate::serial_verbose_println!("NVMe: I/O error, status={:#06x}", status);
                        if outcome.is_ok() {
                            outcome = Err(Failure::Refused);
                        }
                    }
                }
                queue.release(slot);
            }
            busy &= !ended;
        }
    }

    fn flush(&self) -> Result<(), Failure> {
        let mut command = Some(Command { nsid: 1, ..Command::zeroed() }); // opcode 0 is Flush
        self.run(|_| command.take().map(Some))
    }

    /// Run a request again if the drive had to be started again meanwhile. That
    /// may have been because of another one, so a few times. A drive that
    /// stays silent is stopped long before.
    fn with_retry(&self, mut run: impl FnMut() -> Result<(), Failure>) -> bool {
        for _ in 0..5 {
            if !self.alive.load(Ordering::Acquire) {
                return false;
            }
            match run() {
                Ok(()) => {
                    if self.strikes.load(Ordering::Relaxed) != 0 {
                        self.strikes.store(0, Ordering::Release);
                    }
                    return true;
                }
                Err(Failure::Refused) => return false,
                Err(Failure::Lost) => {
                    // Until then the queues refuse every command.
                    let mut attempts = 0;
                    while self.recovering.load(Ordering::Acquire) {
                        pause(&mut attempts);
                    }
                }
            }
        }
        crate::serial_println!("NVMe: a request failed after several starts of the drive");
        false
    }

    /// The drive uses the memory of the caller.
    fn direct(&self, opcode: u8, lba: u64, count: u32, buffer: *const u8) -> Result<(), Failure> {
        let step = COMMAND_SECTORS.min(self.max_sectors);
        let mut done = 0;
        self.run(|list| {
            if done == count {
                return None;
            }
            let sectors = (count - done).min(step);
            let mut command = Command::transfer(opcode, lba + u64::from(done), sectors);
            let at = unsafe { buffer.add(done as usize * 512) };
            if !unsafe { set_pages(&mut command, at, sectors as usize * 512, list) } {
                return Some(None);
            }
            done += sectors;
            Some(Some(command))
        })
    }

    /// Unusual memory goes through a buffer of the driver.
    fn bounced(
        &self, opcode: u8, lba: u64, count: u32, mut copy: impl FnMut(usize, &mut [u8], bool),
    ) -> Result<(), Failure> {
        let bounce = self.bounce.lock();
        let buffer = physmap::ptr::<u8>(*bounce);
        let mut done = 0;
        while done < count {
            let sectors = (count - done).min(BOUNCE_SECTORS);
            let part = unsafe { core::slice::from_raw_parts_mut(buffer, sectors as usize * 512) };
            if opcode == NVM_CMD_WRITE {
                copy(done as usize * 512, part, true);
            }
            self.direct(opcode, lba + u64::from(done), sectors, buffer)?;
            if opcode == NVM_CMD_READ {
                copy(done as usize * 512, part, false);
            }
            done += sectors;
        }
        Ok(())
    }
}

fn mappable(buffer: *const u8, count: u32) -> bool {
    let step = COMMAND_SECTORS;
    (0..count).step_by(step as usize).all(|done| {
        direct_prps_mappable(unsafe { buffer.add(done as usize * 512) }, (count - done).min(step) as usize * 512)
    })
}

/// Move written data from the memory of the drive to its flash.
pub(crate) fn flush(disk: u8) -> bool {
    let Some(drive) = drive(disk) else { return false };
    let _active = drive.enter();
    // A reset can discard volatile writes. Never report a lost Flush as
    // successful merely because a second Flush after the reset succeeds.
    #[cfg(target_arch = "aarch64")]
    return drive.alive.load(Ordering::Acquire) && drive.flush().is_ok();
    #[cfg(target_arch = "x86_64")]
    drive.with_retry(|| if drive.volatile_cache { drive.flush() } else { Ok(()) })
}

/// Read sectors from the first drive.
pub fn read_sectors(lba: u32, count: u32, buf: &mut [u8]) -> bool {
    read_disk(0, lba, count, buf)
}
fn read_disk(disk: u8, lba: u32, count: u32, buf: &mut [u8]) -> bool {
    let Some(drive) = drive(disk).filter(|_| buf.len() / 512 >= count as usize) else { return false };
    if count == 0 {
        return true;
    }
    let lba = u64::from(lba);
    let direct = mappable(buf.as_ptr(), count);
    let _active = drive.enter();
    let _range = drive.ranges.claim(lba, count, false);
    drive.with_retry(|| {
        if direct {
            drive.direct(NVM_CMD_READ, lba, count, buf.as_mut_ptr())
        } else {
            drive.bounced(NVM_CMD_READ, lba, count, |at, part, _| buf[at..at + part.len()].copy_from_slice(part))
        }
    })
}

/// Write sectors to the first drive.
pub fn write_sectors(lba: u32, count: u32, buf: &[u8]) -> bool {
    write_disk(0, lba, count, buf)
}
fn write_disk(disk: u8, lba: u32, count: u32, buf: &[u8]) -> bool {
    let Some(drive) = drive(disk).filter(|_| buf.len() / 512 >= count as usize) else { return false };
    if count == 0 {
        return true;
    }
    let lba = u64::from(lba);
    let direct = mappable(buf.as_ptr(), count);
    let _active = drive.enter();
    let _range = drive.ranges.claim(lba, count, true);
    drive.with_retry(|| {
        if direct {
            drive.direct(NVM_CMD_WRITE, lba, count, buf.as_ptr())
        } else {
            drive.bounced(NVM_CMD_WRITE, lba, count, |at, part, _| part.copy_from_slice(&buf[at..at + part.len()]))
        }
    })
}

/// Write several runs, none of which overlap, with as many commands at once as
/// one request may have. True if all of them are written.
///
/// This holds the ranges of all runs at once. Two callers cannot wait for each
/// other only because every caller claims them from the lowest sector up.
pub(super) fn write_runs(disk: u8, runs: &[(u32, &[u8])]) -> bool {
    let Some(drive) = drive(disk) else { return false };
    debug_assert!(runs.windows(2).all(|pair| {
        u64::from(pair[0].0) + (pair[0].1.len() / 512) as u64 <= u64::from(pair[1].0)
    }));
    if !runs.iter().all(|(_, data)| mappable(data.as_ptr(), (data.len() / 512) as u32)) {
        return runs.iter().all(|(lba, data)| write_disk(disk, *lba, (data.len() / 512) as u32, data));
    }
    let _active = drive.enter();
    let _ranges: Vec<_> = runs.iter()
        .map(|(lba, data)| drive.ranges.claim(u64::from(*lba), (data.len() / 512) as u32, true)).collect();
    let step = COMMAND_SECTORS.min(drive.max_sectors) as usize * 512;
    drive.with_retry(|| {
        let mut parts = runs.iter().flat_map(|(lba, data)| {
            data.chunks(step).enumerate().map(move |(n, part)| (u64::from(*lba) + (n * step / 512) as u64, part))
        });
        drive.run(|list| {
            let (lba, part) = parts.next()?;
            let mut command = Command::transfer(NVM_CMD_WRITE, lba, (part.len() / 512) as u32);
            Some(unsafe { set_pages(&mut command, part.as_ptr(), part.len(), list) }.then_some(command))
        })
    })
}

// ── Sleep ───────────────────────────────────────────

/// Keep requests away from all drives and wait for those under way. Gives up
/// after `limit_ms`. The caller holds the I/O lock.
pub(super) fn pause_requests(limit_ms: Option<u64>) -> bool {
    drives().for_each(|d| d.paused.store(true, Ordering::SeqCst));
    let start = now();
    let mut attempts = 0;
    while drives().any(|d| d.active.load(Ordering::SeqCst) != 0) {
        if limit_ms.is_some_and(|ms| now().wrapping_sub(start) > ms * MS) {
            resume_requests();
            return false;
        }
        pause(&mut attempts);
    }
    true
}
pub(super) fn resume_requests() {
    drives().for_each(|d| d.paused.store(false, Ordering::SeqCst));
}

pub(crate) fn stop() -> bool {
    drives().all(Drive::power_down)
}
pub(crate) fn start() {
    #[cfg(target_arch = "x86_64")]
    super::vmd::resume();
    for drive in drives().filter(|d| d.alive.load(Ordering::Acquire)) {
        #[cfg(target_arch = "x86_64")]
        if let Interrupts::Each(msix) = &*drive.interrupts.lock() {
            msix.program();
        }
        if !(drive.start() && drive.create_queues()) {
            drive.alive.store(false, Ordering::Release);
            crate::serial_println!("NVMe: the drive did not come back");
        }
    }
}

// ── Init ────────────────────────────────────────────

/// Initialize NVMe controller from PCI probe. Called by HAL.
#[cfg(target_arch = "x86_64")]
pub fn init_and_register(pci: &PciDevice) {
    // BAR0 = MMIO registers
    let bar0 = pci.bars[0];
    if bar0 & 1 != 0 {
        crate::serial_println!("NVMe: BAR0 is I/O port (expected MMIO)");
        return;
    }
    let high = if bar0 & 6 == 4 { u64::from(pci.bars[1]) << 32 } else { 0 };
    let registers = high | u64::from(bar0 & !0xF);
    if registers == 0 {
        crate::serial_println!("NVMe: BAR0 is zero, cannot initialize");
        return;
    }
    // Enable PCI bus mastering + memory
    let cmd = pci_config_read32(pci.bus, pci.device, pci.function, 0x04);
    pci_config_write32(pci.bus, pci.device, pci.function, 0x04, cmd | 0x06);
    attach_with(registers, Some(pci));
}

/// Start the drive whose registers are at this address. The device decodes
/// memory and may use it already. Behind such a controller the interrupts of
/// the drive are out of reach.
#[cfg(target_arch = "x86_64")]
pub(super) fn attach(registers: u64) {
    attach_with(registers, None);
}

#[cfg(target_arch = "x86_64")]
fn attach_with(registers: u64, pci: Option<&PciDevice>) {
    if let Err(why) = try_attach(registers, pci) {
        crate::serial_println!("NVMe: {}", why);
    }
}

fn try_attach(phys: u64, pci: Option<&PciDevice>) -> Result<(), &'static str> {
    let place = DRIVES.iter().position(|d| d.load(Ordering::Acquire).is_null()).ok_or("too many drives")?;
    #[cfg(target_arch = "x86_64")]
    let map = |pages| virtual_mem::map_mmio(PhysAddr::new(phys), pages).map(|v| v.as_u64()).ok_or("no room for registers");
    #[cfg(target_arch = "aarch64")]
    let map = |pages| {
        let p = pci.ok_or("no PCI function")?;
        crate::drivers::pci::arm::map_registers(p, phys, pages).ok_or("registers outside BAR0")
    };
    let first = map(1)?;
    let cap = {
        let word = |at| u64::from(unsafe { ((first + at) as *const u32).read_volatile() });
        word(REG_CAP) | word(REG_CAP + 4) << 32
    };
    let stride = 4u64 << (cap >> 32 & 0xF);
    let entries = ((cap & 0xFFFF) as u32 + 1).min(u32::from(IO_QUEUE_SIZE)) as u16;
    let most = if place == 0 { MAX_QUEUES } else { QUEUES_OF_FURTHER_DRIVES };
    #[cfg(target_arch = "x86_64")]
    let wanted = (crate::arch::x86::smp::expected_cpus().min(most)).max(1);
    #[cfg(target_arch = "aarch64")]
    let wanted = crate::arch::hal::cpu_count().clamp(1, most);
    #[cfg(target_arch = "aarch64")]
    if cap == u64::MAX || entries < ADMIN_QUEUE_SIZE || cap >> 48 & 0xf != 0 {
        return Err("unsupported queue size or minimum page size");
    }
    let registers = map((0x1000 + (2 * wanted as u64 + 2) * stride).div_ceil(4096) as usize)?;

    let page = || physical::alloc_frame().map(|p| p.as_u64()).ok_or("no memory");
    let mut queues = Vec::new();
    for i in 0..wanted {
        match Queue::new(i as u16 + 1, entries, registers + 0x1000, stride) {
            Some(queue) => queues.push(queue),
            None => break,
        }
    }
    if queues.is_empty() {
        return Err("no memory");
    }
    let mut drive = Drive {
        registers,
        stride,
        disk: 0,
        sectors: 0,
        model: [0; 40],
        max_sectors: MAX_COMMAND_SECTORS,
        volatile_cache: true,
        admin: Mutex::new(Admin { commands: page()?, answers: page()?, tail: 0, head: 0, phase: true }),
        interrupts: Spinlock::new(Interrupts::None),
        queues,
        used: AtomicUsize::new(0),
        ranges: ranges::Ranges::new(),
        bounce: Mutex::new(physical::alloc_contiguous(BOUNCE_PAGES).ok_or("no memory")?.as_u64()),
        alive: AtomicBool::new(true),
        active: AtomicUsize::new(0),
        paused: AtomicBool::new(false),
        recovering: AtomicBool::new(false),
        strikes: AtomicU32::new(0),
    };
    if !drive.start() {
        return Err("controller failed to become ready");
    }

    let answer = page()?;
    let bytes = physmap::ptr::<u8>(answer);
    let identify = |drive: &Drive, nsid, what| {
        unsafe { core::ptr::write_bytes(bytes, 0, 4096) };
        drive.admin(Command { opcode: ADMIN_IDENTIFY, nsid, prp1: answer, cdw10: what, ..Command::zeroed() })
    };
    let read = |at: usize| unsafe { bytes.add(at).read_volatile() };
    identify(&drive, 0, 1).ok_or("Identify Controller failed")?;
    for (i, c) in drive.model.iter_mut().enumerate() {
        *c = read(24 + i);
    }
    for c in drive.model.iter_mut().rev().take_while(|c| matches!(**c, 0 | b' ')) {
        *c = 0;
    }
    drive.volatile_cache = read(525) & 1 != 0;
    drive.max_sectors = max_transfer_sectors(read(77), (cap >> 48 & 0xF) as u8);

    identify(&drive, 1, 0).ok_or("Identify Namespace 1 failed")?;
    let number = |at: usize, len: usize| (0..len).fold(0, |n, i| n | u64::from(read(at + i)) << (8 * i));
    drive.sectors = number(0, 8);
    let format = read(26);
    let shape = number(128 + usize::from(format & 0xF) * 4, 4);
    physical::free_frame(PhysAddr::new(answer));
    // Every block and partition API currently addresses 512-byte sectors.
    // Never use a 4Kn namespace with 512-byte offsets or metadata buffers.
    if drive.sectors == 0 || shape >> 16 & 0xFF != 9 || shape & 0xFFFF != 0 || format & 0x60 != 0 {
        return Err("unsupported namespace geometry");
    }
    #[cfg(target_arch = "aarch64")]
    if crate::drivers::arm::blk::capacity() != 0 {
        // The controller slot is independent of the block-device number.
        // ARM probes this controller after registering the MMIO boot disk.
        drive.disk = (1..12).find(|&id| {
            super::blockdev::find_device(id, None).is_none() && !super::has_io_override(id)
        }).ok_or("no unused disk number")?;
    }
    #[cfg(target_arch = "x86_64")]
    if place > 0 {
        drive.disk = super::ahci::hotplug::next_disk_id().ok_or("no unused disk number")?;
    }

    let drive: &'static Drive = Box::leak(Box::new(drive));
    if let Some(pci) = pci {
        drive.enable_interrupts(pci);
    }
    if !drive.create_queues() {
        drive.halt();
        return Err("Create I/O queues failed");
    }
    DRIVES[place].store(drive as *const Drive as *mut Drive, Ordering::Release);
    crate::serial_println!(
        "NVMe: {} MiB, {} queues, {} sectors per command",
        drive.sectors / 2048, drive.queues().len(), drive.max_sectors
    );
    #[cfg(target_arch = "x86_64")]
    let primary = place == 0;
    #[cfg(target_arch = "aarch64")]
    let primary = drive.disk == 0;
    if primary {
        super::set_backend_nvme();
    } else {
        let transport = super::blockdev::Transport::Nvme;
        super::add_disk(drive.disk, drive.sectors, drive.model, transport, true, read_disk, write_disk);
    }
    Ok(())
}

/// Called during boot, after controller selection.
pub(super) fn geometry() -> Option<(u64, [u8; 40])> {
    drive(0).map(|drive| (drive.sectors, drive.model))
}

/// Probe: initialize NVMe and return a HAL driver.
#[cfg(target_arch = "x86_64")]
pub fn probe(pci: &PciDevice) -> Option<Box<dyn crate::drivers::hal::Driver>> {
    init_and_register(pci);
    super::create_hal_driver("NVMe Controller")
}
