//! Block storage device drivers with backend dispatch.
//!
//! Routes read/write requests to the active storage backend (ATA PIO or AHCI DMA).
//! The backend is selected at boot based on hardware detection.
//!
//! AHCI owns command admission per port, including single-slot devices.
//! Legacy backends without private serialization use the yielding IO_LOCK.
//! Reads are accelerated by the global block cache (`fs::blockcache`).

#[cfg(target_arch = "x86_64")]
#[path = "../../../../drivers/storage/ahci/mod.rs"]
pub mod ahci;
#[cfg(target_arch = "x86_64")]
#[path = "../../../../drivers/storage/vmd.rs"]
pub(crate) mod vmd;
pub mod async_io;
#[cfg(target_arch = "x86_64")]
pub mod ata;
#[cfg(target_arch = "x86_64")]
pub mod atapi;
pub mod blockdev;
#[cfg(target_arch = "x86_64")]
#[path = "../../../../drivers/storage/scsi/mod.rs"]
pub(crate) mod scsi;
pub mod nvme;
#[cfg(target_arch = "x86_64")]
pub(crate) mod optical;
#[cfg(target_arch = "aarch64")]
#[path = "optical/sense.rs"]
pub(crate) mod sense;
pub mod network_nvme;
pub mod network_iscsi;
pub mod network_spec;
pub mod network_block;
mod recent_writes;
#[cfg(target_arch = "x86_64")]
mod sd_csd;
#[cfg(target_arch = "x86_64")]
pub mod sdhci;
// The remaining unported controllers answer "no" for every disk.
#[cfg(target_arch = "aarch64")]
mod without_pci;
#[cfg(target_arch = "aarch64")]
pub(crate) use without_pci::{ahci, ata, mmio, optical, scsi, sdhci};

pub(crate) use recent_writes::{changed_since, disk_write_generation, note_disk_write};
#[cfg(feature = "kunit")]
pub(crate) use recent_writes::test_recent_writes;
use crate::sync::spinlock::Spinlock;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

// ── Per-Device I/O Override ──────────────────────────────────────────────────
// Secondary storage drivers (USB mass storage, etc.) register their own
// read/write handlers for specific disk IDs, bypassing the global backend.

/// I/O handler override for a specific disk.
pub(crate) struct DeviceIoHandler {
    pub disk_id: u8,
    // True only for a permanent AHCI port whose PolledSlot serializes
    // commands and owns a private DMA buffer, including cache flushes.
    private_ahci_slot: bool,
    pub read_fn: fn(u8, u32, u32, &mut [u8]) -> bool, // (disk_id, lba, count, buf)
    pub write_fn: fn(u8, u32, u32, &[u8]) -> bool,    // (disk_id, lba, count, buf)
}

pub(crate) static IO_OVERRIDES: Spinlock<Vec<DeviceIoHandler>> = Spinlock::new(Vec::new());

// Separate from the cache write generation: ordinary writes must never
// cancel another request. Changes are published under IO_OVERRIDES so a
// delayed request cannot select a handler installed after submission.
static ATTACHMENTS: [AtomicU64; 256] = [const { AtomicU64::new(0) }; 256];

#[derive(Clone, Copy, PartialEq, Eq)]
struct Attachment {
    disk: u8,
    generation: u64,
}

impl Attachment {
    fn capture(disk: u8) -> Self {
        let generation = if disk == 0 { 0 } else {
            ATTACHMENTS[disk as usize].load(Ordering::Acquire)
        };
        Self { disk, generation }
    }

    fn current(self) -> bool {
        self == Self::capture(self.disk)
    }
}

/// Register a per-device I/O handler (called by USB storage driver, etc.).
pub fn register_device_io(
    disk_id: u8,
    read_fn: fn(u8, u32, u32, &mut [u8]) -> bool,
    write_fn: fn(u8, u32, u32, &[u8]) -> bool,
) {
    register_io_handler(disk_id, read_fn, write_fn, false);
}

fn register_io_handler(
    disk_id: u8,
    read_fn: fn(u8, u32, u32, &mut [u8]) -> bool,
    write_fn: fn(u8, u32, u32, &[u8]) -> bool,
    private_ahci_slot: bool,
) {
    let mut handlers = IO_OVERRIDES.lock();
    handlers.push(DeviceIoHandler {
        disk_id,
        private_ahci_slot,
        read_fn,
        write_fn,
    });
    ATTACHMENTS[disk_id as usize].fetch_add(1, Ordering::Release);
    drop(handlers);
    // A removable device may reuse an earlier disk ID. Drop cached sectors
    // and reject any read-ahead started before the handler changed.
    crate::fs::blockcache::invalidate_disk(disk_id);
}

/// Make a drive available beside the first one.
fn add_disk(
    disk_id: u8,
    size_sectors: u64,
    label: [u8; 40],
    transport: blockdev::Transport,
    own_lock: bool,
    read_fn: fn(u8, u32, u32, &mut [u8]) -> bool,
    write_fn: fn(u8, u32, u32, &[u8]) -> bool,
) {
    register_io_handler(disk_id, read_fn, write_fn, own_lock);
    blockdev::register_device(blockdev::BlockDevice {
        transport,
        id: disk_id,
        disk_id,
        partition: None,
        part_type: crate::fs::partition::PartitionType::Empty,
        start_lba: 0,
        size_sectors,
        label,
    });
    blockdev::scan_and_register_partitions(disk_id);
    crate::serial_println!("Storage: disk {} has {} MiB", disk_id, size_sectors / 2048);
}

/// An NVMe drive is always the first disk. Without this, a SATA disk in the
/// same computer would have no number. SCSI disks also come after the first
/// one. Runs once, after all controllers.
pub(crate) fn add_disks_beside_first() {
    add_sata_beside_nvme();
    scsi::add_remaining();
}

fn add_sata_beside_nvme() {
    let sectors = ahci::disk_total_sectors();
    if unsafe { BACKEND } != StorageBackend::Nvme || sectors == 0 {
        return;
    }
    let Some(disk) = ahci::hotplug::next_disk_id() else { return };
    ahci::MAIN_DISK.store(disk, Ordering::Release);
    add_disk(
        disk,
        sectors,
        ahci::disk_model(),
        blockdev::Transport::Sata,
        true,
        |_, lba, count, buf| ahci::read_sectors(lba, count, buf),
        |_, lba, count, buf| ahci::write_sectors(lba, count, buf),
    );
}

/// Remove a per-device I/O handler (for hot-unplug).
pub fn unregister_device_io(disk_id: u8) {
    let mut handlers = IO_OVERRIDES.lock();
    let old_len = handlers.len();
    handlers.retain(|h| h.disk_id != disk_id);
    if handlers.len() == old_len {
        return;
    }
    ATTACHMENTS[disk_id as usize].fetch_add(1, Ordering::Release);
    drop(handlers);
    crate::fs::blockcache::invalidate_disk(disk_id);
}

/// Read sectors via a per-device I/O override (for ISO 9660 USB CDROM integration).
pub fn read_via_override(disk_id: u8, lba: u32, count: u32, buf: &mut [u8]) -> bool {
    let overrides = IO_OVERRIDES.lock();
    if let Some(handler) = overrides.iter().find(|h| h.disk_id == disk_id) {
        let f = handler.read_fn;
        drop(overrides);
        return f(disk_id, lba, count, buf);
    }
    false
}

#[derive(Copy, Clone, PartialEq)]
enum StorageBackend {
    Ata,
    Ahci,
    Nvme,
    Scsi,
    /// The first VirtIO disk without PCI.
    #[cfg(target_arch = "aarch64")]
    Mmio,
}

