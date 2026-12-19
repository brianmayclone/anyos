//! Restricted AXE process interface for the read-only system runtime.
use super::*;
pub(super) mod binder;
mod profile;
#[cfg(target_arch = "x86_64")]
mod package;

fn runtime_data(path: &str) -> bool {
    // Match system APKs only under /system/app/<name>/<name>.apk.
    if let Some(member) = path.strip_prefix("/system/app/") {
        let Some((name, apk)) = member.split_once('/') else { return false };
        return !name.is_empty() && name.len() <= 120
            && name.as_bytes()[0].is_ascii_alphabetic()
            && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
            && apk.strip_suffix(".apk") == Some(name);
    }
    matches!(
        path,
        "/system/framework/core-oj.jar"
            | "/system/framework/core-libart.jar"
            | "/system/framework/okhttp.jar"
            | "/system/framework/bouncycastle.jar"
            | "/system/framework/apache-xml.jar"
            | "/system/framework/core-icu4j.jar"
            | "/system/framework/framework.jar"
            | "/system/framework/framework-res.apk"
            | "/system/framework/conscrypt.jar"
            | "/system/framework/android.net.ipsec.ike.jar"
            | "/system/framework/framework-adservices.jar"
            | "/system/framework/framework-appsearch.jar"
            | "/system/framework/framework-bluetooth.jar"
            | "/system/framework/framework-configinfrastructure.jar"
            | "/system/framework/framework-connectivity-t.jar"
            | "/system/framework/framework-connectivity.jar"
            | "/system/framework/framework-devicelock.jar"
            | "/system/framework/framework-healthfitness.jar"
            | "/system/framework/framework-ondevicepersonalization.jar"
            | "/system/framework/framework-permission-s.jar"
            | "/system/framework/framework-permission.jar"
            | "/system/framework/framework-scheduling.jar"
            | "/system/framework/framework-sdkextensions.jar"
            | "/system/framework/framework-sdksandbox.jar"
            | "/system/framework/framework-statsd.jar"
            | "/system/framework/framework-tethering.jar"
            | "/system/framework/framework-uwb.jar"
            | "/system/framework/framework-virtualization.jar"
            | "/system/framework/framework-wifi.jar"
            | "/system/framework/updatable-media.jar"
            | "/system/etc/fonts.xml"
            | "/system/fonts/Roboto-Regular.ttf"
            | "/system/fonts/DroidSansMono.ttf"
            | "/system/fonts/NotoSerif-Regular.ttf"
            | "/system/fonts/NotoSerif-Bold.ttf"
            | "/system/fonts/NotoSerif-Italic.ttf"
            | "/system/fonts/NotoSerif-BoldItalic.ttf"
            | "/system/etc/icu/icudt72l.dat"
            | "/system/etc/icu/icu_tzdata.dat"
            | "/system/etc/tz/tzdata"
            | "/system/etc/tz/tz_version"
    )
}

fn runtime_directory(path: &str) -> bool {
    matches!(path, "/system/bin" | "/system/lib64" | "/system/framework")
}

fn system_member(path: &str) -> bool {
    if runtime_data(path)
        || matches!(
            path,
            "/linkerconfig/ld.config.txt" | "/system/etc/public.libraries.txt" | "/system/etc/icu"
        )
    {
        return true;
    }
    runtime_code(path)
}

fn runtime_code(path: &str) -> bool {
    let Some(name) = path
        .strip_prefix("/system/lib64/")
        .or_else(|| path.strip_prefix("/system/bin/"))
    else {
        return false;
    };
    !name.is_empty()
        && !name.starts_with('.')
        && name.len() <= 120
        && name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._+-".contains(&c) || (c == b'@' && path.starts_with("/system/lib64/")))
}

