//! fork() helpers — snapshot parent state, copy fields to child, exec update.

use super::{get_cpu_id, SCHEDULER};
use crate::memory::address::PhysAddr;

mod pending;
pub(crate) use pending::{store_pending_fork, take_current_fork};

/// Snapshot of a thread's state needed for fork().
/// File references are acquired before taking the scheduler lock. The
/// snapshot owns them until the child receives the table or fork fails.
pub struct ForkSnapshot {
    pub pd: PhysAddr,
    pub abi: crate::task::abi::AbiPersonality,
    pub brk: u64,
    pub brk_start: u64,
    pub args: Option<alloc::sync::Arc<str>>,
    pub cwd: [u8; 512],
    pub linux_rootfs: [u8; 512],
    pub linux_exe: Option<alloc::sync::Arc<str>>,
    pub linux_fs_base: u64,
    pub user_gs_base: u64,
    pub capabilities: crate::task::capabilities::CapSet,
    pub app_id: [u8; 64],
    pub origin: Option<alloc::sync::Arc<str>>,
    pub system_image: u32,
    pub uid: u16,
    pub gid: u16,
    pub linux_identity: crate::task::linux_identity::LinuxIdentity,
    pub linux_real_uid: u16,
    pub linux_saved_uid: u16,
    pub linux_fs_uid: u16,
    pub linux_real_gid: u16,
    pub linux_saved_gid: u16,
    pub linux_fs_gid: u16,
    pub stdout_pipe: u32,
    pub stdin_pipe: u32,
    pub pty_id: u32,
    pub fpu_data: [u8; crate::task::thread::FPU_STATE_SIZE],
    pub mmap_next: u64,
    pub user_pages: u32,
    pub priority: u8,
    pub name: [u8; 32],
    pub(crate) files: super::InheritedFiles,
    pub signals: crate::ipc::signal::SignalState,
    pub parent_tid: u32,
}

/// Capture the current thread state without nesting VFS under the scheduler.
pub fn current_thread_fork_snapshot() -> Option<ForkSnapshot> {
    let files = super::InheritedFiles::fork()?;
    super::fpu::store_live();
    crate::sched_diag::set(get_cpu_id(), crate::sched_diag::PHASE_GET_THREAD_INFO);
    let guard = SCHEDULER.lock();
    let sched = guard.as_ref()?;
    let cpu = get_cpu_id();
    let idx = sched.current_idx(cpu)?;
    let thread = &sched.threads[idx];
    let pd = thread.page_directory?;
    Some(ForkSnapshot {
        pd,
        abi: thread.abi,
        brk: thread.brk,
        brk_start: thread.brk_start,
        args: thread.args.clone(),
        cwd: thread.cwd,
        linux_rootfs: thread.linux_rootfs,
        linux_exe: thread.linux_exe.clone(),
        linux_fs_base: thread.linux_fs_base,
        user_gs_base: thread.user_gs_base,
        capabilities: thread.capabilities,
        app_id: thread.app_id,
        origin: thread.origin.clone(),
        // The child goes on with the same code. Programs of other systems never
        // act for the tool that started them.
        system_image: if thread.abi == crate::task::abi::AbiPersonality::AnyOs { thread.system_image } else { 0 },
        uid: thread.uid,
        gid: thread.gid,
        linux_identity: thread.linux_identity.clone(),
        linux_real_uid: thread.linux_real_uid,
        linux_saved_uid: thread.linux_saved_uid,
        linux_fs_uid: thread.linux_fs_uid,
        linux_real_gid: thread.linux_real_gid,
        linux_saved_gid: thread.linux_saved_gid,
        linux_fs_gid: thread.linux_fs_gid,
        stdout_pipe: thread.stdout_pipe,
        stdin_pipe: thread.stdin_pipe,
        pty_id: thread.pty_id,
        fpu_data: thread.fpu_state.data,
        mmap_next: thread.mmap_next,
        user_pages: thread.user_pages,
        priority: thread.priority,
        name: thread.name,
        files,
        signals: thread.signals.clone(),
        parent_tid: thread.tid,
    })
}

/// Set the FPU state on a thread (for fork child).
pub fn set_thread_fpu_state(tid: u32, data: &[u8; crate::task::thread::FPU_STATE_SIZE]) {
    let mut guard = SCHEDULER.lock();
    let sched = match guard.as_mut() {
        Some(s) => s,
        None => return,
    };
    if let Some(thread) = sched.thread_by_tid_mut(tid) {
        thread.fpu_state.data = *data;
    }
}

/// Set mmap_next on a thread (for fork child).
pub fn set_thread_mmap_next(tid: u32, val: u64) {
    let mut guard = SCHEDULER.lock();
    let sched = match guard.as_mut() {
        Some(s) => s,
        None => return,
    };
    if let Some(thread) = sched.thread_by_tid_mut(tid) {
        thread.mmap_next = val;
    }
}

/// Set user_pages count on a thread (for fork child).
pub fn set_thread_user_pages(tid: u32, val: u32) {
    let mut guard = SCHEDULER.lock();
    let sched = match guard.as_mut() {
        Some(s) => s,
        None => return,
    };
    if let Some(thread) = sched.thread_by_tid_mut(tid) {
        thread.user_pages = val;
    }
}

/// Update thread state for exec(): new PD, reset brk/mmap/fpu.
pub fn exec_update_thread(tid: u32, new_pd: PhysAddr, brk: u64, user_pages: u32) {
    let mut guard = SCHEDULER.lock();
    let sched = match guard.as_mut() {
        Some(s) => s,
        None => return,
    };
    if let Some(thread) = sched.thread_by_tid_mut(tid) {
        thread.page_directory = Some(new_pd);
        #[cfg(target_arch = "x86_64")]
        {
            thread.pcid = crate::memory::virtual_mem::allocate_pcid();
            let pcid = thread.pcid as u64;
            thread.context.set_page_table(new_pd.as_u64() | pcid);
        }
        #[cfg(target_arch = "aarch64")]
        thread.context.set_page_table(new_pd.as_u64());
        thread.brk = brk;
        thread.brk_start = brk;
        thread.pd_shared = false;
        // Linux clears clear_child_tid across execve; otherwise the exiting
        // replacement image can corrupt four bytes at a stale TLS address.
        thread.linux_clear_child_tid = 0;
        thread.linux_identity.exec();
        thread.linux_job.execed = true;
        // ASLR: randomize the mmap base within [0x20000000, 0x20000000 + 16 MiB)
        let mmap_rand =
            crate::task::loader::random_page_offset(crate::task::loader::ASLR_MMAP_MAX_PAGES);
        thread.mmap_next =
            crate::memory::user_vmap::MMAP_BASE.wrapping_add(mmap_rand as u64 * 4096);
        thread.fpu_state = crate::task::thread::FxState::new_default();
        super::fpu::forget_live(tid);
        thread.user_pages = user_pages;
        thread.context.checksum = thread.context.compute_checksum();
    }
}