#[cfg(target_arch = "x86_64")]
static mut BACKEND: StorageBackend = StorageBackend::Ata;
#[cfg(target_arch = "aarch64")]
static mut BACKEND: StorageBackend = StorageBackend::Mmio;

/// Yielding lock for serializing disk I/O.  Does NOT disable interrupts.
/// When contended, yields the CPU time slice instead of busy-spinning,
/// allowing other threads to make progress while waiting for I/O.
static IO_LOCK: AtomicBool = AtomicBool::new(false);
static IO_LOCK_OWNER_TID: AtomicU32 = AtomicU32::new(0);
static IO_LOCK_ACQUIRED_TICK: AtomicU32 = AtomicU32::new(0);
static IO_LOCK_OP_KIND: AtomicU32 = AtomicU32::new(IO_OP_UNKNOWN);
static IO_LOCK_OP_DISK: AtomicU32 = AtomicU32::new(0);
static IO_LOCK_OP_LBA: AtomicU32 = AtomicU32::new(0);
static IO_LOCK_OP_COUNT: AtomicU32 = AtomicU32::new(0);
static IO_LOCK_WAIT_LOGS: AtomicU32 = AtomicU32::new(0);
static IO_LOCK_HOLD_LOGS: AtomicU32 = AtomicU32::new(0);
const IO_LOCK_WAIT_WARN_MS: u32 = 50;
const IO_LOCK_HOLD_WARN_MS: u32 = 250;
const IO_LOCK_LOG_LIMIT: u32 = 64;
// Keep legacy serialized I/O slices bounded, but let bulk writes amortize AHCI
// command setup.  The old 32-128 KiB write slices made sequential writers pay a
// scheduler/IRQ round trip per tiny batch and capped LXE writes around HDD-era
// throughput even on virtual SATA.
const MAX_LOCKED_IO_SECTORS: u32 = 64;
const MAX_LOCKED_READAHEAD_SECTORS: u32 = 64;
const MAX_LOCKED_WRITE_SECTORS: u32 = 256;
const MAX_LOCKED_WRITEBACK_SECTORS: u32 = 256;
const MAX_LOCKED_DMA_IO_SECTORS: u32 = 1024;
const MAX_UNLOCKED_IO_SECTORS: u32 = 1024;
// Release the cache lock every 32 KiB so interrupts and other CPUs can
// progress. Let timer preemption decide when to switch away from a hot copy.
const RESPONSIVE_CACHE_BATCH_SECTORS: u32 = 64;
const IO_OP_UNKNOWN: u32 = 0;
const IO_OP_READ: u32 = 1;
const IO_OP_READAHEAD: u32 = 2;
const IO_OP_WRITE: u32 = 3;
const IO_OP_WRITEBACK: u32 = 4;
const IO_OP_FLUSH: u32 = 5;

#[derive(Copy, Clone)]
struct IoLockOp {
    kind: u32,
    disk_id: u8,
    lba: u32,
    count: u32,
}

impl IoLockOp {
    const fn new(kind: u32, disk_id: u8, lba: u32, count: u32) -> Self {
        Self {
            kind,
            disk_id,
            lba,
            count,
        }
    }
}

fn io_op_name(kind: u32) -> &'static str {
    match kind {
        IO_OP_READ => "read",
        IO_OP_READAHEAD => "readahead",
        IO_OP_WRITE => "write",
        IO_OP_WRITEBACK => "writeback",
        IO_OP_FLUSH => "flush",
        _ => "unknown",
    }
}

/// Counter for I/O operations in progress (for statistics).
static IO_OPS_TOTAL: AtomicU32 = AtomicU32::new(0);

/// Requests to all disks so far. A change shows that they still answer.
pub(crate) fn requests() -> u32 {
    IO_OPS_TOTAL.load(Ordering::Relaxed)
}

/// Keep the prediction per physical disk. The low 32 bits hold the
/// exclusive end of the last fetch, the high bits the window in sectors.
static READ_AHEAD: [AtomicU64; MAX_DISKS] = [const { AtomicU64::new(0) }; MAX_DISKS];

pub(crate) fn read_ahead_window(previous: u64, lba: u32) -> u32 {
    let end = previous as u32;
    let window = (previous >> 32) as u32;
    if end != 0 && lba >= end && lba - end <= 8 {
        window.saturating_mul(2).clamp(READAHEAD_MIN, READAHEAD_MAX)
    } else {
        READAHEAD_MIN
    }
}

const READAHEAD_MIN: u32 = 16; //   8 KiB
const READAHEAD_MAX: u32 = 512; // 256 KiB
const INLINE_READAHEAD_MAX: u32 = 256; // 128 KiB pulled into the foreground miss
const READ_CACHE_POPULATE_MAX: u32 = 64; // avoid polluting cache with 64K+ streams
const READAHEAD_TRIGGER_MAX: u32 = 128; // larger callers already batch sequential reads

/// Reusable readahead buffer pool.
///
/// Large reads with readahead previously did `alloc::vec![0u8; fetch_bytes]`
/// on every call (up to ~300 KiB) and dropped it again at the end of the
/// function. Under sustained I/O that kept the kernel heap allocator hot on
/// every CPU simultaneously and amplified any latent allocator bug. The pool
/// keeps four static buffers around so the steady-state miss path needs no
/// heap allocation at all; it falls back to a `Vec` when all slots are busy or
/// when an unusually large fetch does not fit the fixed slot.
const READAHEAD_POOL_SIZE: usize = 4;
const READAHEAD_BUF_BYTES: usize = (READAHEAD_MAX as usize + READAHEAD_TRIGGER_MAX as usize) * 512;

// NVMe direct DMA needs a DWORD-aligned first address. Keep the buffer at
// offset zero and align every slot, including consecutive array elements.
#[repr(C, align(4))]
struct ReadaheadSlot {
    buf: core::cell::UnsafeCell<[u8; READAHEAD_BUF_BYTES]>,
    in_use: AtomicBool,
}

// Safety: the `in_use` flag provides exclusive access to the UnsafeCell.
unsafe impl Sync for ReadaheadSlot {}

static READAHEAD_POOL: [ReadaheadSlot; READAHEAD_POOL_SIZE] = [
    ReadaheadSlot {
        in_use: AtomicBool::new(false),
        buf: core::cell::UnsafeCell::new([0u8; READAHEAD_BUF_BYTES]),
    },
    ReadaheadSlot {
        in_use: AtomicBool::new(false),
        buf: core::cell::UnsafeCell::new([0u8; READAHEAD_BUF_BYTES]),
    },
    ReadaheadSlot {
        in_use: AtomicBool::new(false),
        buf: core::cell::UnsafeCell::new([0u8; READAHEAD_BUF_BYTES]),
    },
    ReadaheadSlot {
        in_use: AtomicBool::new(false),
        buf: core::cell::UnsafeCell::new([0u8; READAHEAD_BUF_BYTES]),
    },
];

/// RAII handle — drops release the `in_use` flag so the slot is reusable.
struct ReadaheadLease {
    index: usize,
}

impl Drop for ReadaheadLease {
    fn drop(&mut self) {
        READAHEAD_POOL[self.index]
            .in_use
            .store(false, Ordering::Release);
    }
}

fn acquire_readahead_slot() -> Option<ReadaheadLease> {
    for i in 0..READAHEAD_POOL_SIZE {
        if READAHEAD_POOL[i]
            .in_use
            .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_ok()
        {
            return Some(ReadaheadLease { index: i });
        }
    }
    None
}

