use super::*;

use alloc::vec::Vec;

const PT_INTERP: u32 = 3;
const PT_PHDR: u32 = 6;

const ET_DYN: u16 = 3;

const AT_NULL: u64 = 0;
const AT_PHDR: u64 = 3;
const AT_PHENT: u64 = 4;
const AT_PHNUM: u64 = 5;
const AT_PAGESZ: u64 = 6;
const AT_BASE: u64 = 7;
const AT_FLAGS: u64 = 8;
const AT_ENTRY: u64 = 9;
const AT_UID: u64 = 11;
const AT_EUID: u64 = 12;
const AT_GID: u64 = 13;
const AT_EGID: u64 = 14;
const AT_PLATFORM: u64 = 15;
const AT_CLKTCK: u64 = 17;
const AT_SECURE: u64 = 23;
const AT_RANDOM: u64 = 25;
const AT_EXECFN: u64 = 31;

const LXE_ROOTFS: &str = "/System/var/lxe/rootfs";
const LINUX_MAIN_DYN_BASE: u64 = 0x0000_5555_0000_0000;
const LINUX_INTERP_BASE: u64 = 0x0000_7000_0000_0000;

/// A program above 4 GiB leaves the space below the usual window free.
fn low_window(brk: u64) -> (u64, u64) {
    use crate::memory::user_vmap::{LXE_PIE_BASE, MMAP64_BASE, MMAP_BASE, MMAP_LIMIT};
    if brk > u32::MAX as u64 { (LXE_PIE_BASE, MMAP64_BASE) } else { (MMAP_BASE, MMAP_LIMIT) }
}

const I386_MAIN_DYN_BASE: u64 = 0x5655_0000;
pub(super) const I386_INTERP_BASE: u64 = 0xe000_0000;
const I386_STACK_TOP: u64 = 0xffff_f000;

#[cfg(target_arch = "x86_64")]
fn map_i386_sigreturn(
    pd: crate::memory::address::PhysAddr,
) -> Result<u32, &'static str> {
    use crate::syscall::handlers::{I386_SIGRETURN_CODE, I386_SIGRETURN_PAGE};
    const _: () = assert!(I386_SIGRETURN_PAGE == I386_STACK_TOP);
    let addr = VirtAddr::new(I386_SIGRETURN_PAGE);
    let mapped = virtual_mem::map_pages_range_in_pd(
        pd, addr, 1, PAGE_USER | PAGE_WRITABLE | virtual_mem::page_nx_flag(), true,
    )?;
    copy_to_user_pd(pd, I386_SIGRETURN_PAGE, &I386_SIGRETURN_CODE);
    if !virtual_mem::set_page_flags_in_pd(pd, addr, PAGE_USER) {
        return Err("lxe: failed to protect i386 signal trampoline");
    }
    Ok(mapped)
}

struct LinuxElfInfo {
    i386: bool,
    entry: u64,
    phdr_addr: u64,
    phent: u64,
    phnum: u64,
    interp_path: Option<alloc::string::String>,
    interp_base: u64,
    is_dyn: bool,
    // PT_LOAD address, size, offset and Linux PROT_* bits.
    segments: Vec<(u64, u64, u64, u8)>,
}

fn inspect_linux_elf(file: &LinuxImage) -> Result<LinuxElfInfo, &'static str> {
    let layout = elf::Layout::parse(file.prefix())?;
    let ph_off = layout.offset;
    let table = file.program_headers(ph_off, layout.table_size())?;

    let mut phdr_addr = 0u64;
    let mut interp_path = None;
    let mut segments = Vec::new();
    for phdr in layout.segments(table) {
        let p_type = phdr.p_type;
        let p_offset = phdr.p_offset;
        let p_vaddr = phdr.p_vaddr;
        let p_filesz = phdr.p_filesz;

        if p_type == PT_LOAD && phdr.p_memsz != 0 {
            let f = phdr.p_flags as u8;
            let prot = (f & 4) >> 2 | f & 2 | (f & 1) << 2;
            segments.push((p_vaddr, phdr.p_memsz, p_offset & !4095, prot));
        }
        if p_type == PT_PHDR {
            phdr_addr = p_vaddr;
        } else if p_type == PT_INTERP {
            if p_filesz == 0 || p_filesz > 512 {
                return Err("lxe: invalid PT_INTERP");
            }
            let mut path_bytes = [0; 512];
            let bytes = &mut path_bytes[..p_filesz as usize];
            file.read_exact(p_offset, bytes)?;
            let nul = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
            let path =
                core::str::from_utf8(&bytes[..nul]).map_err(|_| "lxe: PT_INTERP is not UTF-8")?;
            interp_path = Some(alloc::string::String::from(path));
        } else if p_type == PT_LOAD && phdr_addr == 0 {
            if let Some(end) = p_offset.checked_add(p_filesz) {
                let ph_file_off = ph_off as u64;
                if ph_file_off >= p_offset && ph_file_off < end {
                    phdr_addr = p_vaddr + (ph_file_off - p_offset);
                }
            }
        }
    }

    Ok(LinuxElfInfo {
        segments,
        entry: layout.entry,
        i386: layout.i386,
        phdr_addr,
        phent: layout.stride as u64,
        phnum: layout.count as u64,
        interp_path,
        interp_base: 0,
        is_dyn: layout.kind == ET_DYN,
    })
}

fn lxe_rootfs_for_binary(path: &str) -> alloc::string::String {
    if path == LXE_ROOTFS
        || (path.starts_with(LXE_ROOTFS) && path.as_bytes().get(LXE_ROOTFS.len()) == Some(&b'/'))
    {
        return alloc::string::String::from(LXE_ROOTFS);
    }
    alloc::string::String::from(LXE_ROOTFS)
}

fn lxe_resolve_interp_path(rootfs: &str, path: &str) -> alloc::string::String {
    if path.starts_with('/') {
        alloc::format!("{}{}", rootfs, path)
    } else {
        alloc::format!("{}/{}", rootfs, path)
    }
}

