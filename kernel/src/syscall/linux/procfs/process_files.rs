//! The files of one process in /proc: stat, status, cmdline, statm, auxv and maps.
use super::*;

pub(super) fn linux_proc_pid_stat(pid: u32) -> String {
    let Some(thread) = proc_thread(pid) else {
        return String::new();
    };
    let name = sanitize_comm(&thread.name);
    let state = proc_state_char(thread.state);
    // Linux reports both CPU time and field 22 (starttime) in USER_HZ.
    // Runtimes compare (pid, starttime) to detect recycled process IDs.
    let hz = crate::arch::hal::timer_frequency_hz().max(1);
    let utime = thread.cpu_ticks as u64 * 100 / hz;
    let starttime = thread.created_ticks.saturating_mul(100) / hz;
    let rss = thread.user_pages as u64;
    let vsize = rss.saturating_mul(4096);
    // Bionic reads field 28 to find the start of its own main stack.
    // Never return stack addresses for another process.
    let mut startstack = 0;
    if same_address_space(pid)
    {
        if let Some(pd) = crate::task::scheduler::current_thread_page_directory() {
            crate::memory::vma::edit_maps(pd, |maps| {
                startstack = maps.argv.map_or(0, |(addr, _)| addr);
            });
        }
    }
    let process = crate::task::scheduler::process_of(pid);
    let threads = process.as_ref().map_or(1, |p| p.threads);
    let (group, session) = process.and_then(|p| p.job).map_or((thread.tid, thread.tid), |job| {
        (crate::task::scheduler::linux_pid_visible(job.pgid), crate::task::scheduler::linux_pid_visible(job.sid))
    });
    format!(
        "{} ({}) {} {} {} {} 0 -1 0 0 0 0 0 {} 0 0 0 20 0 {} 0 {} {} {} 18446744073709551615 0 0 {} 0 0 0 0 0 0 0 0 0 17 0 0 0 0 0 0 0 0 0 0 0 0 0 0\n",
        thread.tid,
        name,
        state,
        thread.parent_tid,
        group,
        session,
        utime,
        threads,
        starttime,
        vsize,
        rss,
        startstack
    )
}

pub(super) fn linux_proc_pid_status(pid: u32) -> String {
    let Some(thread) = proc_thread(pid) else {
        return String::new();
    };
    let state = proc_state_name(thread.state);
    let uid = namespace::shown_owner(thread.uid as u32, true);
    let gid = namespace::shown_owner(thread.gid as u32, false);
    let process = crate::task::scheduler::process_of(pid);
    let (tgid, threads) = process.map_or((thread.tid, 1), |p| (crate::task::scheduler::linux_pid_visible(p.leader), p.threads));
    let mut status = format!(
        "Name:\t{}\nState:\t{}\nTgid:\t{}\nPid:\t{}\nPPid:\t{}\nTracerPid:\t0\nUid:\t{}\t{}\t{}\t{}\nGid:\t{}\t{}\t{}\t{}\nThreads:\t{}\n",
        sanitize_comm(&thread.name),
        state,
        tgid,
        thread.tid,
        thread.parent_tid,
        uid, uid, uid, uid,
        gid, gid, gid, gid,
        threads,
    );
    // Java waits for a handler of SIGQUIT here before it asks for a thread dump.
    if let Some(s) = crate::task::scheduler::signal_sets(pid) {
        status.push_str(&format!(
            "SigPnd:\t{:016x}\nShdPnd:\t{:016x}\nSigBlk:\t{:016x}\nSigIgn:\t{:016x}\nSigCgt:\t{:016x}\n",
            s.private, s.shared, s.blocked, s.ignored, s.caught,
        ));
    }
    // Container tools and entry scripts read their own privileges here.
    if pid == crate::task::scheduler::current_tid() {
        let id = crate::task::scheduler::current_linux_identity();
        let (permitted, effective) = if id.scope.is_none() && thread.uid == 0 {
            (id.root_permitted, id.root_effective)
        } else {
            (id.permitted, id.effective)
        };
        status.push_str(&format!(
            "CapInh:\t{:016x}\nCapPrm:\t{:016x}\nCapEff:\t{:016x}\nCapBnd:\t{:016x}\nCapAmb:\t{:016x}\nNoNewPrivs:\t{}\n",
            0, permitted, effective, id.bounding, 0, id.no_new_privs as u8,
        ));
    }
    #[cfg(target_arch = "x86_64")]
    if same_address_space(pid) {
        if let Some(pd) = crate::task::scheduler::current_thread_page_directory() {
            // Snapshot mapping provenance before walking page tables. The
            // caller may be a worker thread with no private memory charge.
            let mut regions = Vec::new();
            crate::memory::vma::edit_maps(pd, |maps| regions = maps.regions.clone());
            if !regions.is_empty() {
                let (mut size, mut anon, mut file, mut shmem) = (0, 0, 0, 0);
                for m in regions {
                    size += (m.end - m.start) / 1024;
                    let kb = crate::memory::virtual_mem::current_resident_pages(m.start, m.end) * 4;
                    match m.name.as_deref() {
                        Some(path) if path.starts_with("/dev/shm/") || path.starts_with("/memfd:") => shmem += kb,
                        Some(path) if path.starts_with('/') => file += kb,
                        _ if m.shared => shmem += kb,
                        _ => anon += kb,
                    }
                }
                let rss = anon + file + shmem;
                let swap = crate::memory::pager::swapped_pages(pd) * 4;
                status.push_str(&format!(
                    "VmSize:\t{size} kB\nVmRSS:\t{rss} kB\nRssAnon:\t{anon} kB\nRssFile:\t{file} kB\nRssShmem:\t{shmem} kB\nVmSwap:\t{swap} kB\n"
                ));
                return status;
            }
        }
    }
    let kb = u64::from(thread.user_pages) * 4;
    status.push_str(&format!("VmSize:\t{kb} kB\nVmRSS:\t{kb} kB\n"));
    status
}