/// Borrow a mutable slice into the pool buffer. The lease guarantees
/// exclusive ownership until it drops, so the raw-pointer → &mut slice is safe.
fn readahead_slot_bytes(lease: &mut ReadaheadLease, len: usize) -> &mut [u8] {
    debug_assert!(len <= READAHEAD_BUF_BYTES);
    unsafe {
        let ptr = (*READAHEAD_POOL[lease.index].buf.get()).as_mut_ptr();
        core::slice::from_raw_parts_mut(ptr, len)
    }
}

/// Per-Disk Sektor-Anzahl, einmalig beim Disk-Init gesetzt (AHCI/ATA/NVMe).
///
/// Lookup via [`disk_sector_count`] ist ein einziger atomic Load — kein Lock,
/// keine Allokation. Wird vom Readahead-Pfad in [`read_sectors_on_disk`]
/// genutzt, um Fetches nicht über das Disk-Ende hinaus auszudehnen (sonst
/// verweigert QEMU/AHCI den Transfer am letzten Sektor und hängt 5 s im
/// Kommando-Timeout).
///
/// Wert `0` bedeutet "unbekannt" — der Readahead-Pfad verzichtet dann auf
/// Readahead statt ein potenziell ungültiges Read auszulösen.
const MAX_DISKS: usize = 32;
static DISK_SECTORS: [AtomicU64; MAX_DISKS] = {
    // Keine `AtomicU64::new` in const context für Array-Initialisierung —
    // deshalb der `[const { ... }; N]` Trick.
    [const { AtomicU64::new(0) }; MAX_DISKS]
};
// Only acknowledge writes that were already complete when FLUSH started.
// A concurrent write must remain visible to the next durability barrier.
static DISK_FLUSHED_GENERATION: [AtomicU64; MAX_DISKS] = [const { AtomicU64::new(0) }; MAX_DISKS];

/// Hinterlegt die Sektor-Anzahl einer physischen Disk.
///
/// Wird von AHCI/ATA/NVMe beim Init aufgerufen, sobald `IDENTIFY DEVICE`
/// (oder das Äquivalent) die Kapazität geliefert hat. Nach dem Aufruf
/// kennt der Readahead-Pfad die Disk-Grenze und clampt Fetches korrekt.
pub fn set_disk_sector_count(disk_id: u8, sector_count: u64) {
    if (disk_id as usize) < MAX_DISKS {
        DISK_SECTORS[disk_id as usize].store(sector_count, Ordering::Relaxed);
    }
}

/// Liefert die registrierte Sektor-Anzahl einer physischen Disk, oder `0`
/// wenn kein Wert bekannt ist.
pub fn disk_sector_count(disk_id: u8) -> u64 {
    if (disk_id as usize) >= MAX_DISKS {
        return 0;
    }
    DISK_SECTORS[disk_id as usize].load(Ordering::Relaxed)
}

pub(crate) fn has_io_override(disk_id: u8) -> bool {
    IO_OVERRIDES.lock().iter().any(|h| h.disk_id == disk_id)
}

/// Only the primary AHCI controller currently records ATA rotation data.
pub(crate) fn seek_penalty(disk_id: u8) -> Option<bool> {
    if disk_id == 0 && !has_io_override(disk_id) && matches!(unsafe { BACKEND }, StorageBackend::Ahci) {
        ahci::seek_penalty()
    } else {
        None
    }
}

fn disk_limit_for_backend_io(disk_id: u8) -> u64 {
    let direct = disk_sector_count(disk_id);
    if direct > 0 {
        return direct;
    }

    // Several legacy paths pass a VFS/blockdev identifier as the cache key
    // while still targeting the primary physical disk. If there is no explicit
    // per-device override, the request falls through to the global backend.
    if disk_id != 0 && !has_io_override(disk_id) {
        return disk_sector_count(0);
    }

    0
}

fn check_backend_io_bounds(disk_id: u8, lba: u32, count: u32, op: &str) -> bool {
    if blockdev::is_removable(disk_id) && !has_io_override(disk_id) {
        return false;
    }
    let limit = disk_limit_for_backend_io(disk_id);
    if limit == 0 {
        return true;
    }

    let end = (lba as u64).saturating_add(count as u64);
    if end <= limit {
        return true;
    }

    crate::serial_println!(
        "[storage] refusing {} beyond disk: disk={} lba={} count={} sectors={}",
        op,
        disk_id,
        lba,
        count,
        limit
    );
    false
}

/// Keep every command away from the disk while the computer sleeps.
pub(crate) fn hold() {
    io_lock_acquire(IoLockOp::new(IO_OP_UNKNOWN, 0, 0, 0));
    nvme::pause_requests(None);
}
pub(crate) fn let_go() {
    nvme::resume_requests();
    io_lock_release();
}

#[inline]
fn io_lock_acquire(op: IoLockOp) {
    let start = crate::arch::hal::timer_current_ticks();
    let owner_at_start = IO_LOCK_OWNER_TID.load(Ordering::Relaxed);
    let owner_op_at_start = IO_LOCK_OP_KIND.load(Ordering::Relaxed);
    let owner_disk_at_start = IO_LOCK_OP_DISK.load(Ordering::Relaxed);
    let owner_lba_at_start = IO_LOCK_OP_LBA.load(Ordering::Relaxed);
    let owner_count_at_start = IO_LOCK_OP_COUNT.load(Ordering::Relaxed);
    // Fast path: try once without yielding
    if IO_LOCK
        .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
        .is_ok()
    {
        io_lock_record_acquired(
            start,
            owner_at_start,
            owner_op_at_start,
            owner_disk_at_start,
            owner_lba_at_start,
            owner_count_at_start,
            op,
        );
        return;
    }
    // Slow path: yield between attempts (avoids burning CPU cycles)
    io_lock_acquire_slow(
        start,
        owner_at_start,
        owner_op_at_start,
        owner_disk_at_start,
        owner_lba_at_start,
        owner_count_at_start,
        op,
    );
}

#[cold]
fn io_lock_acquire_slow(
    start: u32,
    owner_at_start: u32,
    owner_op_at_start: u32,
    owner_disk_at_start: u32,
    owner_lba_at_start: u32,
    owner_count_at_start: u32,
    op: IoLockOp,
) {
    let can_yield = crate::task::scheduler::current_tid() > 0;
    loop {
        // Brief spin (8 iterations) before yielding — handles very short holds
        for _ in 0..8 {
            if IO_LOCK
                .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
                .is_ok()
            {
                io_lock_record_acquired(
                    start,
                    owner_at_start,
                    owner_op_at_start,
                    owner_disk_at_start,
                    owner_lba_at_start,
                    owner_count_at_start,
                    op,
                );
                return;
            }
            core::hint::spin_loop();
        }
        // Back off so IO_LOCK storms don't turn into hot scheduler loops.
        // Use an immediate one-tick sleep rather than the generic contention
        // helper's initial pure yields: these waiters cannot make progress
        // until the storage owner releases IO_LOCK, and keeping them runnable
        // just makes the scheduler re-enter pinned kernel continuations.
        if can_yield {
            let wake_at = crate::arch::hal::timer_current_ticks().wrapping_add(1);
            crate::task::scheduler::sleep_until(wake_at);
        }
    }
}

fn ticks_to_ms(ticks: u32) -> u32 {
    let hz = crate::arch::hal::timer_frequency_hz() as u32;
    if hz == 0 {
        ticks
    } else {
        ((ticks as u64 * 1000) / hz as u64) as u32
    }
}