fn lxe_resolve_rootfs_path(
    rootfs: &str,
    path: &str,
) -> Result<alloc::string::String, &'static str> {
    let translated = crate::fs::path::normalize(path);
    if !lxe_path_under_rootfs(rootfs, &translated) {
        return Ok(translated);
    }
    lxe_resolve_rootfs_path_inner(rootfs, &translated, 0)
}

fn lxe_resolve_rootfs_path_inner(
    rootfs: &str,
    path: &str,
    depth: u32,
) -> Result<alloc::string::String, &'static str> {
    if depth > 16 {
        return Err("lxe: too many rootfs symlinks");
    }

    let normalized = crate::fs::path::normalize(path);
    let rel = lxe_rootfs_relative(rootfs, &normalized);
    let components: Vec<&str> = rel
        .split('/')
        .filter(|component| !component.is_empty())
        .collect();
    let mut current = alloc::string::String::from(rootfs);
    if components.is_empty() {
        return Ok(current);
    }

    for (idx, component) in components.iter().enumerate() {
        let candidate = lxe_join_path(&current, component);
        match crate::fs::vfs::lstat(&candidate) {
            Ok(st) if st.is_symlink => {
                let target = crate::fs::vfs::readlink(&candidate)
                    .map_err(|_| "lxe: failed to read rootfs symlink")?;
                let parent = lxe_parent_path(&candidate);
                let next =
                    lxe_resolve_link_target(rootfs, &parent, &target, &components[idx + 1..]);
                return lxe_resolve_rootfs_path_inner(rootfs, &next, depth + 1);
            }
            Ok(_) => {
                current = candidate;
            }
            Err(crate::fs::vfs::FsError::NotFound) => {
                return Err("lxe: rootfs path not found");
            }
            Err(_) => return Err("lxe: failed to resolve rootfs path"),
        }
    }
    Ok(current)
}

fn lxe_path_under_rootfs(rootfs: &str, path: &str) -> bool {
    path == rootfs || (path.starts_with(rootfs) && path.as_bytes().get(rootfs.len()) == Some(&b'/'))
}

fn lxe_rootfs_relative<'a>(rootfs: &str, path: &'a str) -> &'a str {
    if path == rootfs {
        ""
    } else if path.starts_with(rootfs) && path.as_bytes().get(rootfs.len()) == Some(&b'/') {
        &path[rootfs.len() + 1..]
    } else {
        path.trim_start_matches('/')
    }
}

fn lxe_join_path(base: &str, component: &str) -> alloc::string::String {
    if base == "/" {
        alloc::format!("/{}", component)
    } else if base.ends_with('/') {
        alloc::format!("{}{}", base, component)
    } else {
        alloc::format!("{}/{}", base, component)
    }
}

fn lxe_parent_path(path: &str) -> alloc::string::String {
    let normalized = crate::fs::path::normalize(path);
    match normalized.rfind('/') {
        Some(0) | None => alloc::string::String::from("/"),
        Some(idx) => alloc::string::String::from(&normalized[..idx]),
    }
}

fn lxe_resolve_link_target(
    rootfs: &str,
    parent: &str,
    target: &str,
    remaining: &[&str],
) -> alloc::string::String {
    let mut path = if target.starts_with('/') {
        if target == "/" {
            alloc::string::String::from(rootfs)
        } else {
            alloc::format!("{}{}", rootfs, target)
        }
    } else {
        lxe_join_path(parent, target)
    };
    for component in remaining {
        path = lxe_join_path(&path, component);
    }
    crate::fs::path::normalize(&path)
}

fn copy_to_user_pd(pd_phys: crate::memory::address::PhysAddr, dst: u64, src: &[u8]) {
    unsafe {
        #[cfg(target_arch = "x86_64")]
        let saved_flags: u64;
        #[cfg(target_arch = "x86_64")]
        {
            core::arch::asm!("pushfq; pop {}", out(reg) saved_flags, options(nomem));
            core::arch::asm!("cli", options(nostack));
        }
        #[cfg(target_arch = "aarch64")]
        let saved_daif: u64;
        #[cfg(target_arch = "aarch64")]
        {
            core::arch::asm!("mrs {}, daif", out(reg) saved_daif, options(nomem, nostack));
            core::arch::asm!("msr daifset, #0xf", options(nomem, nostack));
        }

        let old_pt = virtual_mem::current_cr3();
        #[cfg(target_arch = "x86_64")]
        core::arch::asm!("mov cr3, {}", in(reg) pd_phys.as_u64());
        #[cfg(target_arch = "aarch64")]
        {
            core::arch::asm!("msr ttbr0_el1, {}", in(reg) pd_phys.as_u64(), options(nomem, nostack));
            core::arch::asm!("isb", options(nomem, nostack));
        }

        core::ptr::copy_nonoverlapping(src.as_ptr(), dst as *mut u8, src.len());

        #[cfg(target_arch = "x86_64")]
        {
            core::arch::asm!("mov cr3, {}", in(reg) old_pt);
            core::arch::asm!("push {}; popfq", in(reg) saved_flags);
        }
        #[cfg(target_arch = "aarch64")]
        {
            core::arch::asm!("msr ttbr0_el1, {}", in(reg) old_pt, options(nomem, nostack));
            core::arch::asm!("isb", options(nomem, nostack));
            core::arch::asm!("msr daif, {}", in(reg) saved_daif, options(nomem, nostack));
        }
    }
}

