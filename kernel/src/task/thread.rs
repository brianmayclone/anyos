//! Thread data structure and lifecycle state management.
//!
//! Each thread has a unique TID, a kernel stack, a saved CPU context for context switching,
//! and optional per-process state (page directory, heap break, arguments).

use crate::fs::fd_table::FdTable;
use crate::ipc::signal::SignalState;
use crate::memory::address::PhysAddr;
use crate::sync::spinlock::Spinlock;
use alloc::sync::Arc;
use crate::task::abi::AbiPersonality;
use crate::task::capabilities::CapSet;
use crate::task::context::CpuContext;
use core::sync::atomic::{AtomicU32, Ordering};

const PAGE_SIZE: usize = 4096;

#[cfg(target_arch = "x86_64")]
use crate::memory::stacks::KernelStack;
#[cfg(target_arch = "aarch64")]
use PageAlignedStack as KernelStack;

/// A page-aligned kernel stack allocation.
///
/// The kernel heap allocator (`heap.rs`) ignores the `align` field in `Layout` and
/// returns the raw free-list pointer, so `alloc_zeroed(…, align=4096)` silently gives
/// back a non-page-aligned pointer.  `set_guard_page()` on a non-aligned pointer marks
/// a 4K page that also contains adjacent heap data → false-positive guard faults.
///
/// Work-around: allocate `size + PAGE_SIZE` extra bytes (standard alignment), then
/// manually round the pointer up to the next 4K boundary.  The guard page is
/// installed at that aligned pointer, which is guaranteed to be on a page owned
/// exclusively by this stack.
#[cfg(target_arch = "aarch64")]
struct PageAlignedStack {
    /// Original pointer returned by the allocator (may not be page-aligned).
    raw_ptr: *mut u8,
    /// Layout used for the raw allocation (for deallocation).
    raw_layout: core::alloc::Layout,
    /// Page-aligned pointer to the actual bottom of the usable stack.
    ptr: *mut u8,
    /// Stack size in bytes, including the first guard page.
    size: usize,
}

// SAFETY: the raw pointer is owned exclusively; no aliasing across threads.
#[cfg(target_arch = "aarch64")]
unsafe impl Send for PageAlignedStack {}
#[cfg(target_arch = "aarch64")]
unsafe impl Sync for PageAlignedStack {}

#[cfg(target_arch = "aarch64")]
impl PageAlignedStack {
    /// Allocate a zero-filled, page-aligned stack of `size` usable bytes.
    fn alloc(size: usize) -> Option<Self> {
        use alloc::alloc::{alloc_zeroed, Layout};
        // Over-allocate by PAGE_SIZE so we can align the usable region upward even
        // in the worst case (raw pointer just 1 byte past a page boundary).
        let raw_size = size + PAGE_SIZE;
        let raw_layout =
            Layout::from_size_align(raw_size, 1).expect("kernel stack raw layout invalid");
        let raw_ptr = unsafe { alloc_zeroed(raw_layout) };
        if raw_ptr.is_null() {
            return None;
        }
        // Round up to the next page boundary.
        let aligned = (raw_ptr as usize + PAGE_SIZE - 1) & !(PAGE_SIZE - 1);
        let ptr = aligned as *mut u8;
        Some(PageAlignedStack {
            raw_ptr,
            raw_layout,
            ptr,
            size,
        })
    }

    fn as_ptr(&self) -> *mut u8 {
        self.ptr
    }
    fn len(&self) -> usize {
        self.size
    }
}

#[cfg(target_arch = "aarch64")]
impl Drop for PageAlignedStack {
    fn drop(&mut self) {
        use alloc::alloc::dealloc;
        // Restore the guard page BEFORE freeing.
        // The heap writes an in-band FreeBlock header at raw_ptr on dealloc.
        // If raw_ptr == ptr (already aligned), that byte range is the guard page
        // (PRESENT=0) → PF inside the heap deallocator with lock held → deadlock.
        // restore_guard_page is a no-op if the page is already present, so it is
        // safe to call unconditionally here.
        let virt = crate::memory::address::VirtAddr::new(self.ptr as u64);
        crate::memory::virtual_mem::restore_guard_page(virt);
        unsafe {
            dealloc(self.raw_ptr, self.raw_layout);
        }
    }
}

static NEXT_TID: AtomicU32 = AtomicU32::new(1);

/// Where the numbers of programs begin. A program that was cut off leaves its
/// number in a lock file. After the next start another program, or even the
/// same one, must not have that number by chance and keep the lock alive.
pub(crate) fn scatter_numbers() {
    let mut seed = [0u8; 4];
    crate::random::fill_random(&mut seed);
    // Below 32768, the largest number of a classic Linux.
    NEXT_TID.fetch_max(1000 + u32::from_le_bytes(seed) % 24_000, Ordering::Relaxed);
}

/// The number of a process or thread of Windows, a multiple of four. Programs
/// keep flags in the two low bits, such as the locks of Microsoft Office. With
/// other numbers two threads look like the same owner.
fn next_windows_tid(next: &AtomicU32) -> u32 {
    loop {
        let first = next.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| {
            Some((n.wrapping_add(3) & !3).wrapping_add(1))
        });
        let tid = first.unwrap_or_else(|n| n).wrapping_add(3) & !3;
        if tid != 0 {
            return tid;
        }
    }
}