fn io_lock_record_acquired(
    start: u32,
    owner_at_start: u32,
    owner_op_at_start: u32,
    owner_disk_at_start: u32,
    owner_lba_at_start: u32,
    owner_count_at_start: u32,
    op: IoLockOp,
) {
    let now = crate::arch::hal::timer_current_ticks();
    let waited_ms = ticks_to_ms(now.wrapping_sub(start));
    let tid = crate::task::scheduler::current_tid();
    IO_LOCK_OP_KIND.store(op.kind, Ordering::Relaxed);
    IO_LOCK_OP_DISK.store(op.disk_id as u32, Ordering::Relaxed);
    IO_LOCK_OP_LBA.store(op.lba, Ordering::Relaxed);
    IO_LOCK_OP_COUNT.store(op.count, Ordering::Relaxed);
    IO_LOCK_OWNER_TID.store(tid, Ordering::Relaxed);
    IO_LOCK_ACQUIRED_TICK.store(now, Ordering::Relaxed);
    if waited_ms >= IO_LOCK_WAIT_WARN_MS
        && IO_LOCK_WAIT_LOGS.fetch_add(1, Ordering::Relaxed) < IO_LOCK_LOG_LIMIT
    {
        crate::serial_println!(
            "[storage] IO_LOCK wait {} ms tid={} want={} disk={} lba={} count={} owner_at_start={} owner_op={} owner_disk={} owner_lba={} owner_count={}",
            waited_ms,
            tid,
            io_op_name(op.kind),
            op.disk_id,
            op.lba,
            op.count,
            owner_at_start,
            io_op_name(owner_op_at_start),
            owner_disk_at_start,
            owner_lba_at_start,
            owner_count_at_start
        );
    }
}

#[inline]
fn io_lock_release() {
    let now = crate::arch::hal::timer_current_ticks();
    let acquired = IO_LOCK_ACQUIRED_TICK.load(Ordering::Relaxed);
    let held_ms = ticks_to_ms(now.wrapping_sub(acquired));
    let owner = IO_LOCK_OWNER_TID.swap(0, Ordering::Relaxed);
    let op_kind = IO_LOCK_OP_KIND.swap(IO_OP_UNKNOWN, Ordering::Relaxed);
    let op_disk = IO_LOCK_OP_DISK.swap(0, Ordering::Relaxed);
    let op_lba = IO_LOCK_OP_LBA.swap(0, Ordering::Relaxed);
    let op_count = IO_LOCK_OP_COUNT.swap(0, Ordering::Relaxed);
    IO_LOCK.store(false, Ordering::Release);
    if held_ms >= IO_LOCK_HOLD_WARN_MS
        && IO_LOCK_HOLD_LOGS.fetch_add(1, Ordering::Relaxed) < IO_LOCK_LOG_LIMIT
    {
        crate::serial_println!(
            "[storage] IO_LOCK held {} ms owner_tid={} op={} disk={} lba={} count={}",
            held_ms,
            owner,
            io_op_name(op_kind),
            op_disk,
            op_lba,
            op_count
        );
    }
}

/// No thread is inside a disk driver that serves one request at a time, or
/// inside the one for NVMe drives.
pub(crate) struct DiskQuiet(());

impl Drop for DiskQuiet {
    fn drop(&mut self) {
        nvme::resume_requests();
        io_lock_release();
    }
}

pub(crate) fn io_lock_owner() -> u32 {
    IO_LOCK_OWNER_TID.load(Ordering::Relaxed)
}

pub(crate) fn try_quiet() -> Option<DiskQuiet> {
    IO_LOCK.compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed).ok()?;
    IO_LOCK_OWNER_TID.store(crate::task::scheduler::current_tid(), Ordering::Relaxed);
    IO_LOCK_ACQUIRED_TICK.store(crate::arch::hal::timer_current_ticks(), Ordering::Relaxed);
    if !nvme::pause_requests(Some(20)) {
        io_lock_release();
        return None;
    }
    Some(DiskQuiet(()))
}

/// Keep foreground demand visible in the queue on single-slot controllers,
/// even if the driver serializes commands internally.
fn primary_serialized() -> bool {
    match unsafe { BACKEND } {
        StorageBackend::Ahci => !ahci::supports_parallel_io(),
        StorageBackend::Scsi => true,
        _ => io_lock_required(0, IO_OP_READ),
    }
}

fn io_lock_required(disk_id: u8, op_kind: u32) -> bool {
    // Each network session has its own yielding mutex and private buffers.
    if network_block::owns(disk_id) {return false;}
    // Every processor has its own queue there.
    if nvme::owns(disk_id) {
        return false;
    }
    // These adapters have their own lock.
    if scsi::owns(disk_id) {
        return false;
    }
    if disk_id != 0 {
        // An unrelated disk must not stall behind a long cache barrier.
        // USB, legacy drivers and unrecognized devices retain IO_LOCK.
        return !IO_OVERRIDES.lock().iter()
            .find(|h| h.disk_id == disk_id)
            .is_some_and(|h| h.private_ahci_slot);
    }
    if !matches!(
        op_kind,
        IO_OP_READ | IO_OP_READAHEAD | IO_OP_WRITE | IO_OP_WRITEBACK
    ) {
        return true;
    }
    // AHCI serializes non-NCQ commands, bounce buffers and cache barriers
    // at its own port gate. Holding IO_LOCK as well would stall independent
    // legacy controllers for the entire DMA wait and any recovery.
    !matches!(unsafe { BACKEND }, StorageBackend::Ahci)
}

#[inline]
fn locked_io_batch_sectors(disk_id: u8, op_kind: u32) -> u32 {
    if disk_id == 0 {
        match unsafe { BACKEND } {
            StorageBackend::Ahci => {
                if matches!(
                    op_kind,
                    IO_OP_READ | IO_OP_READAHEAD | IO_OP_WRITE | IO_OP_WRITEBACK
                ) {
                    return MAX_LOCKED_DMA_IO_SECTORS;
                }
            }
            _ => {}
        }
    }

    if op_kind == IO_OP_WRITEBACK {
        MAX_LOCKED_WRITEBACK_SECTORS
    } else if op_kind == IO_OP_READAHEAD {
        MAX_LOCKED_READAHEAD_SECTORS
    } else if op_kind == IO_OP_WRITE {
        MAX_LOCKED_WRITE_SECTORS
    } else {
        MAX_LOCKED_IO_SECTORS
    }
}

#[inline]
fn schedule_between_io_chunks() {
    if crate::task::scheduler::current_tid() > 0 {
        crate::task::scheduler::schedule();
    }
}

fn overlay_cached_responsive(disk_id: u8, lba: u32, count: u32, buf: &mut [u8]) -> u32 {
    let mut done = 0u32;
    let mut found = 0u32;
    while done < count {
        let batch = (count - done).min(RESPONSIVE_CACHE_BATCH_SECTORS);
        let offset = done as usize * 512;
        let bytes = batch as usize * 512;
        if offset + bytes > buf.len() {
            break;
        }
        found += crate::fs::blockcache::overlay_cached(
            disk_id,
            lba + done,
            batch,
            &mut buf[offset..offset + bytes],
        );
        done += batch;
    }
    found
}

fn populate_cached_responsive(disk_id: u8, lba: u32, count: u32, data: &[u8], generation: u64) {
    let mut done = 0u32;
    while done < count {
        let batch = (count - done).min(RESPONSIVE_CACHE_BATCH_SECTORS);
        let offset = done as usize * 512;
        let bytes = batch as usize * 512;
        if offset + bytes > data.len() {
            break;
        }
        if !crate::fs::blockcache::populate(disk_id, lba + done, batch, &data[offset..offset + bytes], generation) {
            break;
        }
        done += batch;
    }
}