fn write_linux_initial_stack_vectors(
    pd_phys: crate::memory::address::PhysAddr,
    stack_top: u64,
    stack_bottom: u64,
    argv: &[alloc::string::String],
    envp: &[alloc::string::String],
    elf: &LinuxElfInfo,
    exe: &str,
    android: bool,
) -> Result<(u64, alloc::sync::Arc<[u8]>, (u64, usize)), &'static str> {
    if argv.is_empty() {
        return Err("lxe: empty argv");
    }
    // Linux-realistic limits. The old 64/128/64KiB caps broke any execve with
    // many arguments (e.g. `dpkg --unpack <hundreds of .deb>`, `ls *.deb`,
    // `apt-extracttemplates <pkglist>`). The actual safety bound is the mapped
    // 8 MiB stack, which is enforced below (sp < stack_bottom / payload range
    // checks), so oversized lists fail cleanly rather than corrupting the stack.
    if argv.len() > 256 * 1024 {
        return Err("lxe: too many argv entries");
    }
    if envp.len() > 256 * 1024 {
        return Err("lxe: too many envp entries");
    }

    let mut string_bytes = exe.len() + 1;
    for s in argv.iter().chain(envp.iter()) {
        string_bytes = string_bytes
            .checked_add(s.len() + 1)
            .ok_or("lxe: initial stack string size overflow")?;
    }
    if string_bytes > 2 * 1024 * 1024 {
        return Err("lxe: initial stack strings too large");
    }

    let mut sp = stack_top;
    let mut payload_chunks = alloc::vec::Vec::<(u64, alloc::vec::Vec<u8>)>::new();
    let mut argv_ptrs = alloc::vec::Vec::<u64>::new();
    let mut env_ptrs = alloc::vec::Vec::<u64>::new();

    // AT_EXECFN names the executable, independent of the user-supplied
    // argv[0]. A caller may use an alias or overwrite argv in place.
    sp = sp.checked_sub((exe.len() + 1) as u64).ok_or("lxe: initial stack underflow")?;
    let execfn_ptr = sp;
    let mut execfn = exe.as_bytes().to_vec();
    execfn.push(0);
    payload_chunks.push((sp, execfn));

    for s in envp.iter().rev() {
        let bytes = s.as_bytes();
        sp = sp
            .checked_sub((bytes.len() + 1) as u64)
            .ok_or("lxe: initial stack underflow")?;
        let mut chunk = alloc::vec::Vec::<u8>::new();
        chunk.extend_from_slice(bytes);
        chunk.push(0);
        payload_chunks.push((sp, chunk));
        env_ptrs.push(sp);
    }
    env_ptrs.reverse();

    let args_end = sp;
    for s in argv.iter().rev() {
        let bytes = s.as_bytes();
        sp = sp
            .checked_sub((bytes.len() + 1) as u64)
            .ok_or("lxe: initial stack underflow")?;
        let mut chunk = alloc::vec::Vec::<u8>::new();
        chunk.extend_from_slice(bytes);
        chunk.push(0);
        payload_chunks.push((sp, chunk));
        argv_ptrs.push(sp);
    }
    argv_ptrs.reverse();
    let args = (sp, (args_end - sp) as usize);

    let platform: &[u8] = if elf.i386 { b"i686\0" } else { b"x86_64\0" };
    sp = sp
        .checked_sub(platform.len() as u64)
        .ok_or("lxe: initial stack underflow")?;
    let platform_ptr = sp;
    let mut platform_chunk = alloc::vec::Vec::<u8>::new();
    platform_chunk.extend_from_slice(platform);
    payload_chunks.push((sp, platform_chunk));

    let mut random_bytes = [0u8; 16];
    let seed = counter_entropy()
        ^ ((crate::arch::hal::timer_current_ticks() as u64) << 32)
        ^ crate::task::scheduler::current_tid() as u64;
    for i in 0..2 {
        let value = seed.rotate_left((i as u32) * 23) ^ (0x9E37_79B9_7F4A_7C15u64 * (i as u64 + 1));
        random_bytes[i * 8..i * 8 + 8].copy_from_slice(&value.to_ne_bytes());
    }
    sp = sp
        .checked_sub(random_bytes.len() as u64)
        .ok_or("lxe: initial stack underflow")?;
    let random_ptr = sp;
    let mut random_chunk = alloc::vec::Vec::<u8>::new();
    random_chunk.extend_from_slice(&random_bytes);
    payload_chunks.push((sp, random_chunk));

    sp &= !0xF;

    let mut auxv = alloc::vec::Vec::<(u64, u64)>::new();
    if elf.phdr_addr != 0 {
        auxv.push((AT_PHDR, elf.phdr_addr));
    }
    auxv.push((AT_PHENT, elf.phent));
    auxv.push((AT_PHNUM, elf.phnum));
    auxv.push((AT_PAGESZ, PAGE_SIZE));
    auxv.push((AT_BASE, elf.interp_base));
    auxv.push((AT_FLAGS, 0));
    auxv.push((AT_ENTRY, elf.entry));
    // execve inherits the caller's Linux credentials, including any
    // privilege drop made before exec. Match getuid/geteuid in libc.
    let (uid, euid, _, _) = crate::task::scheduler::current_thread_linux_ids(true);
    let (gid, egid, _, _) = crate::task::scheduler::current_thread_linux_ids(false);
    let identity = crate::task::scheduler::current_linux_identity();
    auxv.push((AT_UID, identity.shown(true, uid) as u64));
    auxv.push((AT_EUID, identity.shown(true, euid) as u64));
    auxv.push((AT_GID, identity.shown(false, gid) as u64));
    auxv.push((AT_EGID, identity.shown(false, egid) as u64));
    // GLib queries AT_SECURE before it will use the process environment.
    // LXE does not grant file capabilities or set-id bits at exec.
    auxv.push((AT_SECURE, u64::from(uid != euid || gid != egid)));
    auxv.push((AT_PLATFORM, platform_ptr));
    // Bionic uses this for sysconf(_SC_CLK_TCK). Match /proc/self/stat USER_HZ.
    auxv.push((AT_CLKTCK, 100));
    auxv.push((AT_RANDOM, random_ptr));
    auxv.push((AT_EXECFN, execfn_ptr));
    auxv.push((AT_NULL, 0));

    let width = if elf.i386 { 4 } else { 8 };
    let vector_bytes = (argv_ptrs.len() + env_ptrs.len() + 3 + auxv.len() * 2) * width;
    sp = sp.checked_sub(vector_bytes as u64).ok_or("lxe: initial stack underflow")? & !15;
    if sp < stack_bottom {
        return Err("lxe: initial stack exceeds mapped stack");
    }

    let mut vectors = Vec::with_capacity(vector_bytes);
    let mut push_word = |value: u64| vectors.extend_from_slice(&value.to_le_bytes()[..width]);
    push_word(argv_ptrs.len() as u64);
    for ptr in argv_ptrs {
        push_word(ptr);
    }
    push_word(0);
    for ptr in env_ptrs {
        push_word(ptr);
    }
    push_word(0);
    let auxv_start = vector_bytes - auxv.len() * 2 * width;
    for (key, value) in auxv {
        push_word(key);
        push_word(value);
    }

    for (addr, bytes) in &payload_chunks {
        let end = addr
            .checked_add(bytes.len() as u64)
            .ok_or("lxe: initial stack payload overflow")?;
        if *addr < stack_bottom || end > stack_top {
            return Err("lxe: initial stack payload outside mapped stack");
        }
    }

    for (addr, bytes) in payload_chunks {
        copy_to_user_pd(pd_phys, addr, &bytes);
    }
    copy_to_user_pd(pd_phys, sp, &vectors);
    Ok((sp, alloc::sync::Arc::from(&vectors[auxv_start..]), args))
}