#[cfg(feature = "kunit")]
pub(crate) fn windows_numbers(ctx: &mut crate::kunit::TestContext) {
    let next = AtomicU32::new(5);
    let mut tids = [0; 3];
    tids.fill_with(|| next_windows_tid(&next));
    ctx.expect_true(tids == [8, 12, 16], "every thread of Windows has its own multiple of four");
    ctx.expect_true(next.load(Ordering::Relaxed) == 17, "other threads take the numbers after it");
    next.store(u32::MAX - 1, Ordering::Relaxed);
    ctx.expect_true(next_windows_tid(&next) == 4, "0 stays reserved when the numbers start again");
}

// ArchMode enum removed: all user threads run in 64-bit native long mode
// (CS=0x2B) since 32-bit user space was dropped. The previous Native64 /
// Compat32 distinction is no longer meaningful.

/// A newly created worker is blocked before it can safely run. A normal
/// blocked syscall already owns a runnable kernel continuation.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum WorkerStart {
    Normal,
    Preparing,
    PreparingSuspended,
    Suspended,
}

impl WorkerStart {
    pub(crate) fn preparing(self) -> bool {
        matches!(self, Self::Preparing | Self::PreparingSuspended)
    }
    /// Created suspended and not resumed yet
    pub(crate) fn waits(self) -> bool {
        matches!(self, Self::PreparingSuspended | Self::Suspended)
    }
}

/// Execution state of a thread in the scheduler.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum ThreadState {
    /// Eligible to be picked by the scheduler.
    Ready = 0,
    /// Currently executing on the CPU.
    Running = 1,
    /// Waiting for an event (e.g. waitpid) and not schedulable.
    Blocked = 2,
    /// Finished execution; awaiting reaping by the scheduler.
    Terminated = 3,
    /// Stopped by a signal (SIGTSTP/SIGSTOP). Not schedulable until SIGCONT.
    Stopped = 4,
}

impl ThreadState {
    #[inline]
    fn from_u8(v: u8) -> Self {
        match v {
            0 => ThreadState::Ready,
            1 => ThreadState::Running,
            2 => ThreadState::Blocked,
            3 => ThreadState::Terminated,
            _ => ThreadState::Stopped,
        }
    }
}

/// Some thread or process has ended since the scheduler last looked.
static ENDED: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

pub(crate) fn note_end() {
    ENDED.store(true, Ordering::Release);
}

pub(super) fn take_end() -> bool {
    ENDED.load(Ordering::Relaxed) && ENDED.swap(false, Ordering::AcqRel)
}

/// Atomic wrapper around `ThreadState` so the scheduler can read and update a
/// thread's state without holding the global scheduler lock — the prerequisite
/// for the Phase 4b per-CPU run-queue lock split. While the global lock still
/// guards every transition (today), `Relaxed` ordering is sufficient and the
/// behavior is identical to the previous plain field. `compare_exchange` is
/// provided for the lock-free transitions a later stage will need.
pub struct AtomicThreadState(core::sync::atomic::AtomicU8);