fn read_sectors_raw_chunked(
    attachment: Attachment,
    lba: u32,
    count: u32,
    buf: &mut [u8],
    op_kind: u32,
) -> bool {
    let disk_id = attachment.disk;
    let mut done = 0u32;
    let use_lock = io_lock_required(disk_id, op_kind);
    let max_batch = if use_lock {
        locked_io_batch_sectors(disk_id, op_kind)
    } else {
        MAX_UNLOCKED_IO_SECTORS
    };
    while done < count {
        let batch = (count - done).min(max_batch);
        let offset = done as usize * 512;
        let len = batch as usize * 512;
        let ok = if use_lock {
            io_lock_acquire(IoLockOp::new(op_kind, disk_id, lba + done, batch));
            let ok = read_sectors_raw_for_disk(
                attachment,
                lba + done,
                batch,
                &mut buf[offset..offset + len],
            );
            io_lock_release();
            ok
        } else {
            read_sectors_raw_for_disk(attachment, lba + done, batch, &mut buf[offset..offset + len])
        };
        if !ok {
            return false;
        }
        done += batch;
        if done < count {
            schedule_between_io_chunks();
        }
    }
    true
}

fn write_sectors_raw_chunked(attachment: Attachment, lba: u32, count: u32, buf: &[u8], op_kind: u32) -> bool {
    let disk_id = attachment.disk;
    let mut done = 0u32;
    let use_lock = io_lock_required(disk_id, op_kind);
    let max_batch = if use_lock {
        locked_io_batch_sectors(disk_id, op_kind)
    } else {
        MAX_UNLOCKED_IO_SECTORS
    };
    while done < count {
        let batch = (count - done).min(max_batch);
        let offset = done as usize * 512;
        let len = batch as usize * 512;
        let ok = if use_lock {
            io_lock_acquire(IoLockOp::new(op_kind, disk_id, lba + done, batch));
            let ok =
                write_sectors_raw_for_disk(attachment, lba + done, batch, &buf[offset..offset + len]);
            io_lock_release();
            ok
        } else {
            write_sectors_raw_for_disk(attachment, lba + done, batch, &buf[offset..offset + len])
        };
        if !ok {
            return false;
        }
        done += batch;
        if done < count {
            schedule_between_io_chunks();
        }
    }
    true
}

/// Switch the active storage backend to AHCI (called after AHCI init succeeds).
pub fn set_backend_ahci() {
    unsafe {
        if BACKEND != StorageBackend::Nvme {
            BACKEND = StorageBackend::Ahci;
        }
    }
}

pub(crate) fn primary_nvme() -> Option<(u64, [u8; 40])> {
    if unsafe { BACKEND } == StorageBackend::Nvme {
        nvme::geometry()
    } else {
        None
    }
}

/// Switch the active storage backend to NVMe (called after NVMe init succeeds).
pub fn set_backend_nvme() {
    unsafe {
        BACKEND = StorageBackend::Nvme;
    }
}

/// A SCSI disk comes first in a computer without a disk of another kind.
/// Runs once, after all controllers.
pub(crate) fn primary_scsi() -> Option<(u64, [u8; 40])> {
    if unsafe { BACKEND } == StorageBackend::Nvme || ahci::disk_total_sectors() > 0 || ata::disk_total_sectors() > 0 {
        return None;
    }
    let first = scsi::claim_first()?;
    unsafe { BACKEND = StorageBackend::Scsi };
    Some(first)
}

/// Read `count` sectors starting at `lba` into `buf`.
///
/// First checks the global block cache — sectors already in RAM are served
/// directly without touching the disk.  Cache misses are read from the backend
/// and then populated into the cache for future reads.
///
/// For sequential access patterns, extra sectors are read ahead (up to 128
/// sectors / 64 KiB) to amortize disk latency.
pub fn read_sectors(lba: u32, count: u32, buf: &mut [u8]) -> bool {
    read_sectors_on_disk(0, lba, count, buf)
}

/// Try an unaligned read without allocating a sector-sized bounce buffer.
/// Keep the same device bounds and removable-media checks as full reads.
pub(crate) fn try_cached_bytes(disk: u8, lba: u32, skip: usize, out: &mut [u8]) -> bool {
    if out.is_empty() || out.len() > 4096 || skip >= 512 {
        return false;
    }
    let count = (skip + out.len()).div_ceil(512) as u32;
    if !check_backend_io_bounds(disk, lba, count, "read")
        || !crate::fs::blockcache::cached_bytes(disk, lba, skip, out)
    {
        return false;
    }
    IO_OPS_TOTAL.fetch_add(1, Ordering::Relaxed);
    true
}

/// Read a resident page without waiting under a filesystem metadata lock.
/// Only directly addressed, fixed disks with a known capacity qualify.
/// Removable media and legacy aliases need the full backend checks.
#[inline]
pub(crate) fn try_resident_bytes(
    disk: u8, lba: u32, skip: usize, len: usize, copy: impl FnOnce(&[u8]) -> bool,
) -> bool {
    if len == 0 || len > 4096 || skip >= 512 || blockdev::is_removable(disk) {
        return false;
    }
    let count = (skip + len).div_ceil(512) as u64;
    if u64::from(lba) + count > disk_sector_count(disk)
        || !crate::fs::blockcache::try_cached_span(disk, lba, skip, len, copy)
    {
        return false;
    }
    IO_OPS_TOTAL.fetch_add(1, Ordering::Relaxed);
    true
}