fn map_linux_sigreturn_trampoline(
    pd_phys: crate::memory::address::PhysAddr,
) -> Result<u32, &'static str> {
    install_sigreturn_trampoline(pd_phys)
}

fn describe_segments(
    maps: &mut crate::memory::vma::linux_maps::Maps,
    elf: &LinuxElfInfo,
    bias: u64,
    path: &str,
) {
    // execve and PT_INTERP use rootfs-relative lookup names. Linux maps
    // require absolute guest paths for file offsets to survive splits and
    // for the fault handler to identify executable-backed return sites.
    let path: alloc::sync::Arc<str> = if path.starts_with('/') {
        alloc::sync::Arc::from(path)
    } else {
        alloc::sync::Arc::from(alloc::format!("/{}", path))
    };
    for &(addr, len, offset, prot) in &elf.segments {
        if let Some(start) = addr.checked_add(bias) {
            maps.insert(start, len, prot, false, offset, Some(path.clone()));
        }
    }
}

fn load_linux_image_into_pd(
    maps: &mut crate::memory::vma::linux_maps::Maps,
    exe: &str,
    execfn: &str,
    image: &LinuxImage,
    pd_phys: crate::memory::address::PhysAddr,
    linux_rootfs: &str,
    argv: &[alloc::string::String],
    envp: &[alloc::string::String],
) -> Result<LoadResult, &'static str> {
    let data = image.prefix();
    if data.is_empty() {
        return Err("lxe: program file is empty");
    }

    let mut linux_elf = inspect_linux_elf(image)?;
    let compat = linux_elf.i386;
    let mut total_user_pages = if compat {
        #[cfg(target_arch = "x86_64")]
        {
            maps.insert(I386_STACK_TOP, PAGE_SIZE, 5, false, 0,
                        Some(alloc::sync::Arc::from("[sigreturn]")));
            map_i386_sigreturn(pd_phys)?
        }
        #[cfg(not(target_arch = "x86_64"))]
        return Err("lxe: i386 compatibility mode unavailable");
    } else {
        map_linux_sigreturn_trampoline(pd_phys)?
    };
    let stack_aslr_offset = random_page_offset(ASLR_STACK_MAX_PAGES) as u64 * PAGE_SIZE;
    let aslr_stack_top = (if compat { I386_STACK_TOP } else { USER_STACK_TOP }) - stack_aslr_offset;
    let stack_bottom = aslr_stack_top - USER_STACK_PAGES * PAGE_SIZE;
    let stack_flags = PAGE_WRITABLE | PAGE_USER | virtual_mem::page_nx_flag();

    let stack_mapped = virtual_mem::map_pages_range_in_pd(
        pd_phys,
        VirtAddr::new(stack_bottom),
        USER_STACK_PAGES,
        stack_flags,
        true,
    )?;

    let min_user_vaddr = 0x0001_0000;
    let main_load_bias = if linux_elf.is_dyn {
        if compat { I386_MAIN_DYN_BASE } else { LINUX_MAIN_DYN_BASE }
    } else {
        0
    };
    let elf_result = load_elf_from(data, Some(image), pd_phys, min_user_vaddr, main_load_bias)?;
    describe_segments(maps, &linux_elf, main_load_bias, exe);
    maps.insert(
        stack_bottom,
        aslr_stack_top - stack_bottom,
        3,
        false,
        0,
        Some(alloc::sync::Arc::from("[stack]")),
    );
    let mut entry_point = elf_result.entry;
    let brk = elf_result.brk;
    total_user_pages += elf_result.pages_mapped + stack_mapped;

    linux_elf.entry = elf_result.entry;
    if linux_elf.phdr_addr != 0 {
        linux_elf.phdr_addr = linux_elf
            .phdr_addr
            .checked_add(main_load_bias)
            .ok_or("lxe: AT_PHDR load bias overflow")?;
    }

    if let Some(ref interp_path) = linux_elf.interp_path {
        let translated_interp = lxe_resolve_interp_path(linux_rootfs, interp_path);
        let resolved_interp = match lxe_resolve_rootfs_path(linux_rootfs, &translated_interp) {
            Ok(path) => path,
            Err(err) => {
                crate::serial_verbose_println!(
                    "lxe loader: failed to resolve PT_INTERP '{}' translated='{}': {}",
                    interp_path,
                    translated_interp,
                    err
                );
                return Err(err);
            }
        };
        let interp_data = LinuxImage::open(&resolved_interp)?;
        let interp_info = inspect_linux_elf(&interp_data)?;
        if interp_info.i386 != compat || (compat && !interp_info.is_dyn) {
            return Err("lxe: incompatible ELF interpreter");
        }
        if interp_info.interp_path.is_some() {
            return Err("lxe: nested PT_INTERP is not supported");
        }
        let interp_load_bias = if interp_info.is_dyn {
            if compat { I386_INTERP_BASE } else { LINUX_INTERP_BASE }
        } else {
            0
        };
        let interp_result = load_elf_from(
            interp_data.prefix(),
            Some(&interp_data),
            pd_phys,
            min_user_vaddr,
            interp_load_bias,
        )?;
        describe_segments(
            maps,
            &interp_info,
            interp_load_bias,
            lxe_rootfs_relative(linux_rootfs, &resolved_interp),
        );
        entry_point = interp_result.entry;
        linux_elf.interp_base = interp_load_bias;
        total_user_pages += interp_result.pages_mapped;
        crate::serial_verbose_println!(
            "lxe loader: PT_INTERP '{}' entry={:#x} base={:#x} pages={}",
            interp_path,
            entry_point,
            interp_load_bias,
            interp_result.pages_mapped
        );
    }

    let (stack_top, auxv, args) = write_linux_initial_stack_vectors(
        pd_phys,
        aslr_stack_top,
        stack_bottom,
        argv,
        envp,
        &linux_elf,
        execfn,
        linux_rootfs == AXE_ROOT,
    )?;
    maps.auxv = Some(auxv);
    maps.argv = Some(args);
    #[cfg(target_arch = "x86_64")]
    {
        maps.executable = crate::fs::vfs::shm::Executable::from_fd(image.fd);
    }

    Ok(LoadResult {
        entry: entry_point,
        brk,
        user_pages: total_user_pages,
        stack_top,
    })
}