// A single read-only data slot for the authenticated Store profile.
// The app supplies neither a native path nor a username. Only the current
// account's package may back this slot. Never treat it as executable code.
const STORE_SLOT: &str = "/system/app/AXEStore/AXEStore.apk";
fn store_file() -> Option<String> {
    package_file("AXEStore.apk")
}
fn package_file(name: &str) -> Option<String> {
    let uid = crate::task::scheduler::current_thread_uid();
    let dir = if uid == 0 {
        String::from("/System/axe/store")
    } else {
        let user = crate::task::users::lookup_uid(uid)?;
        let home = user.homedir_str().trim_end_matches('/');
        if !home.starts_with('/') || home[1..].split('/').any(|p| matches!(p, "" | "." | "..")) {
            return None;
        }
        alloc::format!("{home}/.axe-store")
    };
    Some(alloc::format!("{dir}/{name}"))
}

fn store_data(path: &str) -> bool {
    path.ends_with("/AXEStore.apk") && store_file().as_deref() == Some(path)
}

fn open_store(flags: u64) -> u64 {
    use crate::fs::vfs;
    let Some(native) = store_file() else { return linux_err(ENOENT) };
    // These paths lie outside the Android root. Reject symlinks and
    // namespace redirects in every component before the normal DAC open.
    for end in native.match_indices('/').skip(1).map(|p| p.0).chain(core::iter::once(native.len())) {
        let path = &native[..end];
        if !vfs::tmpfs::native_path(path) || !vfs::lstat(path).is_ok_and(|s| !s.is_symlink) {
            return linux_err(ENOENT);
        }
    }
    fs::linux_open_translated(&native, flags | 0o400000, STORE_SLOT, 0)
}

fn runtime_fd(fd: u64) -> bool {
    #[cfg(target_arch = "x86_64")]
    if package::snapshot(fd).is_some() { return true; }
    (3..=u32::MAX as u64).contains(&fd)
        && linux_fd_path(fd as u32)
            .is_ok_and(|p| p.strip_prefix("/System/axe").is_some_and(system_member) || store_data(&p))
}

fn open(ptr: u64, flags: u64) -> u64 {
    const CLOEXEC: u64 = 0o2000000;
    const NOFOLLOW: u64 = 0o400000;
    const DIRECTORY: u64 = 0o200000;
    let Some(raw) = handlers::helpers::read_user_str_safe(ptr) else {
        return linux_err(EFAULT);
    };
    if raw == "/dev/binder" {
        return binder::open(flags).unwrap_or_else(linux_err);
    }
    if flags & !(CLOEXEC | NOFOLLOW | DIRECTORY | opath::O_PATH) != 0 {
        return linux_err(EACCES);
    }
    if matches!(
        raw,
        "/proc/self/cmdline" | "/proc/self/maps" | "/proc/self/stat"
    ) && flags & !(CLOEXEC | NOFOLLOW) == 0
    {
        let file = if raw.ends_with("/maps") {
            LINUX_PROC_MAPS
        } else if raw.ends_with("/stat") {
            LINUX_PROC_PID_STAT
        } else {
            LINUX_PROC_PID_CMDLINE
        };
        return linux_open_proc_file(raw, file, crate::task::scheduler::linux_process_id(), flags);
    }
    let path = String::from(raw);
    let flags = if runtime_directory(&path) {
        flags | opath::O_PATH
    } else if system_member(&path) {
        flags
    } else {
        return linux_err(ENOENT);
    };
    #[cfg(target_arch = "x86_64")]
    if let Some(spec) = package::resolve(&path) {
        return package::open(spec, flags).unwrap_or_else(linux_err);
    }
    if path == STORE_SLOT { return open_store(flags); }
    let native = alloc::format!("/System/axe{}", path);
    if !crate::fs::vfs::tmpfs::native_path(&native)
        || !matches!(linux_resolve_translated_path(&native, true, false),Ok(real) if real == native)
    {
        return linux_err(ENOENT);
    }
    fs::linux_open_translated(&native, flags, &path, 0)
}