/// Read `count` sectors from a specific physical disk into `buf`.
///
/// Disk 0 uses the active global backend. Other disks use registered per-device
/// overrides when available. The block cache and adaptive readahead are keyed
/// by `disk_id` so mounted secondary volumes benefit from the same fast path.
pub fn read_sectors_on_disk(disk_id: u8, lba: u32, count: u32, buf: &mut [u8]) -> bool {
    if network_block::owns(disk_id) && crate::net::namespace::current().id()!=0{return false;}
    if count == 0 {
        return true;
    }
    if buf.len() / 512 < count as usize || !check_backend_io_bounds(disk_id, lba, count, "read") {
        return false;
    }
    IO_OPS_TOTAL.fetch_add(1, Ordering::Relaxed);

    // ── Check if block cache is available ──────────────────────────────
    let cache_active = crate::fs::blockcache::is_ready();

    // ── Fast path: try to serve entirely from block cache ──────────────
    let cached = if cache_active {
        crate::fs::blockcache::cached_read(disk_id, lba, count, buf)
    } else {
        0
    };
    if cached == count {
        return true;
    }

    // ── Partial or full miss: read remaining sectors from disk ─────────
    let miss_lba = lba + cached;
    let miss_count = count - cached;
    let miss_offset = cached as usize * 512;

    // Adaptive readahead (only when cache is active)
    let readahead = if cache_active && miss_count <= READAHEAD_TRIGGER_MAX {
        let previous = READ_AHEAD.get(disk_id as usize)
            .map_or(0, |state| state.load(Ordering::Relaxed));
        read_ahead_window(previous, miss_lba)
    } else {
        0
    };

    // Clamp readahead so the fetch never extends past the disk's last sector.
    // Ohne diesen Clamp versucht der Treiber am Disk-Ende einen Read über die
    // Kapazität hinaus — QEMU/AHCI hängt dann 5 s im Kommando-Timeout, was
    // Zugriffe auf den letzten Block eines Volumes massiv verlangsamt. Bei unbekannter Kapazität
    // (disk_sector_count == 0) lassen wir den Readahead unverändert.
    let readahead = {
        let disk_sectors = disk_sector_count(disk_id);
        if disk_sectors > 0 {
            let end = (miss_lba as u64).saturating_add(miss_count as u64);
            if end >= disk_sectors {
                0
            } else {
                let room = (disk_sectors - end).min(u32::MAX as u64) as u32;
                readahead.min(room)
            }
        } else {
            readahead
        }
    };

    let inline_readahead = readahead.min(INLINE_READAHEAD_MAX);
    let total_fetch = miss_count.saturating_add(inline_readahead);
    let prefetch_lba = miss_lba.saturating_add(total_fetch);
    let prefetch_count = readahead.saturating_sub(inline_readahead);
    let fetch_bytes = total_fetch as usize * 512;
    let populate_after_read = miss_count <= READ_CACHE_POPULATE_MAX || inline_readahead > 0;
    if cache_active {
        if let Some(state) = READ_AHEAD.get(disk_id as usize) {
            let end = prefetch_lba.saturating_add(prefetch_count);
            state.store((readahead as u64) << 32 | end as u64, Ordering::Relaxed);
        }
    }

    // Prefer a pool buffer to avoid a heap allocation per read (see
    // READAHEAD_POOL comment). Fall back to Vec when all slots are in use or
    // the adaptive fetch is larger than one fixed pool slot.
    let read_generation = if cache_active {
        disk_write_generation(disk_id)
    } else {
        0
    };

    let result = if readahead > 0 {
        if fetch_bytes <= READAHEAD_BUF_BYTES {
            if let Some(mut lease) = acquire_readahead_slot() {
                let big_buf = readahead_slot_bytes(&mut lease, fetch_bytes);
                let ok = async_io::read_sectors_wait(
                    disk_id,
                    miss_lba,
                    total_fetch,
                    big_buf,
                    IO_OP_READAHEAD,
                );
                if ok {
                    overlay_cached_responsive(disk_id, miss_lba, total_fetch, big_buf);
                    let needed = miss_count as usize * 512;
                    let copy_end = needed.min(buf.len() - miss_offset);
                    buf[miss_offset..miss_offset + copy_end].copy_from_slice(&big_buf[..copy_end]);
                    if populate_after_read
                        && !changed_since(disk_id, read_generation, miss_lba, total_fetch)
                    {
                        populate_cached_responsive(
                            disk_id,
                            miss_lba,
                            total_fetch,
                            &big_buf[..fetch_bytes],
                            read_generation,
                        );
                    }
                    true
                } else {
                    false
                }
            } else {
                let mut big_buf = alloc::vec![0u8; fetch_bytes];
                let ok = async_io::read_sectors_wait(
                    disk_id,
                    miss_lba,
                    total_fetch,
                    &mut big_buf,
                    IO_OP_READAHEAD,
                );
                if ok {
                    overlay_cached_responsive(disk_id, miss_lba, total_fetch, &mut big_buf);
                    let needed = miss_count as usize * 512;
                    let copy_end = needed.min(buf.len() - miss_offset);
                    buf[miss_offset..miss_offset + copy_end].copy_from_slice(&big_buf[..copy_end]);
                    if populate_after_read
                        && !changed_since(disk_id, read_generation, miss_lba, total_fetch)
                    {
                        populate_cached_responsive(disk_id, miss_lba, total_fetch, &big_buf, read_generation);
                    }
                    true
                } else {
                    false
                }
            }
        } else {
            let mut big_buf = alloc::vec![0u8; fetch_bytes];
            let ok = async_io::read_sectors_wait(
                disk_id,
                miss_lba,
                total_fetch,
                &mut big_buf,
                IO_OP_READAHEAD,
            );
            if ok {
                overlay_cached_responsive(disk_id, miss_lba, total_fetch, &mut big_buf);
                let needed = miss_count as usize * 512;
                let copy_end = needed.min(buf.len() - miss_offset);
                buf[miss_offset..miss_offset + copy_end].copy_from_slice(&big_buf[..copy_end]);
                if populate_after_read && !changed_since(disk_id, read_generation, miss_lba, total_fetch) {
                    populate_cached_responsive(disk_id, miss_lba, total_fetch, &big_buf, read_generation);
                }
                true
            } else {
                false
            }
        }
    } else {
        // No readahead: read directly into caller buffer
        let ok = async_io::read_sectors_wait(
            disk_id,
            miss_lba,
            miss_count,
            &mut buf[miss_offset..],
            IO_OP_READ,
        );
        if ok && cache_active {
            let fetched_bytes = miss_count as usize * 512;
            if buf.len() >= miss_offset + fetched_bytes {
                overlay_cached_responsive(
                    disk_id,
                    miss_lba,
                    miss_count,
                    &mut buf[miss_offset..miss_offset + fetched_bytes],
                );
            }
            // Populate cache with small/random reads only. Large streaming reads
            // otherwise evict useful metadata and pay one cache insert per sector.
            if populate_after_read
                && !changed_since(disk_id, read_generation, miss_lba, total_fetch)
                && buf.len() >= miss_offset + fetched_bytes
            {
                populate_cached_responsive(
                    disk_id,
                    miss_lba,
                    miss_count,
                    &buf[miss_offset..miss_offset + fetched_bytes],
                    read_generation,
                );
            }
        }
        ok
    };

    if result && prefetch_count > 0 {
        async_io::prefetch_sectors(disk_id, prefetch_lba, prefetch_count);
    }

    result
}

/// Queue a best-effort background read into the block cache.
///
/// Filesystems use this for sequential readahead after they have already
/// returned the caller-visible bytes. If async workers are not running yet, the
/// request is simply ignored.
pub fn prefetch_sectors_on_disk(disk_id: u8, lba: u32, count: u32) {
    if count == 0 || !check_backend_io_bounds(disk_id, lba, count, "prefetch") {
        return;
    }
    async_io::prefetch_sectors(disk_id, lba, count);
}

/// Raw read without cache — dispatches to the active backend.
fn read_sectors_raw(lba: u32, count: u32, buf: &mut [u8]) -> bool {
    read_sectors_raw_for_disk(Attachment::capture(0), lba, count, buf)
}

fn read_sectors_raw_for_disk(attachment: Attachment, lba: u32, count: u32, buf: &mut [u8]) -> bool {
    let disk_id = attachment.disk;
    if !check_backend_io_bounds(disk_id, lba, count, "direct read") {
        return false;
    }
    if disk_id != 0 {
        let overrides = IO_OVERRIDES.lock();
        if !attachment.current() {
            return false;
        }
        if let Some(handler) = overrides.iter().find(|h| h.disk_id == disk_id) {
            let f = handler.read_fn;
            drop(overrides);
            return f(disk_id, lba, count, buf) && attachment.current();
        }
        // A physically removed disk has no handler. It must never alias
        // the primary controller, even after an outstanding I/O was queued.
        if blockdev::is_removable(disk_id) {
            return false;
        }
    }
    match unsafe { BACKEND } {
        StorageBackend::Ata => {
            let mut offset = 0usize;
            let mut remaining = count;
            let mut cur_lba = lba;
            while remaining > 0 {
                let batch = remaining.min(255) as u8;
                if !ata::read_sectors(cur_lba, batch, &mut buf[offset..]) {
                    return false;
                }
                offset += batch as usize * 512;
                cur_lba += batch as u32;
                remaining -= batch as u32;
            }
            true
        }
        StorageBackend::Ahci => ahci::read_sectors(lba, count, buf),
        StorageBackend::Nvme => nvme::read_sectors(lba, count, buf),
        StorageBackend::Scsi => scsi::read_sectors(0, lba, count, buf),
        #[cfg(target_arch = "aarch64")]
        StorageBackend::Mmio => mmio::read_sectors(lba, count, buf),
    }
}