fn build_spawn_argv(path: &str, args: &str) -> alloc::vec::Vec<alloc::string::String> {
    let mut argv = alloc::vec::Vec::<alloc::string::String>::new();
    argv.push(alloc::string::String::from(path));
    // Native spawn carries a flat command line. Linux execve already
    // provides a vector and must never go through this parser.
    let mut word = alloc::string::String::new();
    let mut quoted = false;
    let mut started = false;
    let mut chars = args.chars().peekable();
    while let Some(c) = chars.next() {
        if !quoted && c.is_ascii_whitespace() {
            if started {
                argv.push(core::mem::take(&mut word));
                started = false;
            }
            continue;
        }
        started = true;
        match c {
            '"' => quoted = !quoted,
            '\\' if chars.peek() == Some(&'"') => {
                chars.next();
                word.push('"');
            }
            _ => word.push(c),
        }
    }
    if started {
        argv.push(word);
    }
    argv
}

/// The home folder of an account is the one that lxed prepares and that
/// `lxe run --user` names, see bin/lxe/linux/user.c. Only root uses `/root`.
/// Programs run what they find there, so nobody else may be able to change it.
fn default_envp(rootfs: &str, uid: u16) -> alloc::vec::Vec<alloc::string::String> {
    let user = if uid == 0 { "root".into() } else { alloc::format!("lxe-{uid}") };
    let own = if uid == 0 { "/root".into() } else { alloc::format!("/home/{user}") };
    let private = |(owner, _, mode): (u16, u16, u16)| {
        owner == uid && crate::fs::permissions::posix::shown(mode, true) & 0o222 == 0o200
    };
    let safe = crate::fs::vfs::get_permissions(&alloc::format!("{rootfs}{own}")).is_ok_and(private);
    let home = if safe { own } else { "/dev/null".into() };
    let prompt = if uid == 0 { "# " } else { "$ " };
    alloc::vec![
        alloc::string::String::from(
            "PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin",
        ),
        alloc::format!("HOME={home}"),
        alloc::string::String::from("PWD=/"),
        alloc::string::String::from("TERM=xterm-256color"),
        alloc::string::String::from("SHELL=/bin/bash"),
        alloc::format!("USER={user}"),
        alloc::format!("LOGNAME={user}"),
        // Without UTF-8 programs cannot show or save most characters. LC_ALL
        // stays unset, it would override the language a user selects.
        alloc::string::String::from("LANG=C.UTF-8"),
        alloc::string::String::from("LD_HWCAP_MASK=0"),
        alloc::format!("PS1={prompt}"),
        alloc::string::String::from("LXE=1"),
    ]
}

/// Load and run a Linux x86_64 ELF through lxe.
pub fn load_and_run_with_args(path: &str, name: &str, args: &str) -> Result<u32, &'static str> {
    load_and_run_with_args_stdio(path, name, args, super::SpawnStdio::NONE)
}

pub fn load_and_run_with_args_stdio(
    path: &str,
    name: &str,
    args: &str,
    stdio: super::SpawnStdio,
) -> Result<u32, &'static str> {
    #[cfg(not(target_arch = "x86_64"))]
    {
        let _ = (path, name, args, stdio);
        return Err("lxe: Linux x86_64 ABI requires an x86_64 kernel");
    }

    #[cfg(target_arch = "x86_64")]
    load_and_run_with_args_x86_64(path, name, args, stdio, false, None, None, None)
}

#[path = "android.rs"]
mod android;
const AXE_ROOT: &str = "/System/axe";