fn readlink(ptr: u64, dst: u64, len: u64) -> u64 {
    let Some(path) = handlers::helpers::read_user_str_safe(ptr) else {
        return linux_err(EFAULT);
    };
    let Some(fd) = path
        .strip_prefix("/proc/self/fd/")
        .and_then(|v| v.parse::<u32>().ok())
    else {
        return linux_err(ENOENT);
    };
    if fd < 3 || len == 0 {
        return linux_err(EINVAL);
    }
    #[cfg(target_arch = "x86_64")]
    if let Some((spec, _)) = package::snapshot(u64::from(fd)) {
        return linux_copy_readlink_target(spec.path, dst, len);
    }
    if let Some(target) = profile::canonical(fd) {
        return linux_copy_readlink_target(&target, dst, len);
    }
    if linux_fd_path(fd).is_ok_and(|p| store_data(&p)) {
        return linux_copy_readlink_target(STORE_SLOT, dst, len);
    }
    if let Some(Ok(target)) = linux_proc_readlink(path) {
        if system_member(&target) || runtime_directory(&target) {
            return linux_copy_readlink_target(&target, dst, len);
        }
    }
    linux_err(ENOENT)
}

// ART uses compressed references and requests a managed heap below 2 GiB.
// Reserve a free low range without replacing any pre-existing user mapping.
// The normal anyOS fault handler commits pages on first access.
fn low_heap(length: u64, prot: u64) -> u64 {
    use crate::memory::{user_vmap::MMAP_BASE, vma};
    const LIMIT: u64 = 1 << 31;
    if length == 0 || length > LIMIT - MMAP_BASE {
        return linux_err(ENOMEM);
    }
    let size = length.next_multiple_of(4096);
    let Some(pd) = crate::task::scheduler::current_thread_page_directory() else {
        return linux_err(ENOMEM);
    };
    for base in (MMAP_BASE..=LIMIT - size).step_by(65536) {
        if vma::alloc_fixed_region64(pd, base, size) {
            vma::edit_maps(pd, |maps| {
                maps.insert(base, size, prot as u8, false, 0, None)
            });
            #[cfg(target_arch = "x86_64")]
            crate::memory::pager::track(base, size);
            return base;
        }
    }
    linux_err(ENOMEM)
}

// Bionic expands the exit-handler array while it is writable. Limit
// MAYMOVE growth to small private anonymous regions and allocate the
// zero-filled replacement with NX before any page becomes user-visible.
#[cfg(target_arch = "x86_64")]
fn grow_private(r: &SyscallRegs) -> u64 {
    let (src, len, size) = (r.rdi, r.rsi, r.rdx);
    if len == 0 || size <= len || size > 65536 || (src | len | size) & 4095 != 0
        || src > (1 << 47) - len
    {
        return linux_err(EINVAL);
    }
    let Some(pd) = crate::task::scheduler::current_thread_page_directory() else {
        return linux_err(EFAULT);
    };
    let prot = (LINUX_PROT_READ | LINUX_PROT_WRITE) as u8;
    let mut allowed = false;
    crate::memory::vma::edit_maps(pd, |maps| {
        allowed = maps.regions.iter().any(|m| {
            m.start <= src && m.end >= src + len && !m.shared && m.name.is_none() && m.prot == prot
        });
    });
    if !allowed {
        return linux_err(EACCES);
    }
    let Some(bytes) = handlers::helpers::copy_user_bytes(src, len as usize, 65536) else {
        return linux_err(EFAULT);
    };
    let dst = handlers::map_thread_storage(size, true);
    if dst == u64::MAX {
        return linux_err(ENOMEM);
    }
    if !handlers::helpers::copy_to_user_bytes(dst, &bytes, 65536) {
        let _ = linux_munmap(dst, size);
        return linux_err(EFAULT);
    }
    let result = linux_munmap(src, len);
    if linux_is_err(result) {
        let _ = linux_munmap(dst, size);
        return result;
    }
    crate::memory::vma::edit_maps(pd, |maps| {
        maps.insert(dst, size, prot, false, 0, None);
    });
    crate::memory::pager::track(dst, size);
    dst
}