impl AtomicThreadState {
    #[inline]
    pub const fn new(s: ThreadState) -> Self {
        AtomicThreadState(core::sync::atomic::AtomicU8::new(s as u8))
    }
    #[inline]
    pub fn get(&self) -> ThreadState {
        ThreadState::from_u8(self.0.load(Ordering::Relaxed))
    }
    #[inline]
    pub fn set(&self, s: ThreadState) {
        // Scheduler-locked transitions are serialized. A remote exit_group
        // can terminate a CPU between the syscall's entry and its decision
        // to sleep. A subsequent block/wake must never resurrect that task.
        if self.get() != ThreadState::Terminated {
            self.0.store(s as u8, Ordering::Relaxed);
            if s == ThreadState::Terminated {
                note_end();
            }
        }
    }
    /// Atomic compare-and-set. Returns true on success. For the lock-free
    /// state transitions the per-CPU run-queue lock split (stage 5) will use.
    #[inline]
    #[allow(dead_code)]
    pub fn compare_exchange(&self, current: ThreadState, new: ThreadState) -> bool {
        self.0
            .compare_exchange(current as u8, new as u8, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }
}

/// `thread.state == ThreadState::X` / `!= X` read the atomic directly, so the
/// common comparison sites need no `.get()`. Assignments use `.set()` and
/// `match` uses `.get()`.
impl PartialEq<ThreadState> for AtomicThreadState {
    #[inline]
    fn eq(&self, other: &ThreadState) -> bool {
        self.get() == *other
    }
}

/// Size of the FPU/SSE/AVX save area.
/// 2688 bytes = XSAVE with x87 + SSE + AVX + AVX-512 at most: Intel needs
/// all of it, AMD 2432.
/// Without AVX-512 the first 832 are in use (512 legacy + 64 header + 256 YMM_Hi128).
/// Falls back to using only the first 512 bytes (FXSAVE) on CPUs without XSAVE.
pub const FPU_STATE_SIZE: usize = 2688;

/// Saved FPU/SSE/AVX state for XSAVE/XRSTOR (64-byte aligned).
/// On CPUs without XSAVE, only the first 512 bytes are used (FXSAVE format).
#[repr(C, align(64))]
pub struct FxState {
    pub data: [u8; FPU_STATE_SIZE],
}

impl FxState {
    /// Create a new FxState with default values (all exceptions masked).
    pub fn new_default() -> Self {
        let mut s = FxState {
            data: [0u8; FPU_STATE_SIZE],
        };
        // FCW (x87 control word) at offset 0: 0x037F = all x87 exceptions masked
        s.data[0] = 0x7F;
        s.data[1] = 0x03;
        // MXCSR (SSE control/status) at offset 24: 0x1F80 = all SSE exceptions masked
        s.data[24] = 0x80;
        s.data[25] = 0x1F;
        s
    }
}

impl Default for FxState {
    fn default() -> Self {
        Self::new_default()
    }
}

/// Native IDs, translated only at the LXE boundary. All threads of a
/// Linux process carry the same job state under the scheduler lock.
#[derive(Clone, Copy, Default)]
pub(crate) struct LinuxJob {
    pub pgid: u32,
    pub sid: u32,
    pub detached: bool,
    pub execed: bool,
}

/// Room for the current folder of a thread and the null byte after it.
pub const CWD_ROOM: usize = 512;

/// A kernel or user thread with its own stack, saved context, and process metadata.
pub struct Thread {
    pub tid: u32,
    pub state: AtomicThreadState,
    pub context: CpuContext,
    pub(crate) kernel_stack: KernelStack,
    pub priority: u8,
    /// Batch workers keep their normal priority but do not preempt a
    /// running task immediately when they wake from a blocking operation.
    pub(crate) batch: bool,
    pub(crate) wake_cpu_ticks: u32,
    /// Is new, or gave up its CPU by itself and was woken, at this tick, and
    /// has not run since. Such a thread may go on anywhere, even inside the kernel.
    pub(crate) woken_at: Option<u32>,
    /// How often it ended the rest of a CPU, for diagnostics.
    pub(crate) idle_starts: u32,
    /// An expired or short polling timeout should not displace equal-priority work.
    pub(crate) short_timeout: bool,
    pub name: [u8; 32],
    pub exit_code: Option<u32>,
    /// Thread blocked in `waitpid`/`waitpid_any` waiting for this thread's state change.
    pub exit_waiter_tid: Option<u32>,
    /// Prevent automatic reaping even when no blocking waiter exists.
    /// Used by non-blocking `WNOHANG` polling so exit status remains observable.
    pub retain_exit_status: bool,
    /// Native parent that polled this child. A poll by an unrelated TID sets
    /// retain_exit_status, but does not register the parent for a fault exit.
    pub parent_poll_tid: u32,
    /// A helper that answers through a pipe. Nobody asks for its exit status, so
    /// it does not keep its kernel stack for a waiter.
    pub unwatched_helper: bool,
    /// Gets the processes that its Linux programs leave behind, see
    /// `scheduler::services`.
    pub keeps_services: bool,
    pub is_user: bool,
    /// Stopped in its own code because the computer sleeps
    pub frozen: bool,
    /// How often a debugger or its own process suspended this thread
    pub(crate) suspends: u32,
    /// A signal stopped its Linux process.
    pub(crate) linux_stopped: bool,
    /// Stop signal or LINUX_CONTINUED that the parent has not collected, or 0
    pub(crate) linux_job_event: u32,
    /// Per-process page directory (None for kernel threads that share the kernel PD).
    pub page_directory: Option<PhysAddr>,
    /// Non-owning reference for the reaper until a remote CPU has switched away.
    pub retiring_pd: Option<PhysAddr>,
    /// Resource work queued before releasing the scheduler lock on exit.
    pub(crate) cleanup: super::cleanup::PendingCleanup,
    /// Scratch links for descendant discovery while SCHEDULER is held.
    pub(crate) cascade: super::scheduler::cascade::Link,
    /// A sibling won exit_group/exec. Unwind any in-flight kernel operation
    /// before detaching the address space at the next user return.
    pub linux_retire_requested: bool,
    /// While a Linux leader is exiting, the last worker supplies the status.
    /// This is private to teardown, not a waitable exit_code.
    pub(crate) linux_leader_exit: Option<u32>,
    /// External WXE termination. Unlike a retiring sibling this leader
    /// still owns the PD and must finish its own cleanup and exit status.
    pub(crate) windows_exit_requested: Option<u32>,
    pub(crate) worker_start: WorkerStart,
    /// Current program break (end of data/heap segment) for user processes.
    /// 64-bit virtual address; current user space still lives below 4 GiB
    /// but the field is widened to permit a future upper-half user layout.
    pub brk: u64,
    /// Lowest legal program break for this image. brk() may shrink back to this
    /// point, but not into the program's data/text mappings.
    pub brk_start: u64,
    /// Command line, set at spawn time. Shared with forked children.
    pub args: Option<Arc<str>>,
    /// Pipe ID for stdout redirection (0 = no pipe, write to serial).
    pub stdout_pipe: u32,
    /// Pipe ID for stdin redirection (0 = no pipe, stdin not available).
    pub stdin_pipe: u32,
    /// The pipes were given to this process, not inherited. Only then does
    /// its exit end them. Forked children and threads share the pipes of
    /// a process that may still use them.
    pub owns_stdout: bool,
    pub owns_stdin: bool,
    /// PTY slave backing fd 0/1/2 for interactive terminal sessions.
    pub pty_id: u32,
    /// Monotonic boot ticks at creation, retained across exec.
    pub created_ticks: u64,
    /// Stable across exec and independent of recycled TIDs and page tables.
    pub(crate) task_serial: u64,
    /// Linux workers share the serial of their process leader.
    pub(crate) process_serial: u64,
    /// CPU ticks consumed by this thread (incremented each scheduler tick while running).
    pub cpu_ticks: u32,
    /// CPU samples taken in kernel mode, a subset of cpu_ticks.
    #[cfg(target_arch = "x86_64")]
    pub kernel_ticks: u32,
    /// CPU time of normally exited Linux pthreads, accumulated by the leader.
    pub linux_retired_ticks: u64,
    /// The part of `linux_retired_ticks` spent in user mode.
    pub linux_retired_user: u64,
    /// CPU ticks and their user part of the children a Linux process waited for.
    pub linux_children_ticks: (u64, u64),
    /// Reaped PE32+ workers' kernel and user samples, held by their leader.
    #[cfg(target_arch = "x86_64")]
    pub windows_retired_ticks: (u64, u64),
    /// Saved FPU/SSE/AVX register state (XSAVE format).
    pub fpu_state: FxState,
    /// One-shot user return frame, owned by this child even if it is killed
    /// before the fork trampoline runs.
    pub(crate) pending_fork: Option<crate::task::loader::ForkChildRegs>,
    /// PIT tick at which a sleeping thread should be woken (None = not sleeping).
    pub wake_at_tick: Option<u32>,
    /// Exact end of a short wait, before that tick. 0: only the tick counts.
    /// While it waits for a kernel mutex: the address of that mutex, which no
    /// clock reaches, so that only its owner or the tick ends the sleep.
    pub(crate) short_wait: u64,
    /// It sleeps until some thread or process ends, or something else happens.
    pub(crate) awaits_end: bool,
    /// Remaining sleep ticks when stopped by SIGTSTP (restored on SIGCONT).
    pub sleep_remaining: u32,
    /// Sleeping in a Linux call that a signal ends early.
    pub(crate) signal_wake: bool,
    /// Signals that end this sleep although they are blocked, as in sigwait.
    pub(crate) signal_wait: u64,
    /// PIT tick at which this thread was terminated (for auto-reap grace period).
    pub terminated_at_tick: Option<u32>,
    /// True if this thread shares its page directory with another thread (intra-process child).
    /// When true, sys_exit must NOT destroy the page directory.
    pub pd_shared: bool,
    /// PCID (Process Context Identifier) for TLB tagging. 0 = kernel, 1-4095 = user.
    pub pcid: u16,
    /// Last CPU this thread ran on (updated every context switch).
    pub last_cpu: usize,
    /// Stable CPU affinity — set at spawn to `least_loaded_cpu()`.
    /// Wake-ups always target this CPU.  Only changed by the periodic
    /// load rebalancer when this CPU is genuinely overloaded.
    pub affinity_cpu: usize,
    pub(crate) cpu_mask: u64,
    pub(crate) process_mask: u64,
    /// True for per-CPU idle threads (never reaped, never killed, never enqueued).
    pub is_idle: bool,
    /// True for critical system threads (compositor) that must not be killed by RSP recovery.
    pub critical: bool,
    /// Cumulative bytes read from disk files (fd >= 3).
    pub io_read_bytes: u64,
    /// Cumulative bytes written to disk files (fd >= 3).
    pub io_write_bytes: u64,
    /// Cumulative bytes sent over the network (TCP + UDP payload).
    pub net_tx_bytes: u64,
    /// Cumulative bytes received from the network (TCP + UDP payload).
    pub net_rx_bytes: u64,
    /// Number of user-space pages mapped for this process (heap, stack, code).
    /// Excludes identity-mapped kernel pages and shared DLL pages.
    pub user_pages: u32,
    /// Next virtual address for mmap allocations (bump pointer in the mmap region).
    /// Starts at MMAP_BASE (0x20000000) and grows upward.
    /// 64-bit (widened together with `brk`).
    pub mmap_next: u64,
    /// Current working directory (null-terminated, max 511 chars).
    /// Defaults to "/" for kernel threads and non-bundle processes.
    /// For .app bundles, set to the bundle directory (or per Info.conf working_dir).
    pub cwd: [u8; CWD_ROOM],
    /// Capability bitmask — gates which syscalls this thread may invoke.
    /// Set from Info.conf for .app bundles, inherited (capped) for CLI programs.
    pub capabilities: CapSet,
    /// Immutable application identity assigned by the executable loader.
    /// Bundle processes use Info.conf `id`; children inherit it.
    pub app_id: [u8; 64],
    /// The file that the loader took, without links. Every thread keeps it.
    pub origin: Option<alloc::sync::Arc<str>>,
    /// Loader-derived system image identity, independent of title and Info.conf.
    pub system_image: u32,
    /// The sign-in at this computer that the program comes from, or 0. Only the
    /// desktop gives it, and children keep it. Services and sign-ins over the
    /// network have none.
    pub sign_in: u32,
    /// User ID — 0 = root, >=1000 for regular users.
    /// For Linux ABI threads this is the effective UID.
    pub uid: u16,
    /// Group ID — 0 = root/wheel, >=1000 for regular groups.
    /// For Linux ABI threads this is the effective GID.
    pub gid: u16,
    /// Limits below the rights of `uid`
    pub(crate) limits: crate::task::restriction::Limits,
    /// Linux real/saved/fs UID. The effective UID is stored in `uid` so native
    /// permission checks continue to use the active Linux credential.
    pub(crate) task_group: Option<alloc::sync::Arc<crate::task::scheduler::resources::TaskGroup>>,
    pub linux_identity: crate::task::linux_identity::LinuxIdentity,
    pub(crate) linux_job: LinuxJob,
    /// See `scheduler::AsSystem`
    pub(crate) as_system: bool,
    pub linux_real_uid: u16,
    pub linux_saved_uid: u16,
    pub linux_fs_uid: u16,
    /// Linux real/saved/fs GID. The effective GID is stored in `gid`.
    pub linux_real_gid: u16,
    pub linux_saved_gid: u16,
    pub linux_fs_gid: u16,
    /// Per-process file descriptor table (maps local FDs to global VFS slots / pipes).
    ///
    /// Behind its own `Spinlock` (inside an `Arc`) rather than protected by the
    /// global scheduler lock: FD syscalls (read/write/close/openat/dup/fcntl)
    /// are on the hottest LXE path and previously took the global IRQ-off
    /// scheduler spinlock just to reach this table, serializing all file I/O
    /// against scheduling on every CPU. The Arc gives the lock a stable heap
    /// address so a per-CPU pointer published at context switch lets the
    /// running thread reach its own table lock-free of the scheduler. Each
    /// thread still owns an independent table (fork/clone copy its contents),
    /// preserving the previous semantics.
    pub fd_table: Arc<Spinlock<FdTable>>,
    /// A terminated CLONE_FILES thread can remain in the scheduler until reaped.
    pub fd_table_released: bool,
    /// POSIX signal state: pending/blocked bitmasks and handler table.
    pub signals: SignalState,
    /// PR_SET_PDEATHSIG belongs to the calling task. A new task starts
    /// disarmed even when it inherits the parent's signal dispositions.
    pub(crate) linux_pdeathsig: u8,
    /// Process-wide PR_SET_CHILD_SUBREAPER. Copied only for new pthreads,
    /// retained on exec and initially clear for every fork.
    pub(crate) linux_subreaper: bool,
    /// TID of the parent process (set by fork/spawn, 0 for init/kernel threads).
    pub parent_tid: u32,
    /// WXE leaders and workers share an identity independent of recycled TIDs and page directories.
    #[cfg(target_arch = "x86_64")]
    pub(crate) windows_generation: u64,
    #[cfg(target_arch = "x86_64")]
    pub(crate) windows_parent_generation: u64,
    /// WXE execution-speed preference. None delegates the decision to the scheduler.
    #[cfg(target_arch = "x86_64")]
    pub(crate) windows_eco: Option<bool>,
    /// The same for the whole process. It holds for threads without their own.
    #[cfg(target_arch = "x86_64")]
    pub(crate) windows_process_eco: Option<bool>,
    /// Userspace ABI personality for syscall dispatch.
    pub abi: AbiPersonality,
    /// lxe rootfs backing Linux ABI path translation.
    pub linux_rootfs: [u8; 512],
    /// Resolved executable path in the Linux namespace, independent of argv[0].
    pub linux_exe: Option<alloc::sync::Arc<str>>,
    /// Linux x86_64 FS base used for glibc TLS.
    pub linux_fs_base: u64,
    /// User GS base for the Windows x64 TEB or Linux i386 TLS, otherwise zero.
    pub user_gs_base: u64,
    /// What a Windows driver sees as its current thread, zero for all others
    pub(crate) driver_thread: u64,
    /// Linux clear_child_tid userspace pointer for CLONE_CHILD_CLEARTID.
    pub linux_clear_child_tid: u64,
    /// Per-task futex list head in the task's current ABI. Never inherited.
    pub(crate) linux_robust_list: u64,
}

/// Default size of a thread's kernel-mode stack.
/// 2 MiB gives headroom for deep VFS/exFAT, compositor startup, DLL loading,
/// and IRQ frames landing on top of in-progress syscall stacks.
const KERNEL_STACK_SIZE: usize = 2 * 1024 * 1024; // 2 MiB per thread

/// Magic canary value placed just above the guard page of each kernel stack.
/// Written at `ptr + PAGE_SIZE`; if overwritten, the stack has grown into the guard zone.
pub const STACK_CANARY: u64 = 0xDEAD_BEEF_CAFE_BABE;

impl Thread {
    /// For a thread that has crashed: what `retiring_pd` has to be from now on. A driver's
    /// thread has no address space, but may visit the one of a program.
    pub(super) fn last_address_space(&mut self) -> Option<PhysAddr> {
        self.page_directory.take().or(self.retiring_pd)
    }