pub(crate) fn spawn_android(
    path: &str, args: &str, stdio: super::SpawnStdio,
    package: Option<(&str, u32, u32)>,
    files: Option<crate::task::scheduler::InheritedFiles>,
) -> Result<u32, &'static str> {
    let name = path.strip_prefix("/System/axe/system/bin/").ok_or("AXE: invalid location")?;
    if name.eq_ignore_ascii_case("activity") != package.is_some() {
        return Err("AXE: activity host requires a package");
    }
    if name.is_empty() || name.len() > 120 || name.starts_with('.')
        || !name.bytes().all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
        || !crate::fs::vfs::tmpfs::native_path(path)
    {
        return Err("AXE: invalid system image");
    }
    #[cfg(target_arch = "x86_64")]
    return load_and_run_with_args_x86_64(path, name, args, stdio, true, package, files, None);
    #[cfg(not(target_arch = "x86_64"))]
    Err("AXE: x86-64 required")
}

/// The arguments as other processes read them, each with a zero byte at its end.
fn command_line(argv: &[alloc::string::String]) -> alloc::string::String {
    const MOST: usize = 32 << 10;
    let mut line = alloc::string::String::new();
    for arg in argv {
        let room = MOST.saturating_sub(line.len() + 1);
        line.push_str(&arg[..arg.floor_char_boundary(room)]);
        line.push('\0');
        if arg.len() > room {
            break;
        }
    }
    line
}

#[cfg(target_arch = "x86_64")]
pub(super) fn load_and_run_with_args_x86_64(
    path: &str,
    name: &str,
    args: &str,
    stdio: super::SpawnStdio,
    android: bool,
    package: Option<(&str, u32, u32)>,
    files: Option<crate::task::scheduler::InheritedFiles>,
    mac: Option<super::macos::MacStart>,
) -> Result<u32, &'static str> {
    let is_mac = mac.is_some();
    let linux_rootfs = if is_mac { "".into() } else if android { AXE_ROOT.into() } else { lxe_rootfs_for_binary(path) };
    let resolved = if is_mac { Ok(path.into()) } else { lxe_resolve_rootfs_path(&linux_rootfs, path) };
    let load_path = match resolved {
        Ok(path) => path,
        Err(err) => {
            crate::serial_verbose_println!(
                "lxe loader: failed to resolve binary path='{}': {}",
                path,
                err
            );
            return Err(err);
        }
    };
    // Loaded and named by the same path. A link that has just been put there
    // would lead somewhere else the next time.
    let load_path = crate::task::app_id::real_path(&load_path);

    if let Ok((uid, gid, mode)) = crate::fs::vfs::get_permissions(&load_path) {
        if !crate::fs::permissions::check_permission(
            uid,
            gid,
            mode,
            crate::fs::permissions::PERM_READ,
        ) {
            return Err("Permission denied");
        }
    }

    if android && path != load_path { return Err("AXE: unexpected image alias"); }
    let data = LinuxImage::open(&load_path)?;
    if android {
        android::validate(&data)?;
    }
    let library = package.map(|(name, offset, len)| android::library(name, offset, len)).transpose()?;

    let pd_phys = virtual_mem::create_user_page_directory_no_low_identity()
        .ok_or("Failed to create user page directory")?;
    // LXE launches via an anyOS path. Give Linux argv[0] the path visible
    // inside its rootfs so re-exec does not translate the prefix twice.
    let argv0 = path.strip_prefix(&linux_rootfs).filter(|p| p.starts_with('/')).unwrap_or(path);
    let (argv, mac_env, mac_place) = match mac {
        Some(mut start) => {
            let place = super::macos::mac_program(&mut start.argv, &start.envp);
            (start.argv, Some(start.envp), Some(place))
        }
        None => (build_spawn_argv(argv0, args), None, None),
    };
    let envp = if let Some(env) = mac_env { env } else if android {
        let mut env = alloc::vec!["ANDROID_ROOT=/system".into(), "ANDROID_DATA=/data".into(),
            "PATH=/system/bin".into(), "AXE=1".into()];
        if files.is_some() {
            let id = args.strip_prefix("/system/bin/axe-runtime ")
                .filter(|id| crate::task::abi::valid_android_package(id))
                .ok_or("AXE: invalid runtime package")?;
            env.push(alloc::format!("AXE_PACKAGE={}", id));
            env.push("AXE_FRAME_FD=3".into());
            if files.as_ref().is_some_and(|files| files.axe_has_storage()) {
                env.push("AXE_PROFILE_PIPE=1".into());
            }
        }
        env
    } else { default_envp(&linux_rootfs, crate::task::scheduler::current_thread_uid()) };
    let abi = if is_mac {
        crate::task::abi::AbiPersonality::MacX86_64
    } else if android {
        crate::task::abi::AbiPersonality::AndroidX86_64
    } else if elf_class(data.prefix()) == ELFCLASS32 {
        crate::task::abi::AbiPersonality::LinuxI386
    } else {
        crate::task::abi::AbiPersonality::LinuxX86_64
    };
    let mut maps = crate::memory::vma::linux_maps::Maps::default();
    let mut result = match load_linux_image_into_pd(
        &mut maps,
        argv0,
        argv0,
        &data,
        pd_phys,
        &linux_rootfs,
        &argv,
        &envp,
    ) {
        Ok(result) => result,
        Err(err) => {
            virtual_mem::destroy_user_page_directory(pd_phys);
            return Err(err);
        }
    };

    if let Some((file, info, path)) = library {
        const LIBRARY_BASE: u64 = 0x5000_0000;
        match load_elf_from(file.prefix(), Some(&file), pd_phys, LIBRARY_BASE, LIBRARY_BASE) {
            Ok(lib) => {
                describe_segments(&mut maps, &info, LIBRARY_BASE, &path);
                result.user_pages += lib.pages_mapped;
            }
            Err(err) => {
                virtual_mem::destroy_user_page_directory(pd_phys);
                return Err(err);
            }
        }
    }

    let name = package.map_or(name, |(package, _, _)| package);
    // The host of an app is the same for all of them.
    let place = if let Some(place) = mac_place {
        place
    } else if android {
        alloc::format!("{load_path}/{name}")
    } else {
        load_path.clone()
    };
    let tid = crate::task::scheduler::spawn_blocked(user_thread_trampoline, 100, name);
    if tid == 0 {
        crate::memory::vma::destroy_process(pd_phys);
        virtual_mem::destroy_user_page_directory(pd_phys);
        return Err("Failed to create thread");
    }

    let mmap_rand = random_page_offset(ASLR_MMAP_MAX_PAGES);
    let mmap_start = MMAP_BASE.wrapping_add(mmap_rand as u64 * PAGE_SIZE);
    crate::task::scheduler::set_thread_mmap_next(tid, mmap_start);
    crate::memory::vma::init_process_in(pd_phys, mmap_start, low_window(result.brk));
    crate::memory::vma::edit_maps(pd_phys, |dest| *dest = maps);
    crate::task::scheduler::set_thread_user_info(tid, pd_phys, result.brk);
    crate::task::scheduler::set_thread_abi(tid, abi);
    crate::task::scheduler::set_thread_linux_rootfs(tid, &linux_rootfs);
    let exe = load_path.strip_prefix(&linux_rootfs).unwrap_or(&load_path);
    crate::task::scheduler::set_thread_linux_exe(tid, alloc::sync::Arc::from(exe));
    let mut cwd = [0u8; 512];
    let len = if is_mac { crate::task::scheduler::current_thread_cwd(&mut cwd) } else { 0 };
    let cwd = core::str::from_utf8(&cwd[..len]).ok().filter(|dir| dir.starts_with('/')).unwrap_or("/");
    crate::task::scheduler::set_thread_cwd(tid, cwd);
    if result.user_pages > 0 {
        crate::task::scheduler::adjust_thread_user_pages(tid, result.user_pages as i32);
    }

    if !try_store_pending_program(tid, result.entry, result.stack_top, 0) {
        crate::serial_verbose_println!(
            "lxe load_and_run: pending-program table full for '{}' (tid={})",
            path,
            tid
        );
        crate::task::scheduler::kill_thread(tid);
        return Err("Too many pending programs");
    }
    if !args.is_empty() {
        crate::task::scheduler::set_thread_args(tid, args);
    }

    let parent_caps = crate::task::scheduler::current_thread_capabilities();
    let caps = if android { 0 } else if parent_caps == 0 {
        crate::task::capabilities::CAP_ALL
    } else {
        parent_caps | crate::task::capabilities::CAP_AUTO_GRANTED
    };
    crate::task::scheduler::set_thread_capabilities(tid, caps);
    crate::task::scheduler::set_thread_app_id(tid, &crate::task::app_id::of_loaded(&place));
    crate::task::scheduler::set_thread_origin(tid, place.into());

    let uid = crate::task::scheduler::current_thread_uid();
    let gid = crate::task::scheduler::current_thread_gid();
    crate::task::scheduler::set_thread_identity(tid, uid, gid);
    if !android && !is_mac {
        crate::syscall::handlers::capture::linux::started(tid, &load_path, args);
    }

    let fmt = if abi.is_i386() { "elf32" } else { "elf64" };
    crate::serial_verbose_println!(
        "spawn: '{}' -> T{} ({}, {} pages, entry={:#x})",
        path,
        tid,
        fmt,
        result.user_pages,
        result.entry
    );

    // Linux userspace probes terminal state very early (isatty/ioctl TCGETS).
    // Attach PTY stdio before wake so bash/readline never observes legacy fds.
    if !android && !is_mac {
        super::inherit_environment(pd_phys);
    }
    super::apply_spawn_stdio(tid, stdio);
    crate::ipc::pty::enable_signals(stdio.pty_id);
    if let Some(files) = files {
        files.install(tid);
    }

    crate::drivers::module::program::created(path, pd_phys.as_u64());
    crate::task::scheduler::wake_thread(tid);
    Ok(tid)
}