/// Write `count` sectors starting at `lba` from `buf`.
///
/// Uses write-back caching: data is stored in the block cache as dirty sectors
/// and written to disk lazily during writeback. This makes writes extremely fast
/// (RAM speed) while maintaining read coherency.
///
/// Bulk writes go directly to disk. The write-back cache takes metadata and
/// pieces up to 32 KiB, such as the 8 KiB pages of a database. These come in
/// the thousands, and waiting for the disk after each one takes seconds on a
/// busy computer. Longer pieces would only push everything else out of it.
const WRITE_BACK_MAX_SECTORS: u32 = 64;

pub fn write_sectors(lba: u32, count: u32, buf: &[u8]) -> bool {
    write_sectors_on_disk(0, lba, count, buf)
}

/// Write `count` sectors to a specific physical disk from `buf`.
pub fn write_sectors_on_disk(disk_id: u8, lba: u32, count: u32, buf: &[u8]) -> bool {
    write_ordered(disk_id, lba, count, buf, crate::fs::blockcache::order::When::First)
}

/// Write entries of a folder. They reach the disk after what they refer to.
pub(crate) fn write_entries_on_disk(
    disk_id: u8, lba: u32, count: u32, buf: &[u8], when: crate::fs::blockcache::order::When,
) -> bool {
    // Never past the cache, also with large clusters.
    buf.len() / 512 >= count as usize
        && (0..count).step_by(WRITE_BACK_MAX_SECTORS as usize).all(|at| {
            let n = (count - at).min(WRITE_BACK_MAX_SECTORS);
            write_ordered(disk_id, lba + at, n, &buf[at as usize * 512..(at + n) as usize * 512], when)
        })
}

fn write_ordered(
    disk_id: u8, lba: u32, count: u32, buf: &[u8], when: crate::fs::blockcache::order::When,
) -> bool {
    if read_only(disk_id) {
        return false;
    }
    if count == 0 {
        return true;
    }
    if buf.len() / 512 < count as usize || !check_backend_io_bounds(disk_id, lba, count, "write") {
        return false;
    }
    if crate::fs::blockcache::is_ready()
        && !crate::fs::blockcache::write_range_allows(disk_id, lba, count)
    {
        crate::serial_println!(
            "[storage] refusing write outside system partition: disk={} lba={} count={}",
            disk_id,
            lba,
            count
        );
        return false;
    }
    if network_block::owns(disk_id){return ordered_direct_write(disk_id,lba,count,||network_block::write(disk_id,lba,count,buf));}
    IO_OPS_TOTAL.fetch_add(1, Ordering::Relaxed);

    let cache_active = crate::fs::blockcache::is_ready();
    let data_len = count as usize * 512;

    // Write-back path: small writes go to cache, bulk writes bypass.
    if cache_active && count <= WRITE_BACK_MAX_SECTORS && buf.len() >= data_len {
        if crate::fs::blockcache::should_flush_before_write_back(disk_id, count) {
            crate::fs::blockcache::writeback_relieve(disk_id);
        }
        note_disk_write(disk_id, lba, count as u64);
        crate::fs::blockcache::write_back_as(disk_id, lba, count, &buf[..data_len], when);
        return true;
    }

    ordered_direct_write(disk_id, lba, count, || {
        async_io::write_sectors_wait(disk_id, lba, count, buf, IO_OP_WRITE)
    })
}

/// A pending writeback snapshot can otherwise reach the drive *after* a
/// newer streaming or raw write and silently undo it. Order submission
/// through cache invalidation with the snapshot on this disk. No spinlock
/// is held across I/O. Internal writeback and pager I/O bypass this path.
pub(crate) fn ordered_direct_write(
    disk_id: u8, lba: u32, count: u32, write: impl FnOnce() -> bool,
) -> bool {
    let _guard = crate::fs::blockcache::enter_writeback(disk_id);
    let ok = write();
    crate::fs::blockcache::finish_direct_write(disk_id, lba, count, ok);
    ok
}

/// Raw write without cache — dispatches to the active backend.
fn write_sectors_raw(lba: u32, count: u32, buf: &[u8]) -> bool {
    write_sectors_raw_for_disk(Attachment::capture(0), lba, count, buf)
}

fn write_sectors_raw_for_disk(attachment: Attachment, lba: u32, count: u32, buf: &[u8]) -> bool {
    let disk_id = attachment.disk;
    if read_only(disk_id) {
        return false;
    }
    if !check_backend_io_bounds(disk_id, lba, count, "direct write") {
        return false;
    }
    if disk_id != 0 {
        let overrides = IO_OVERRIDES.lock();
        if !attachment.current() {
            return false;
        }
        if let Some(handler) = overrides.iter().find(|h| h.disk_id == disk_id) {
            let f = handler.write_fn;
            drop(overrides);
            return f(disk_id, lba, count, buf) && attachment.current();
        }
        // A physically removed disk has no handler. It must never alias
        // the primary controller, even after an outstanding I/O was queued.
        if blockdev::is_removable(disk_id) {
            return false;
        }
    }
    match unsafe { BACKEND } {
        StorageBackend::Ata => {
            let mut offset = 0usize;
            let mut remaining = count;
            let mut cur_lba = lba;
            while remaining > 0 {
                let batch = remaining.min(255) as u8;
                if !ata::write_sectors(cur_lba, batch, &buf[offset..]) {
                    return false;
                }
                offset += batch as usize * 512;
                cur_lba += batch as u32;
                remaining -= batch as u32;
            }
            true
        }
        StorageBackend::Ahci => ahci::write_sectors(lba, count, buf),
        StorageBackend::Nvme => nvme::write_sectors(lba, count, buf),
        StorageBackend::Scsi => scsi::write_sectors(0, lba, count, buf),
        #[cfg(target_arch = "aarch64")]
        StorageBackend::Mmio => mmio::write_sectors(lba, count, buf),
    }
}

/// Foreground raw write to the default storage device.
pub fn write_sectors_direct(lba: u32, count: u32, buf: &[u8]) -> bool {
    ordered_direct_write(0, lba, count, || issue_direct_write(0, lba, count, buf))
}

/// A pinned swap extent has no dirty file data. Do not retain duplicate
/// copies of evicted pages in the block cache or speculate on nearby pages.
pub(crate) fn read_swap_sectors(disk_id: u8, lba: u32, count: u32, buf: &mut [u8]) -> bool {
    count != 0 && buf.len() / 512 >= count as usize
        && check_backend_io_bounds(disk_id, lba, count, "swap-in")
        && async_io::read_sectors_wait(disk_id, lba, count, buf, IO_OP_READ)
}

/// Internal writeback and pinned swap only. Never reacquire the snapshot
/// guard or discard a sector that became dirty during a snapshot write.
pub fn write_sectors_direct_on_disk(disk_id: u8, lba: u32, count: u32, buf: &[u8]) -> bool {
    let ok = issue_direct_write(disk_id, lba, count, buf);
    note_disk_write(disk_id, lba, count as u64);
    crate::fs::blockcache::large_reads::invalidate(disk_id, lba, count as u64);
    ok
}

/// Write runs of sectors for a writeback, each as `write_sectors_direct_on_disk`
/// does, and tell which ones worked.
pub(crate) fn write_back_runs(disk_id: u8, runs: &[(u32, &[u8])]) -> alloc::vec::Vec<bool> {
    let together = runs.len() > 1 && nvme::owns(disk_id) && runs.iter().all(|(lba, data)| {
        let count = (data.len() / 512) as u32;
        count != 0 && check_backend_io_bounds(disk_id, *lba, count, "writeback")
            && crate::fs::blockcache::write_range_allows(disk_id, *lba, count)
    });
    if !together {
        return runs.iter().map(|(lba, data)| {
            write_sectors_direct_on_disk(disk_id, *lba, (data.len() / 512) as u32, data)
        }).collect();
    }
    let ok = nvme::write_runs(disk_id, runs);
    for (lba, data) in runs {
        let count = (data.len() / 512) as u64;
        note_disk_write(disk_id, *lba, count);
        crate::fs::blockcache::large_reads::invalidate(disk_id, *lba, count);
    }
    alloc::vec![ok; runs.len()]
}