    /// User and group for native checks and for all credentials of Linux.
    pub(crate) fn set_identity(&mut self, uid: u16, gid: u16) {
        (self.uid, self.gid) = (uid, gid);
        self.linux_identity.leave_desktop();
        (self.linux_real_uid, self.linux_saved_uid, self.linux_fs_uid) = (uid, uid, uid);
        (self.linux_real_gid, self.linux_saved_gid, self.linux_fs_gid) = (gid, gid, gid);
    }

    /// User and group for what the thread itself does right now
    pub(crate) fn acts(&self) -> (u16, u16) {
        if self.as_system { (0, 0) } else { (self.uid, self.gid) }
    }

    /// User and group of the process, also while the thread runs as another user
    pub(crate) fn home_identity(&self) -> (u16, u16) {
        self.limits.home.unwrap_or((self.uid, self.gid))
    }

    /// The user whose programs this thread may stop or debug. An approved
    /// installation gets none of those of a user it acts for.
    pub(crate) fn controlling_uid(&self) -> u16 {
        let home = self.home_identity().0;
        if home == crate::task::users::windows_setup::UID { home } else { self.uid }
    }

    /// Nothing is left of the user it runs as: no identity that could grant
    /// anything, and for all who compare numbers one that nobody has.
    pub(crate) fn lose_rights(&mut self) {
        use crate::task::{restriction::Restriction, users::windows_setup::NOBODY};
        self.limits.current = Restriction::NOTHING;
        self.limits.lent = false;
        self.set_identity(NOBODY, NOBODY);
    }