fn decref_fd_kind(kind: crate::fs::fd_table::FdKind) {
    use crate::fs::fd_table::FdKind;
    match kind {
        FdKind::File { global_id } => crate::fs::vfs::decref(global_id),
        FdKind::PipeRead { pipe_id } => crate::ipc::anon_pipe::decref_read(pipe_id),
        FdKind::PipeWrite { pipe_id } => crate::ipc::anon_pipe::decref_write(pipe_id),
        FdKind::PipeReadWrite { pipe_id } => crate::ipc::anon_pipe::decref_duplex(pipe_id),
        FdKind::UnixPty { end } => { end.decref(); }
        FdKind::LinuxProc { file, pid, .. } => crate::syscall::linux::release_proc_fd(file, pid),
        FdKind::LinuxPath { id } => crate::syscall::linux::path_decref(id),
        FdKind::LinuxEvent { id } => crate::syscall::linux::event_decref(id),
        FdKind::LinuxSocket { socket_id } => crate::syscall::linux::socket_decref(socket_id),
        FdKind::Tty
        | FdKind::PtySlave { .. }
        | FdKind::LinuxFramebuffer { .. }
        | FdKind::None => {}
    }
}

fn close_current_cloexec_fds() {
    for kind in crate::task::scheduler::current_fd_close_cloexec() {
        if let crate::fs::fd_table::FdKind::File { global_id } = kind {
            crate::fs::vfs::ofd::closing(global_id);
        }
        decref_fd_kind(kind);
    }
}