fn issue_direct_write(disk_id: u8, lba: u32, count: u32, buf: &[u8]) -> bool {
    if read_only(disk_id) {
        return false;
    }
    if count == 0 {
        return true;
    }
    if buf.len() / 512 < count as usize || !check_backend_io_bounds(disk_id, lba, count, "writeback") {
        return false;
    }
    if crate::fs::blockcache::is_ready()
        && !crate::fs::blockcache::write_range_allows(disk_id, lba, count)
    {
        crate::serial_println!(
            "[storage] refusing direct write outside system partition: disk={} lba={} count={}",
            disk_id,
            lba,
            count
        );
        return false;
    }
    async_io::write_sectors_wait(disk_id, lba, count, buf, IO_OP_WRITEBACK)
}

/// Flush storage write cache to persistent media.
pub fn flush() {
    flush_disk(0);
}

/// Flush a specific disk's hardware write cache to persistent media when the
/// active backend supports it.
pub fn flush_disk(disk_id: u8) {
    let _ = flush_disk_checked(disk_id);
}

pub(crate) fn flush_disk_checked(disk_id: u8) -> bool {
    use crate::fs::blockcache::order;
    let written = order::before_flush(disk_id);
    let done = flush_disk_now(disk_id);
    if done {
        #[cfg(feature = "kunit")]
        let _ = crate::fs::exfat::links_test::flushed(disk_id);
        order::after_flush(disk_id, written);
    }
    done
}

fn flush_disk_now(disk_id: u8) -> bool {
    if network_block::owns(disk_id){return network_block::flush(disk_id);}
    #[cfg(all(target_arch = "x86_64", not(test)))]
    if let Some(done) = crate::drivers::nt::flush(disk_id) {
        return done;
    }
    if blockdev::is_removable(disk_id) {
        if ahci::hotplug::owns(disk_id) {
            return ahci::flush_disk(disk_id);
        }
        #[cfg(target_arch = "x86_64")]
        return crate::drivers::usb::storage::flush(disk_id)
            .unwrap_or_else(|| has_io_override(disk_id));
        #[cfg(target_arch = "aarch64")]
        return crate::drivers::usb::storage::flush(disk_id).unwrap_or(false);
    }
    if disk_id == 0 && matches!(unsafe { BACKEND }, StorageBackend::Ata) {
        return ata::flush();
    }
    #[cfg(target_arch = "aarch64")]
    if disk_id == 0 && matches!(unsafe { BACKEND }, StorageBackend::Mmio) {
        return mmio::flush();
    }
    let nvme = nvme::owns(disk_id);
    let scsi = scsi::owns(disk_id);
    if !nvme && !scsi && !matches!(unsafe { BACKEND }, StorageBackend::Ahci) && !ahci::owns(disk_id) {
        return true;
    }
    let generation = disk_write_generation(disk_id);
    let flushed = DISK_FLUSHED_GENERATION.get(disk_id as usize);
    // Secondary ARM disk probes can bypass the cache generation counters.
    #[cfg(target_arch = "aarch64")]
    let flushed = if nvme && disk_id != 0 { None } else { flushed };
    if flushed.is_some_and(|last| last.load(Ordering::Acquire) == generation) {
        return true;
    }

    let use_legacy_lock = disk_id != 0 && io_lock_required(disk_id, IO_OP_FLUSH);
    if use_legacy_lock {
        io_lock_acquire(IoLockOp::new(IO_OP_FLUSH, disk_id, 0, 0));
    }
    let ok = match (nvme, scsi) {
        (true, _) => nvme::flush(disk_id),
        (_, true) => scsi::flush(disk_id),
        _ => ahci::flush_disk(disk_id),
    };
    if use_legacy_lock {
        io_lock_release();
    }
    if ok {
        if let Some(last) = flushed {
            last.fetch_max(generation, Ordering::AcqRel);
        }
    } else {
        // A temporary timeout must not disable all future cache barriers.
        crate::serial_println!("[storage] flush failed on disk={}, pending retry", disk_id);
    }
    ok
}

// ── HAL integration ─────────────────────────────────────────────────────────

use crate::drivers::hal::{Driver, DriverError, DriverType};
use alloc::boxed::Box;

// A block device cannot round up a partial buffer for DMA or silently
// truncate the high bits of an offset.
pub(crate) fn sector_range(offset: usize, len: usize) -> Option<(u32, u32)> {
    if (offset | len) & 511 != 0 {
        return None;
    }
    let lba = u32::try_from(offset / 512).ok()?;
    let count = u32::try_from(len / 512).ok()?;
    lba.checked_add(count.saturating_sub(1))?;
    Some((lba, count))
}

struct StorageHalDriver {
    name: &'static str,
}

impl Driver for StorageHalDriver {
    fn name(&self) -> &str {
        self.name
    }
    fn driver_type(&self) -> DriverType {
        DriverType::Block
    }
    fn init(&mut self) -> Result<(), DriverError> {
        Ok(())
    }
    fn read(&self, offset: usize, buf: &mut [u8]) -> Result<usize, DriverError> {
        let (lba, count) = sector_range(offset, buf.len()).ok_or(DriverError::InvalidArgument)?;
        if read_sectors(lba, count, buf) {
            Ok(count as usize * 512)
        } else {
            Err(DriverError::IoError)
        }
    }
    fn write(&self, offset: usize, buf: &[u8]) -> Result<usize, DriverError> {
        let (lba, count) = sector_range(offset, buf.len()).ok_or(DriverError::InvalidArgument)?;
        if write_sectors(lba, count, buf) {
            Ok(count as usize * 512)
        } else {
            Err(DriverError::IoError)
        }
    }
    fn ioctl(&mut self, _cmd: u32, _arg: u32) -> Result<u32, DriverError> {
        Err(DriverError::NotSupported)
    }
}

/// Create a HAL Driver wrapper for the storage subsystem (called from driver probe).
pub(crate) fn create_hal_driver(name: &'static str) -> Option<Box<dyn Driver>> {
    Some(Box::new(StorageHalDriver { name }))
}

/// Probe for IDE controller (uses default ATA PIO backend).
#[cfg(target_arch = "x86_64")]
pub fn ide_probe(_pci: &crate::drivers::pci::PciDevice) -> Option<Box<dyn Driver>> {
    create_hal_driver("IDE Controller")
}

/// Synchronous ESP update. Only a volume validated by the FAT boot probe
/// can authorize this path. Never widen the general write-back range.
pub(crate) fn write_esp_sectors(esp: &crate::fs::fat::esp::Esp, lba: u32, data: &[u8]) -> bool {
    let disk = esp.reader().device_id as u8;
    if read_only(disk) {
        return false;
    }
    let count = (data.len() / 512) as u32;
    if data.len() % 512 != 0
        || !esp.permits(lba, count)
        || !check_backend_io_bounds(disk, lba, count, "ESP")
    {
        return false;
    }
    IO_OPS_TOTAL.fetch_add(1, Ordering::Relaxed);
    ordered_direct_write(disk, lba, count, || {
        async_io::write_sectors_wait(disk, lba, count, data, IO_OP_WRITE)
    })
}

/// Whether nothing can be written on this medium, because of its reader or a
/// switch on it
pub(crate) fn read_only(disk: u8) -> bool {
    #[cfg(target_arch = "x86_64")]
    if crate::drivers::rts522a::native::read_only(disk) {
        return true;
    }
    sdhci::read_only(disk)
}