    pub(crate) fn go_home(&mut self) {
        if let Some((uid, gid)) = self.limits.home.take() {
            self.set_identity(uid, gid);
        }
        self.limits.loan = 0;
        self.limits.lent = false;
    }

    /// CPU samples taken in user mode.
    pub(crate) fn user_ticks(&self) -> u64 {
        #[cfg(target_arch = "x86_64")]
        return self.cpu_ticks.wrapping_sub(self.kernel_ticks) as u64;
        #[cfg(not(target_arch = "x86_64"))]
        return self.cpu_ticks as u64;
    }

    #[inline]
    pub(crate) fn retirement_requested(&self) -> bool {
        self.linux_retire_requested || self.windows_exit_requested.is_some()
    }

    /// Before the scheduler knows the thread.
    pub(super) fn number_for_windows(&mut self) {
        self.tid = next_windows_tid(&NEXT_TID);
    }

    /// Create a new kernel thread that will begin executing at `entry`.
    ///
    /// The thread is initialized in the `Ready` state with its own kernel stack
    /// and a CPU context pointing to the entry function.
    pub fn new(entry: extern "C" fn(), priority: u8, name: &str) -> Option<Self> {
        Self::with_stack(entry, priority, name, KERNEL_STACK_SIZE)
    }

    /// Threads that join a running program, and kernel workers that opt in,
    /// use a smaller guarded stack. Its memory is in use as long as the thread
    /// lives, and a browser needs hundreds of threads. The deepest use
    /// measured there, with DLL loading and process creation, was 86 KiB.
    pub(super) fn new_worker(
        entry: extern "C" fn(),
        priority: u8,
        name: &str,
    ) -> Option<Self> {
        let size = if cfg!(target_arch = "x86_64") {
            512 * 1024
        } else {
            KERNEL_STACK_SIZE
        };
        Self::with_stack(entry, priority, name, size)
    }