pub(super) fn linux_proc_pid_cmdline(pid: u32) -> Vec<u8> {
    // The scheduler display string is truncated and cannot represent empty
    // arguments. Only dereference argv within the caller's address space.
    // Read after releasing the VMA lock so copy faults can be serviced.
    if same_address_space(pid) {
        if let Some(pd) = crate::task::scheduler::current_thread_page_directory() {
            let mut range = None;
            crate::memory::vma::edit_maps(pd, |maps| range = maps.argv);
            if let Some((start, len)) = range {
                return handlers::helpers::copy_user_bytes(start, len, MAX_EXEC_ARG_BYTES)
                    .unwrap_or_default();
            }
        }
    }
    if let Some(line) = crate::task::scheduler::thread_args(pid).filter(|line| line.contains('\0')) {
        return line.as_bytes().to_vec();
    }
    let Some(thread) = proc_thread(pid) else {
        return Vec::new();
    };
    let source = if thread.args.is_empty() {
        thread.name
    } else {
        thread.args
    };
    let mut out = Vec::new();
    for part in source.split_whitespace() {
        if !out.is_empty() {
            out.push(0);
        }
        out.extend_from_slice(part.as_bytes());
    }
    if !out.is_empty() {
        out.push(0);
    }
    out
}

pub(super) fn linux_proc_pid_comm(pid: u32) -> String {
    let Some(thread) = proc_thread(pid) else {
        return String::new();
    };
    format!("{}\n", sanitize_comm(&thread.name))
}

pub(super) fn linux_proc_pid_statm(pid: u32) -> String {
    let Some(thread) = proc_thread(pid) else {
        return String::new();
    };
    let pages = thread.user_pages.max(1);
    format!("{} {} 0 0 0 0 0\n", pages, pages)
}

fn proc_thread(pid: u32) -> Option<crate::task::scheduler::ThreadInfo> {
    let mut info = crate::task::scheduler::list_threads().into_iter().find(|thread| thread.tid == pid)?;
    info.tid = crate::task::scheduler::linux_pid_translate(pid, false)?;
    let parent = crate::task::scheduler::process_of(pid).map_or(info.parent_tid, |p| p.parent);
    info.parent_tid = crate::task::scheduler::linux_pid_visible(parent);
    Some(info)
}

fn proc_state_char(state: &str) -> &'static str {
    match state {
        "running" | "ready" => "R",
        "stopped" => "T",
        _ => "S",
    }
}

fn proc_state_name(state: &str) -> &'static str {
    match state {
        "running" | "ready" => "R (running)",
        "stopped" => "T (stopped)",
        _ => "S (sleeping)",
    }
}

fn sanitize_comm(name: &str) -> String {
    name.chars()
        .filter(|ch| *ch != '(' && *ch != ')' && *ch != '\n' && *ch != '\0')
        .collect()
}

pub(super) fn same_address_space(pid: u32) -> bool {
    use crate::task::scheduler;
    scheduler::current_thread_page_directory()
        .is_some_and(|pd| scheduler::thread_page_directory(pid) == Some(pd))
}

pub(super) fn linux_proc_auxv(pid: u32) -> Vec<u8> {
    // Recheck on every read. A descriptor can be passed or inherited, and
    // the vector contains addresses that must not cross address spaces.
    let Some(pd) = crate::task::scheduler::current_thread_page_directory() else {
        return Vec::new();
    };
    if crate::task::scheduler::thread_page_directory(pid) != Some(pd) {
        return Vec::new();
    }
    let mut snapshot = None;
    crate::memory::vma::edit_maps(pd, |maps| snapshot = maps.auxv.clone());
    snapshot.map_or_else(Vec::new, |bytes| bytes.to_vec())
}

pub(super) fn linux_proc_maps(pid: u32) -> Vec<u8> {
    use crate::task::scheduler::linux_visible_space;
    // Checked on every read: a descriptor may be passed on.
    let Some(pd) = linux_visible_space(pid) else { return Vec::new() };
    let mut snapshot = crate::memory::vma::linux_maps::Maps::default();
    crate::memory::vma::edit_maps(pd, |maps| snapshot = maps.clone());
    // It may have ended meanwhile, and another one got its page directory.
    if linux_visible_space(pid) != Some(pd) {
        return Vec::new();
    }
    let mut out = String::new();
    let root = current_linux_rootfs();
    for m in snapshot.regions {
        let path = m.name.as_deref().unwrap_or("");
        let (dev, ino) = if path.starts_with('/') {
            linux_stat_identity(&format!("{root}{path}"))
        } else {
            (0, 0)
        };
        let perm = |mask, c| if m.prot & mask != 0 { c } else { '-' };
        let _ = write!(
            out,
            "{:08x}-{:08x} {}{}{}{} {:08x} {:02x}:{:02x} {}",
            m.start,
            m.end,
            perm(1, 'r'),
            perm(2, 'w'),
            perm(4, 'x'),
            if m.shared { 's' } else { 'p' },
            m.offset,
            dev >> 8,
            dev & 255,
            ino
        );
        if !path.is_empty() {
            out.push(' ');
            for c in path.chars() {
                if c == '\n' {
                    out.push_str("\\012");
                } else {
                    out.push(c);
                }
            }
        }
        out.push('\n');
    }
    out.into_bytes()
}