/// Replace the current Linux ABI process image with an ELF64 Linux binary.
/// On success, never returns. On failure, leave the original image intact.
/// A thread overtaken by exit_group or another exec exits at syscall return.
pub fn exec_current_linux_process(
    load_path: alloc::string::String,
    execfn: alloc::string::String,
    data: LinuxImage,
    mut argv: Vec<alloc::string::String>,
    envp: Vec<alloc::string::String>,
) -> &'static str {
    let tid = crate::task::scheduler::current_tid();
    let old_pd = match crate::task::scheduler::current_thread_page_directory() {
        Some(pd) => pd,
        None => return "lxe execve: no page directory on current thread",
    };

    let new_pd = match virtual_mem::create_user_page_directory_no_low_identity() {
        Some(pd) => pd,
        None => return "lxe execve: failed to create page directory",
    };

    let before = crate::task::scheduler::current_thread_abi();
    let is_mac = before == crate::task::abi::AbiPersonality::MacX86_64;
    if is_mac && !super::macos::may_exec(&load_path) {
        return "MXE: only the host can be started";
    }
    // Another program from here on, except for an Android app: its tools belong
    // to the app.
    let place = (before != crate::task::abi::AbiPersonality::AndroidX86_64).then(|| {
        crate::task::app_id::real_path(&if is_mac { super::macos::mac_program(&mut argv, &envp) } else { load_path.clone() })
    });
    let linux_rootfs = if is_mac { "" } else { LXE_ROOTFS };
    let abi = if is_mac {
        crate::task::abi::AbiPersonality::MacX86_64
    } else if elf_class(data.prefix()) == ELFCLASS32 {
        crate::task::abi::AbiPersonality::LinuxI386
    } else {
        crate::task::abi::AbiPersonality::LinuxX86_64
    };
    let mut maps = crate::memory::vma::linux_maps::Maps::default();
    let path = lxe_rootfs_relative(linux_rootfs, &load_path);
    let result = match load_linux_image_into_pd(
        &mut maps,
        path,
        &execfn,
        &data,
        new_pd,
        linux_rootfs,
        &argv,
        &envp,
    ) {
        Ok(result) => result,
        Err(err) => {
            crate::memory::vma::destroy_process(new_pd);
            virtual_mem::destroy_user_page_directory(new_pd);
            return err;
        }
    };

    // jump_to_user_mode never returns. Drop all staging allocations before
    // switching address spaces or every compiler invocation pins its ELF.
    drop(data);
    drop(envp);
    drop(execfn);
    // Only the winner may close shared FDs, reset handlers, or retire the
    // old address space. The losing image has never run on another CPU.
    if !crate::task::scheduler::terminate_exec_siblings(tid, old_pd) {
        crate::memory::vma::destroy_process(new_pd);
        virtual_mem::destroy_user_page_directory(new_pd);
        return "lxe execve: superseded by concurrent group exit or exec";
    }

    let mmap_rand = random_page_offset(ASLR_MMAP_MAX_PAGES);
    let mmap_start = MMAP_BASE.wrapping_add(mmap_rand as u64 * 4096);
    crate::memory::vma::init_process_in(new_pd, mmap_start, low_window(result.brk));
    crate::memory::vma::edit_maps(new_pd, |dest| *dest = maps);
    close_current_cloexec_fds();

    crate::syscall::linux::release_robust_list();
    crate::syscall::linux::drop_exec_timers();
    crate::task::scheduler::current_signal_reset_caught_for_exec();
    crate::task::scheduler::set_thread_abi(tid, abi);
    crate::task::scheduler::set_thread_linux_rootfs(tid, linux_rootfs);
    let exe = load_path.strip_prefix(linux_rootfs).unwrap_or(&load_path);
    crate::task::scheduler::set_thread_linux_exe(tid, alloc::sync::Arc::from(exe));
    if let Some(place) = place {
        crate::task::scheduler::set_thread_app_id(tid, &crate::task::app_id::of_loaded(&place));
        crate::task::scheduler::set_thread_origin(tid, place.into());
    }
    crate::task::scheduler::set_thread_linux_fs_base(tid, 0);
    crate::task::scheduler::set_thread_user_gs_base(tid, 0);
    let exec_name = load_path
        .rfind('/')
        .map(|pos| &load_path[pos + 1..])
        .unwrap_or(&load_path);
    crate::task::scheduler::set_thread_name(tid, exec_name);
    if !argv.is_empty() {
        crate::task::scheduler::set_thread_args(tid, &command_line(&argv));
    }
    drop(argv);
    drop(load_path);
    crate::task::env::rekey_env(old_pd.0, new_pd.0);
    crate::syscall::linux::exec_semaphores(old_pd, new_pd);

    // A context switch saves the hardware CR3 back into thread.context.
    // Publish the new page table with interrupts off until it is active,
    // otherwise preemption can restore the old (soon freed) page directory.
    crate::arch::hal::save_and_disable_interrupts();
    crate::task::scheduler::exec_update_thread(tid, new_pd, result.brk, result.user_pages);
    crate::task::scheduler::set_thread_mmap_next(tid, mmap_start);
    #[cfg(target_arch = "x86_64")]
    let new_cr3 = match crate::task::scheduler::current_thread_context_page_table() {
        Some(cr3) if cr3 != 0 => cr3,
        _ => new_pd.as_u64(),
    };

    unsafe {
        #[cfg(target_arch = "x86_64")]
        {
            core::arch::asm!("mov cr3, {}", in(reg) new_cr3, options(nostack));
            crate::arch::x86::power::wrmsr(0xC000_0100, 0);
            crate::arch::x86::gdt::restore_kernel_gdt(crate::arch::x86::smp::current_cpu_id() as usize);
        }
        #[cfg(target_arch = "aarch64")]
        {
            core::arch::asm!("msr ttbr0_el1, {}", in(reg) new_pd.as_u64(), options(nomem, nostack));
            core::arch::asm!("isb", options(nomem, nostack));
        }
    }

    // Even when no sibling is current it may still be switching off old_pd.
    // The reaper observes the completion published after the hardware switch.
    crate::task::scheduler::retire_exec_pd(old_pd);

    #[cfg(target_arch = "x86_64")]
    unsafe {
        crate::task::debug::program_start(result.entry);
        jump_to_user_mode(result.entry, result.stack_top)
    }

    #[cfg(target_arch = "aarch64")]
    unsafe {
        jump_to_user_mode(result.entry, result.stack_top)
    }

    #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
    {
        "lxe execve: unsupported architecture"
    }
}