    /// The idle thread only enters the scheduler and interrupt handlers.
    /// Keep a dedicated guarded stack per CPU without committing 128 MiB
    /// just for the idle threads on a 64-way x86 machine.
    pub(super) fn new_idle(entry: extern "C" fn(), name: &str) -> Option<Self> {
        let size = if cfg!(target_arch = "x86_64") { 256 * 1024 } else { KERNEL_STACK_SIZE };
        Self::with_stack(entry, 0, name, size)
    }

    fn with_stack(entry: extern "C" fn(), priority: u8, name: &str, size: usize) -> Option<Self> {
        let mut tid = NEXT_TID.fetch_add(1, Ordering::Relaxed);
        // TID 0 is reserved as a sentinel ("no thread"). Skip it on wraparound.
        if tid == 0 {
            tid = NEXT_TID.fetch_add(1, Ordering::Relaxed);
        }

        let stack = KernelStack::alloc(size)?;
        let stack_top = stack.as_ptr() as u64 + stack.len() as u64;

        // Write canary at the first word ABOVE the guard page.
        // Layout (low → high): [guard page 4K | canary 8B | ... usable stack ... | stack_top]
        // The canary lives at ptr+PAGE_SIZE (PRESENT=1) and is safe to read back.
        unsafe {
            *((stack.as_ptr() as usize + PAGE_SIZE) as *mut u64) = STACK_CANARY;
        }

        // Mark the very bottom 4 KiB as a guard page (PRESENT=0, PTE_GUARD=1).
        // Stack overflows beyond the canary trigger an immediate detectable #PF.
        // On x86_64 the stack comes without this page.
        #[cfg(target_arch = "aarch64")]
        crate::memory::virtual_mem::set_guard_page(
            crate::memory::address::VirtAddr::new(stack.as_ptr() as u64),
        );

        // Write exit trampoline address at stack_top - 8 so that when the
        // entry function does `ret`, it returns into kernel_thread_exit()
        // instead of jumping to address 0 (which would cause a double fault).
        unsafe {
            *((stack_top - 8) as *mut u64) = kernel_thread_exit as *const () as u64;
        }

        // Set up initial context so that when we "switch" to this thread,
        // it starts executing at `entry`.
        let mut context = CpuContext::default();
        #[cfg(target_arch = "x86_64")]
        {
            // RSP is set to stack_top - 8 for proper 16-byte ABI alignment:
            // the push+ret in context_switch results in RSP = (stack_top - 8)
            // at function entry, which satisfies RSP % 16 == 8.
            context.rip = entry as *const () as u64;
            context.rsp = stack_top - 8;
            context.rbp = stack_top;
            context.rflags = 0x202; // IF (interrupts enabled) + reserved bit 1
            // Never the current page directory: a thread started from a system
            // call would keep running on the caller's after the caller ended.
            // User threads replace this before they run.
            context.cr3 = crate::memory::virtual_mem::kernel_cr3();
        }
        #[cfg(target_arch = "aarch64")]
        {
            context.set_pc(entry as *const () as u64);
            // ARM64 enters the thread body via `br pc`, not `ret`.
            // LR must therefore point at the kernel exit trampoline so a plain
            // `ret` from the entry function terminates the thread cleanly.
            context.x[30] = kernel_thread_exit as *const () as u64;
            // The AArch64 ABI requires SP to stay 16-byte aligned at public
            // function boundaries. Unlike x86_64 there is no synthetic
            // "return-address-on-stack" convention to emulate here.
            context.set_sp(stack_top);
            // Start with an empty frame chain.
            context.x[29] = 0;
            // PSTATE: EL1h with interrupts unmasked for kernel threads.
            context.set_flags(0x0);
            // Use the current page table base (kernel TTBR0_EL1)
            let ttbr0: u64;
            unsafe {
                core::arch::asm!("mrs {}, ttbr0_el1", out(reg) ttbr0, options(nomem, nostack));
            }
            context.set_page_table(ttbr0);
        }
        // Recompute checksum after modifying fields above
        context.checksum = context.compute_checksum();

        // Copy name
        let mut name_buf = [0u8; 32];
        let bytes = name.as_bytes();
        let len = bytes.len().min(31);
        name_buf[..len].copy_from_slice(&bytes[..len]);

        static NEXT_SERIAL: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(1);
        let task_serial = NEXT_SERIAL.fetch_add(1, Ordering::Relaxed);
        Some(Thread {
            tid,
            task_serial,
            process_serial: task_serial,
            state: AtomicThreadState::new(ThreadState::Ready),
            context,
            kernel_stack: stack,
            priority,
            batch: false,
            wake_cpu_ticks: 0,
            woken_at: None,
            idle_starts: 0,
            short_timeout: false,
            name: name_buf,
            exit_code: None,
            exit_waiter_tid: None,
            retain_exit_status: false,
            parent_poll_tid: 0,
            unwatched_helper: false,
            keeps_services: false,
            is_user: false,
            frozen: false,
            suspends: 0,
            linux_stopped: false,
            linux_job_event: 0,
            page_directory: None,
            retiring_pd: None,
            cleanup: Default::default(),
            cascade: Default::default(),
            linux_retire_requested: false,
            linux_leader_exit: None,
            windows_exit_requested: None,
            worker_start: WorkerStart::Normal,
            brk: 0,
            brk_start: 0,
            args: None,
            stdout_pipe: 0,
            stdin_pipe: 0,
            owns_stdout: false,
            owns_stdin: false,
            pty_id: 0,
            created_ticks: crate::arch::hal::timer_current_ticks64(),
            cpu_ticks: 0,
            #[cfg(target_arch = "x86_64")]
            kernel_ticks: 0,
            linux_retired_ticks: 0,
            linux_retired_user: 0,
            linux_children_ticks: (0, 0),
            #[cfg(target_arch = "x86_64")]
            windows_retired_ticks: (0, 0),
            fpu_state: FxState::new_default(),
            pending_fork: None,
            wake_at_tick: None,
            short_wait: 0,
            awaits_end: false,
            sleep_remaining: 0,
            signal_wake: false,
            signal_wait: 0,
            terminated_at_tick: None,
            pd_shared: false,
            pcid: 0,
            last_cpu: 0,
            affinity_cpu: 0,
            cpu_mask: u64::MAX,
            process_mask: u64::MAX,
            is_idle: false,
            critical: false,
            io_read_bytes: 0,
            io_write_bytes: 0,
            net_tx_bytes: 0,
            net_rx_bytes: 0,
            user_pages: 0,
            mmap_next: 0x7000_0000,
            cwd: {
                let mut c = [0u8; CWD_ROOM];
                c[0] = b'/';
                c
            },
            capabilities: 0,
            app_id: [0; 64],
            origin: None,
            system_image: 0,
            sign_in: 0,
            uid: 0,
            gid: 0,
            limits: crate::task::restriction::Limits::NONE,
            task_group: None,
            linux_identity: crate::task::linux_identity::LinuxIdentity::initial(),
            linux_job: LinuxJob::default(),
            as_system: false,
            linux_real_uid: 0,
            linux_saved_uid: 0,
            linux_fs_uid: 0,
            linux_real_gid: 0,
            linux_saved_gid: 0,
            linux_fs_gid: 0,
            fd_table: Arc::new(Spinlock::new(FdTable::new())),
            fd_table_released: false,
            signals: SignalState::new(),
            linux_pdeathsig: 0,
            linux_subreaper: false,
            parent_tid: 0,
            #[cfg(target_arch = "x86_64")]
            windows_generation: 0,
            #[cfg(target_arch = "x86_64")]
            windows_eco: None,
            #[cfg(target_arch = "x86_64")]
            windows_process_eco: None,
            #[cfg(target_arch = "x86_64")]
            windows_parent_generation: 0,
            abi: AbiPersonality::AnyOs,
            linux_rootfs: [0u8; 512],
            linux_exe: None,
            linux_fs_base: 0,
            user_gs_base: 0,
            driver_thread: 0,
            linux_clear_child_tid: 0,
            linux_robust_list: 0,
        })
    }