// The Android linker publishes CFI shadow pages by moving a read-only
// anonymous mapping over an equally sized read-only reservation.
#[cfg(target_arch = "x86_64")]
fn remap_readonly(r: &SyscallRegs) -> u64 {
    use crate::task::scheduler;
    const MAYMOVE_FIXED: u64 = 3;
    let (src, len, dst) = (r.rdi, r.rsi, r.r8);
    if r.r10 != MAYMOVE_FIXED
        || r.rdx != len
        || !(4096..=65536).contains(&len)
        || (src | len | dst) & 4095 != 0
        || src.abs_diff(dst) < len
        || src > (1 << 47) - len
        || dst > (1 << 47) - len
    {
        return linux_err(EINVAL);
    }
    let Some(pd) = scheduler::current_thread_page_directory() else {
        return linux_err(EFAULT);
    };
    let mut allowed = false;
    crate::memory::vma::edit_maps(pd, |maps| {
        allowed = [src, dst].iter().all(|&start| {
            maps.regions.iter().any(|m| {
                m.start <= start && m.end >= start + len && !m.shared
                    && m.name.is_none() && m.prot == LINUX_PROT_READ as u8
            })
        }) && crate::memory::virtual_mem::exchange_readonly_pages(src, dst, len)
    });
    if !allowed {
        crate::serial_verbose_println!("axe: denied readonly remap src={:#x} dst={:#x} len={:#x}",src,dst,len);
        return linux_err(EACCES);
    }
    // Flush stale translations on every CPU before releasing old frames.
    if crate::memory::virtual_mem::pcid_enabled() {
        crate::arch::x86::smp::tlb_shootdown_pcid(crate::memory::virtual_mem::current_pcid());
    } else {
        crate::arch::x86::smp::tlb_shootdown_full();
    }
    let result = linux_munmap(src, len);
    if linux_is_err(result) { result } else { dst }
}

