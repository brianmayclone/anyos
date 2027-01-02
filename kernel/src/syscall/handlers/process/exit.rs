/// sys_exit - Terminate the current process
pub fn sys_exit(status: u32) -> u32 {
    finish_exit(status, false)
}

pub(crate) fn linux_thread_exit(status: u32) -> u32 {
    finish_exit(status, true)
}

fn finish_exit(status: u32, linux_thread_only: bool) -> u32 {
    // Single atomic lock acquisition — no TOCTOU gaps between reads
    let (tid, pd, _) = crate::task::scheduler::current_exit_info();
    crate::debug_println!("sys_exit({}) TID={}", status, tid);

    let leader = linux_thread_only && crate::task::scheduler::begin_linux_leader_exit(status);
    crate::syscall::linux::release_robust_list();

    // Close all open file descriptors and decref global resources.
    // Must happen before destroying the page directory.
    {
        use crate::fs::fd_table::FdKind;
        let closed = crate::task::scheduler::close_all_fds_for_thread(tid);
        for kind in closed.iter().map(|entry| &entry.kind) {
            match kind {
                FdKind::File { global_id } => {
                    crate::fs::vfs::decref(*global_id);
                }
                FdKind::PipeRead { pipe_id } => {
                    crate::ipc::anon_pipe::decref_read(*pipe_id);
                }
                FdKind::PipeWrite { pipe_id } => {
                    crate::ipc::anon_pipe::decref_write(*pipe_id);
                }
                FdKind::PipeReadWrite { pipe_id } => {
                    crate::ipc::anon_pipe::decref_duplex(*pipe_id);
                }
                FdKind::UnixPty { end } => { end.decref(); }
                FdKind::LinuxProc { file, pid, .. } => crate::syscall::linux::release_proc_fd(*file, *pid),
                FdKind::LinuxPath { id } => {
                    crate::syscall::linux::path_decref(*id);
                }
                FdKind::LinuxEvent { id } => {
                    crate::syscall::linux::event_decref(*id);
                }
                FdKind::LinuxSocket { socket_id } => {
                    crate::syscall::linux::socket_decref(*socket_id);
                }
                FdKind::Tty
                | FdKind::PtySlave { .. }
                | FdKind::LinuxFramebuffer { .. }
                | FdKind::None => {}
            }
        }
    }

    // Write back while the user's address space is still active.
    // The VMA registry drops backing metadata on final PD retirement.
    if let Some(pd_phys) = pd {
        crate::syscall::linux::shared_mmap_writeback_on_exit(pd_phys);
    }

    // pthread_join returns from here on, and the program may take memory away.
    let clear_child_tid = crate::task::scheduler::current_thread_linux_clear_child_tid();
    if clear_child_tid != 0 {
        let _ = super::copy_to_user_bytes(clear_child_tid, &0u32.to_ne_bytes(), 4);
        crate::syscall::linux::futex_wake_addr(clear_child_tid, 1);
    }

    // A worker may join the leader or need EOF on its private descriptors.
    // Release those resources before waiting for the rest of the group.
    if linux_thread_only {
        if leader {
            crate::task::scheduler::finish_linux_leader();
            // What the others changed meanwhile, also if they were ended.
            if let Some(pd) = pd {
                crate::syscall::linux::shared_mmap_writeback_on_exit(pd);
            }
        }
        if let Some(pd) = pd {
            if !crate::task::scheduler::has_live_pd_siblings() {
                crate::syscall::linux::undo_semaphores(pd);
            }
        }
    }

    // Clean up TCP connections/listeners owned by this thread
    crate::net::tcp::cleanup_for_thread(tid);
    crate::net::udp::cleanup_for_thread(tid);

    // Switch to kernel CR3 before exit_current — the scheduler will destroy
    // the user page directory exclusively (in exit_current) after marking the
    // thread Terminated and setting page_directory = None.  Destroying here
    // would double-free the PML4 frame: exit_current still sees Some(pd) and
    // calls destroy_user_page_directory again, by which time the frame may
    // have been reallocated to a new process.
    if pd.is_some() {
        #[cfg(target_arch = "x86_64")]
        unsafe {
            let kernel_cr3 = crate::memory::virtual_mem::kernel_cr3();
            core::arch::asm!("mov cr3, {}", in(reg) kernel_cr3);
        }
        #[cfg(target_arch = "aarch64")]
        unsafe {
            // ARM64: switch TTBR0_EL1 to kernel page table before destroying user PD
            let kernel_ttbr = crate::memory::virtual_mem::kernel_cr3();
            core::arch::asm!(
                "msr ttbr0_el1, {}",
                "isb",
                in(reg) kernel_ttbr,
                options(nostack),
            );
        }
    }

    crate::task::scheduler::exit_current(status);
    0 // unreachable
}