    /// Return the top (highest address) of this thread's kernel stack.
    pub fn kernel_stack_top(&self) -> u64 {
        self.kernel_stack.as_ptr() as u64 + self.kernel_stack.len() as u64
    }

    /// Return the bottom (lowest usable address) of this thread's kernel stack.
    ///
    /// Returns `ptr + PAGE_SIZE` — the first byte above the guard page — NOT `ptr`
    /// itself.  `ptr` is the guard page (PRESENT=0); dereferencing it causes a #PF.
    /// This value is stored in `PER_CPU_STACK_BOTTOM` and read by the IRQ canary
    /// check (`idt.rs:*(stack_bottom as *const u64)`), so it must be dereferenceable.
    pub fn kernel_stack_bottom(&self) -> u64 {
        self.kernel_stack.as_ptr() as u64 + PAGE_SIZE as u64
    }

    /// Check if the stack canary is intact. Returns false if the stack overflowed.
    pub fn check_stack_canary(&self) -> bool {
        unsafe { *(self.kernel_stack_bottom() as *const u64) == STACK_CANARY }
    }

    /// Return the thread name as a UTF-8 string slice.
    pub fn name_str(&self) -> &str {
        let len = self.name.iter().position(|&b| b == 0).unwrap_or(32);
        core::str::from_utf8(&self.name[..len]).unwrap_or("???")
    }