pub(in crate::syscall) fn dispatch(regs: &mut SyscallRegs) -> u64 {
    if let Some(result) = binder::dispatch(regs) {
        return result.unwrap_or_else(linux_err);
    }
    if let Some(result) = profile::dispatch(regs) {
        return result;
    }
    let allowed = match regs.rax {
        LINUX_SYS_UNAME | LINUX_SYS_GETTIMEOFDAY | LINUX_SYS_GETCWD => true,
        // Android ICU scans its own package directory. Require an actual
        // directory handle and keep the enumeration buffer bounded.
        LINUX_SYS_GETDENTS64 => {
            (3..=u32::MAX as u64).contains(&regs.rdi)
                && regs.rdx <= 65536
                && handlers::helpers::is_user_range_writable(regs.rsi, regs.rdx)
                && (profile::file(regs.rdi) || linux_fd_path(regs.rdi as u32).as_deref() == Ok("/System/axe/system/etc/icu"))
        }
        // Workers set only their own nice level. Android uses -2 for
        // foreground work, still below the anyOS normal priority band.
        LINUX_SYS_SETPRIORITY => regs.rdi == 0 && regs.rsi == 0 && (-2..=19).contains(&(regs.rdx as i32)),
        LINUX_SYS_PRCTL => matches!(regs.rdi, 3 | 15 | 16),
        LINUX_SYS_FACCESSAT | LINUX_SYS_NEWFSTATAT => {
            if regs.rax == LINUX_SYS_FACCESSAT && !matches!(regs.rdx, 0 | 4) {
                return linux_err(EACCES);
            }
            if regs.rax == LINUX_SYS_NEWFSTATAT && regs.r10 & !LINUX_AT_SYMLINK_NOFOLLOW != 0 {
                return linux_err(EINVAL);
            }
            // Resolve once using exactly the same policy as read-only open.
            let fd = open(regs.rsi, 0);
            if linux_is_err(fd) {
                return fd;
            }
            let result = if regs.rax == LINUX_SYS_NEWFSTATAT {
                linux_fstat(fd as u32, regs.rdx)
            } else {
                0
            };
            linux_close(fd);
            return result;
        }
        LINUX_SYS_OPENAT => return open(regs.rsi, regs.rdx),
        LINUX_SYS_READLINKAT => return readlink(regs.rsi, regs.rdx, regs.r10),
        LINUX_SYS_GETRLIMIT => matches!(regs.rdi, 3 | 7),
        // Shared runtime data is populated in full at mmap time. It
        // already requires no readahead (MADV_RANDOM), and satisfies
        // MADV_WILLNEED only if every requested page is accessible.
        LINUX_SYS_MADVISE if matches!(regs.rdx, 1 | 3) => {
            if regs.rdi & 4095 != 0 {
                return linux_err(EINVAL);
            }
            if regs.rsi > 64 * 1024 * 1024
                || !handlers::helpers::is_user_range_accessible(regs.rdi, regs.rsi)
            {
                return linux_err(ENOMEM);
            }
            return 0;
        }
        // Only Bionic pthreads sharing this process and its descriptor
        // table. create_linux_clone_thread preserves the AXE personality.
        LINUX_SYS_CLONE => regs.rdi == 0x003d_0f00 && regs.r8 < 1u64 << 47,
        LINUX_SYS_MADVISE => regs.rdx == 4, // MADV_DONTNEED through the pager
        LINUX_SYS_READ if regs.rdi == 5 && matches!(
            crate::task::scheduler::current_fd_get(5).map(|entry| entry.kind),
            Some(crate::fs::fd_table::FdKind::PipeRead { .. })
        ) => regs.rdx <= 65536,
        LINUX_SYS_READ => {
            regs.rdi == 0
                || profile::file(regs.rdi)
                || runtime_fd(regs.rdi)
                || ((3..=u32::MAX as u64).contains(&regs.rdi)
                    && matches!(crate::task::scheduler::current_fd_get(regs.rdi as u32).map(|entry| entry.kind),
                    Some(crate::fs::fd_table::FdKind::LinuxProc {
                        file: LINUX_PROC_MAPS | LINUX_PROC_PID_CMDLINE | LINUX_PROC_PID_STAT,
                        pid, ..
                    }) if pid == crate::task::scheduler::linux_process_id()))
        }
        LINUX_SYS_CLOSE | LINUX_SYS_FSTAT | LINUX_SYS_FSTATFS => regs.rdi >= 3,
        LINUX_SYS_LSEEK | LINUX_SYS_PREAD64 => runtime_fd(regs.rdi) || profile::file(regs.rdi),
        LINUX_SYS_FSYNC | LINUX_SYS_FDATASYNC | LINUX_SYS_PWRITE64 | LINUX_SYS_FTRUNCATE => profile::file(regs.rdi),
        LINUX_SYS_FCNTL => {
            matches!(regs.rsi, 1 | 3) || (regs.rsi == 2 && regs.rdx <= 1 && runtime_fd(regs.rdi))
        }
        LINUX_SYS_RT_SIGACTION | LINUX_SYS_RT_SIGPROCMASK | LINUX_SYS_RT_SIGTIMEDWAIT
        | LINUX_SYS_GETUID => true,
        LINUX_SYS_SCHED_GETAFFINITY => regs.rdi == 0,
        LINUX_SYS_FUTEX => regs.rsi & 128 != 0, // private to this process
        LINUX_SYS_WRITE if regs.rdi == 6 && matches!(
            crate::task::scheduler::current_fd_get(6).map(|entry| entry.kind),
            Some(crate::fs::fd_table::FdKind::PipeWrite { .. })
        ) => regs.rdx <= 65536,
        LINUX_SYS_WRITE if matches!(regs.rdi, 3 | 4) && matches!(
            crate::task::scheduler::current_fd_get(regs.rdi as u32).map(|entry| entry.kind),
            Some(crate::fs::fd_table::FdKind::PipeWrite { .. })
        ) => regs.rdx <= if regs.rdi == 3 { 360 * 640 * 4 } else { 256 },
        LINUX_SYS_WRITE | LINUX_SYS_WRITEV => matches!(regs.rdi, 1 | 2) || profile::file(regs.rdi),
        // Bionic sets up thread-local storage, alternate signal stack and
        // read-only relocations before invoking an activity.
        // Bionic owns FS. ART uses a separate, per-thread GS base.
        #[cfg(target_arch = "x86_64")]
        LINUX_SYS_ARCH_PRCTL if regs.rdi == 0x1001 => {
            use crate::{arch::hal, task::scheduler};
            if regs.rsi >= 1u64 << 47 {
                return linux_err(EINVAL);
            }
            let irq = hal::save_and_disable_interrupts();
            scheduler::set_thread_user_gs_base(scheduler::current_tid(), regs.rsi);
            // The ring-3 SWAPGS restores this value. Never change active GS.
            unsafe { crate::arch::x86::power::wrmsr(0xC000_0102, regs.rsi) };
            hal::restore_interrupt_state(irq);
            return 0;
        }
        LINUX_SYS_ARCH_PRCTL => regs.rdi == LINUX_ARCH_SET_FS && regs.rsi < (1u64 << 47),
        #[cfg(target_arch = "x86_64")]
        LINUX_SYS_MREMAP if regs.r10 == 1 => return grow_private(regs),
        #[cfg(target_arch = "x86_64")]
        LINUX_SYS_MREMAP => return remap_readonly(regs),
        LINUX_SYS_MPROTECT => regs.rdx & !(LINUX_PROT_READ | LINUX_PROT_WRITE) == 0,
        LINUX_SYS_SET_TID_ADDRESS | LINUX_SYS_SIGALTSTACK => true,
        LINUX_SYS_SCHED_GETSCHEDULER => regs.rdi == 0,
        LINUX_SYS_MMAP => {
            const MAP_NORESERVE: u64 = 0x4000;
            let flags = regs.r10 & !(MAP_NORESERVE | LINUX_MAP_FIXED);
            let rw = LINUX_PROT_READ | LINUX_PROT_WRITE;
            const MAP_32BIT: u64 = 0x40;
            if flags == (LINUX_MAP_PRIVATE | LINUX_MAP_ANONYMOUS | MAP_32BIT)
                && regs.r10 & LINUX_MAP_FIXED == 0
                && regs.rdx & !rw == 0
            {
                return low_heap(regs.rsi, regs.rdx);
            }
            #[cfg(target_arch = "x86_64")]
            if flags == LINUX_MAP_PRIVATE || flags == LINUX_MAP_SHARED {
                if let Some((spec, apk)) = package::snapshot(regs.r8) {
                    if regs.rdx & LINUX_PROT_EXEC != 0 || flags == LINUX_MAP_SHARED {
                        return package::map(regs, spec, &apk);
                    }
                }
            }
            if flags == LINUX_MAP_SHARED {
                // Android shares ZIP directories and read-only ICU data.
                regs.rdx == LINUX_PROT_READ
                    && regs.r10 & LINUX_MAP_FIXED == 0
                    && runtime_fd(regs.r8)
                    && linux_fd_path(regs.r8 as u32)
                        .is_ok_and(|p| p.strip_prefix("/System/axe").is_some_and(runtime_data) || store_data(&p))
            } else if flags == (LINUX_MAP_SHARED | LINUX_MAP_ANONYMOUS) {
                // ART allocates a process-shared control page. Disallow
                // fixed replacement and executable pages.
                regs.rsi <= 1024 * 1024 && regs.r10 & LINUX_MAP_FIXED == 0 && regs.rdx & !rw == 0
            } else if flags == (LINUX_MAP_PRIVATE | LINUX_MAP_ANONYMOUS) {
                regs.rdx & !rw == 0
            } else {
                flags == LINUX_MAP_PRIVATE
                    && runtime_fd(regs.r8)
                    && (regs.rdx & !rw == 0
                        || (regs.rdx == (LINUX_PROT_READ | LINUX_PROT_EXEC)
                            && linux_fd_path(regs.r8 as u32).is_ok_and(|p| {
                                p.strip_prefix("/System/axe").is_some_and(runtime_code)
                            })))
            }
        }
        LINUX_SYS_MUNMAP
        | LINUX_SYS_BRK
        | LINUX_SYS_EXIT
        | LINUX_SYS_EXIT_GROUP
        | LINUX_SYS_GETPID
        | LINUX_SYS_GETTID
        | LINUX_SYS_CLOCK_GETTIME
        | LINUX_SYS_NANOSLEEP
        | LINUX_SYS_GETRANDOM
        | LINUX_SYS_SCHED_YIELD => true,
        _ => false,
    };
    if !allowed {
        if regs.rax == LINUX_SYS_MMAP {
            crate::serial_verbose_println!(
                "axe: denied mmap len={:#x} prot={:#x} flags={:#x} fd={}",
                regs.rsi,
                regs.rdx,
                regs.r10,
                regs.r8
            );
        }
        crate::serial_verbose_println!("axe: denied syscall {}", regs.rax);
        return linux_err(ENOSYS);
    }
    super::dispatch(regs)
}