    /// Print the memory layout of Thread fields (offsets of context and fpu_state).
    /// Called once at boot to verify XSAVE/FXSAVE can't corrupt CpuContext.
    pub fn print_layout_diagnostics(&self) {
        let base = self as *const Self as usize;
        let ctx_off = &self.context as *const CpuContext as usize - base;
        let fpu_off = self.fpu_state.data.as_ptr() as usize - base;
        let name_off = self.name.as_ptr() as usize - base;
        let size = core::mem::size_of::<Self>();
        crate::serial_verbose_println!(
            "  Thread layout: size={}, context@+{:#x}({}B), fpu@+{:#x}({}B), name@+{:#x}(32B)",
            size,
            ctx_off,
            core::mem::size_of::<CpuContext>(),
            fpu_off,
            FPU_STATE_SIZE,
            name_off,
        );
        // Check if xsave/fxsave area could overwrite context
        let fpu_end = fpu_off + FPU_STATE_SIZE;
        if (fpu_off < ctx_off + core::mem::size_of::<CpuContext>()) && (fpu_end > ctx_off) {
            crate::serial_verbose_println!(
                "  WARNING: fpu_state and context OVERLAP in Thread layout!"
            );
        }
        let gap = if fpu_off > ctx_off + core::mem::size_of::<CpuContext>() {
            fpu_off - (ctx_off + core::mem::size_of::<CpuContext>())
        } else if ctx_off > fpu_end {
            ctx_off - fpu_end
        } else {
            0
        };
        if gap == 0 {
            crate::serial_verbose_println!("  WARNING: no gap between fpu_state and context");
        }
    }
}

/// Trampoline for kernel threads: called when a kernel thread's entry function
/// returns via `ret`. Without this, the thread would jump to address 0.
/// This address is placed at stack_top - 8 during Thread::new() so it acts
/// as the return address for the entry function.
extern "C" fn kernel_thread_exit() {
    crate::task::scheduler::exit_current(0);
}
