use super::*;

pub(crate) mod args;
mod variables;
pub(crate) mod temp;
#[cfg(target_arch = "x86_64")]
mod image;
#[cfg(target_arch = "x86_64")]
pub(crate) mod shared;
#[cfg(target_arch = "x86_64")]
mod assembly;
mod reloc;
#[cfg(all(feature = "kunit", target_arch = "x86_64"))]
pub(crate) use reloc::test as test_relocations;
pub(crate) mod gaps;
#[cfg(target_arch = "x86_64")]
mod api_set;
pub(crate) mod approval;
pub(crate) use args::split as split_command_line;

#[cfg(target_arch = "x86_64")]
mod ldr;
#[cfg(target_arch = "x86_64")]
mod managed;
#[cfg(target_arch = "x86_64")]
mod resources;
#[cfg(target_arch = "x86_64")]
mod tls;
#[cfg(target_arch = "x86_64")]
mod pe32;
#[cfg(target_arch = "x86_64")]
mod startup;
#[cfg(target_arch = "x86_64")]
pub(crate) use pe32::{load_plugin32, plugin_dependency32};

use crate::memory::address::{PhysAddr, VirtAddr};
use crate::memory::virtual_mem;
use alloc::{
    string::{String, ToString},
    vec::Vec,
};

const IMAGE_DOS_SIGNATURE: u16 = 0x5A4D;
const IMAGE_NT_SIGNATURE: u32 = 0x0000_4550;
const IMAGE_FILE_MACHINE_AMD64: u16 = 0x8664;
const IMAGE_NT_OPTIONAL_HDR64_MAGIC: u16 = 0x20B;
const IMAGE_SUBSYSTEM_WINDOWS_GUI: u16 = 2;
const IMAGE_SUBSYSTEM_WINDOWS_CUI: u16 = 3;

const IMAGE_SCN_MEM_EXECUTE: u32 = 0x2000_0000;
const IMAGE_SCN_MEM_WRITE: u32 = 0x8000_0000;

const IMAGE_DIRECTORY_ENTRY_EXPORT: usize = 0;
const IMAGE_DIRECTORY_ENTRY_IMPORT: usize = 1;
const IMAGE_DIRECTORY_ENTRY_BASERELOC: usize = 5;
const IMAGE_DIRECTORY_ENTRY_TLS: usize = 9;
const IMAGE_ORDINAL_FLAG64: u64 = 0x8000_0000_0000_0000;

const MAX_PE_SECTIONS: usize = 96;
const MAX_PE_IMAGE_SIZE: u64 = 512 * 1024 * 1024;
const MAX_SYMBOL_BYTES: usize = crate::syscall::windows::MAX_WXE_SYMBOL_BYTES;
const MAX_WXE_DLLS: usize = crate::syscall::windows::MAX_WXE_MODULES_PER_PROCESS - 2;
const MAX_IMPORT_DESCRIPTORS: usize = 256;
// The Python binding of Qt Widgets takes 5418 functions from one library.
const MAX_IMPORTS_PER_DLL: usize = 32768;
const MAX_EXPORTS_PER_DLL: usize = crate::syscall::windows::MAX_WXE_EXPORTS;
const MAX_FORWARDER_DEPTH: u32 = 8;
const WXE_SYSTEM32: &str = "/System/var/wxe/drive_c/Windows/System32";
const WXE_DRIVE_C_ROOT: &str = "/System/var/wxe/drive_c";
const WXE_PROCESS_BLOCK_BASE: u64 = 0x0000_7FFE_E000_0000;
// Keep the PEB, CRT and PE32 string offsets stable. The Win64 TEB
// requires two pages for fields such as ReservedForOle at 0x1758.
const WXE_TEB_BASE: u64 = WXE_PROCESS_BLOCK_BASE + 0x8000;
const WXE_PEB_BASE: u64 = WXE_PROCESS_BLOCK_BASE + 0x1000;
const WXE_PROCESS_PARAMS_BASE: u64 = WXE_PROCESS_BLOCK_BASE + 0x2000;
const WXE_STRINGS_BASE: u64 = WXE_PROCESS_BLOCK_BASE + 0x3000;
const WXE_PROCESS_BLOCK_PAGES: u64 = 10;
const WXE_PROCESS_BLOCK_SIZE: usize = (WXE_PROCESS_BLOCK_PAGES as usize) * PAGE_SIZE as usize;
const WXE_CMDLINE_A_ADDR: u64 = WXE_STRINGS_BASE;
const WXE_CMDLINE_W_ADDR: u64 = WXE_STRINGS_BASE + 0x0800;
const WXE_MAX_STRING_BYTES: usize = 0x0800;
/// CRT scratch area inside the process block (errno / argc / argv) used by the
/// generated ucrtbase stubs. Must match `libwxecore::wxedll`.
const WXE_CRT_SCRATCH_BASE: u64 = WXE_PROCESS_BLOCK_BASE + 0x7000;
const WXE_ARGC_ADDR: u64 = WXE_CRT_SCRATCH_BASE + 0x08;
const WXE_ARGV_PTR_ADDR: u64 = WXE_CRT_SCRATCH_BASE + 0x10;
const WXE_WARGV_PTR_ADDR: u64 = WXE_CRT_SCRATCH_BASE + 0x18;
/// Command line and CRT arguments of a 64-bit process, as large as needed.
/// Lies between the process block and the TLS templates of plugins.
const WXE_ARGUMENTS_BASE: u64 = WXE_PROCESS_BLOCK_BASE + 0x0800_0000;
/// Longest command line of CreateProcess, including its terminator.
const WXE_COMMAND_LINE_UNITS: usize = 32768;
const WXE_CRT_DATA: u64 = WXE_CRT_SCRATCH_BASE + 0x600;
/// Pointers for GetCommandLineA and GetCommandLineW.
const WXE_CMDLINE_PTRS: u64 = WXE_CRT_SCRATCH_BASE + 0x800;
/// Pointers to the environment as UTF-8 and UTF-16 and to its two vectors.
const WXE_ENVIRONMENT_PTRS: u64 = WXE_CRT_SCRATCH_BASE + 0x810;
/// Environment of a 64-bit process, after the space for the arguments.
const WXE_VARIABLES_BASE: u64 = WXE_ARGUMENTS_BASE + 0x0100_0000;
/// Executable page holding the shared unresolved-import stub, placed right
/// after the process block. One page, `xor eax,eax; ret`.
const WXE_IMPORT_STUB_ADDR: u64 = WXE_PROCESS_BLOCK_BASE + WXE_PROCESS_BLOCK_SIZE as u64;

#[derive(Clone, Copy)]
struct PeImageInfo {
    console: bool,
    i386: bool,
    is_dll: bool,
    large_address: bool,
    entry_rva: u32,
    image_base: u64,
    size_of_image: u32,
    size_of_headers: u32,
    section_count: u16,
    sections_offset: usize,
    resources: (u32, u32),
    export_rva: u32,
    export_size: u32,
    import_rva: u32,
    import_size: u32,
    position_independent: bool,
    dynamic_base: bool,
    /// The bytes are laid out by RVA, not as in the file.
    flat: bool,
    /// Sections that are not among the bytes. Only in a flat image.
    gaps: gaps::Gaps,
    reloc_rva: u32,
    reloc_size: u32,
    tls_rva: u32,
    tls_size: u32,
}

struct PeSection {
    virtual_address: u32,
    virtual_size: u32,
    raw_ptr: u32,
    raw_size: u32,
    characteristics: u32,
}

#[cfg(target_arch = "x86_64")]
struct WxeLoadedModule {
    path: String,
    name: String,
    data: alloc::sync::Arc<image::DllImage>,
    info: PeImageInfo,
}

#[cfg(target_arch = "x86_64")]
struct WxeLoadContext {
    missing: Option<String>,
    app_dir: String,
    /// Library directories of the App-V package of the program.
    package_dirs: Vec<String>,
    private: Vec<(String, String)>,
    local_d3d11: bool,
    // Postorder, so dependencies receive PROCESS_ATTACH before their importers.
    init_order: Vec<usize>,
    depth: usize,
    modules: Vec<WxeLoadedModule>,
    user_pages: u32,
}

struct WxeRuntimePointers {
    pages: u32,
    command_line_a: u64,
    command_line_w: u64,
    environment_a: u64,
    environment_w: u64,
}

/// Load a Windows x86_64 PE through wxe. Its first thread waits to be resumed.
pub fn load_suspended(path: &str, name: &str, args: &str) -> Result<u32, &'static str> {
    load(path, name, args, super::SpawnStdio::NONE, None, true)
}

/// Load and run a Windows x86_64 PE through wxe.
pub fn load_and_run_with_args_stdio(
    path: &str,
    name: &str,
    args: &str,
    stdio: super::SpawnStdio,
    account: Option<(u16, u16)>,
) -> Result<u32, &'static str> {
    load(path, name, args, stdio, account, false)
}

fn load(
    path: &str,
    name: &str,
    args: &str,
    stdio: super::SpawnStdio,
    account: Option<(u16, u16)>,
    suspended: bool,
) -> Result<u32, &'static str> {
    #[cfg(not(target_arch = "x86_64"))]
    {
        let _ = (path, name, args, stdio, account, suspended);
        return Err("wxe: Windows x86_64 ABI requires an x86_64 kernel");
    }

    #[cfg(target_arch = "x86_64")]
    load_and_run_with_args_x86_64(path, name, args::CommandLine::of(args), stdio, None, None, None, 0, None, suspended, None, None, None,
        account.map(|ids| approval::Account { ids, approved: None }), false)
}

#[cfg(target_arch = "x86_64")]
pub(crate) fn load_and_run_with_args_x86_64(
    path: &str,
    name: &str,
    line: args::CommandLine<'_>,
    stdio: super::SpawnStdio,
    inherited: Option<(crate::task::scheduler::InheritedFiles, Option<&[u64]>)>,
    working_directory: Option<&str>,
    environment: Option<Vec<String>>,
    boost: i8,
    // Receives a handle of the calling process to the new one.
    handle: Option<&mut u64>,
    suspended: bool,
    limits: Option<crate::task::restriction::Limits>,
    // How the creator wants the first window to appear.
    show: Option<u8>,
    new_console: Option<crate::syscall::windows::console::Streams>,
    // Runs as this account and not as the one of the creator.
    account: Option<approval::Account>,
    // Begins a process group, see `console_events`.
    new_group: bool,
) -> Result<u32, &'static str> {
    let args = line.args;
    // The program, its libraries and its identifier come from one place. A
    // link could lead elsewhere between two of them.
    let path = &*crate::task::app_id::real_path(path);
    if let Ok((uid, gid, mode)) = crate::fs::vfs::get_permissions(path) {
        if !crate::fs::permissions::check_permission(
            uid,
            gid,
            mode,
            crate::fs::permissions::PERM_READ,
        ) {
            return Err("Permission denied");
        }
    }

    let approved = account.and_then(|account| account.approved);
    // Somebody has agreed to the bytes of the file, not to those in memory.
    let mut shared = if approved.is_none() { shared::open_program(path) } else { None };
    let mut data = Vec::new();
    let mut info = match &shared {
        Some(program) => program.image.info(),
        None => {
            data = image::program(path)?;
            inspect_pe_inner(&data, true, true)?
        }
    };
    if info.is_dll {
        return Err("wxe: DLL is not a process image");
    }

    let bytes = shared.as_ref().map_or(&data[..], |program| program.image.bytes());
    approval::check(account.as_ref(), bytes, &info, path, environment.as_deref())?;

    // An IL-only program has no native 64-bit code of its own. As in Windows
    // it becomes the main image, and the thread starts in the shim of the
    // installed .NET Framework. Never dispatch a mixed-mode assembly or a
    // 32BITREQUIRED image through this path.
    let mut managed = shared.is_none() && managed::needs_shim(&data, &info);
    if managed {
        if managed::installed() {
            managed::as_main_image(&mut info);
        } else {
            // Without it an optional Mono runtime serves in an embedding
            // host. The PEB keeps the original image name and command line.
            managed = false;
            let host = alloc::format!("{WXE_SYSTEM32}/wxemanaged.exe");
            data = image::program(&host)?;
            info = inspect_pe_inner(&data, false, false)?;
            if info.is_dll || info.i386 {
                return Err("wxe: invalid managed startup host");
            }
        }
    }

    // Prefer relocating classic low-base AMD64 programs. Like PE32, a fixed
    // main EXE can use the private interval between the 64 KiB null guard
    // and shared DLIBs. The page directory below has no low identity map.
    // inspect_pe_inner already checked alignment and the null guard.
    if !info.i386 && info.image_base < PROGRAM_LOAD_ADDR {
        let target = 0x1_4000_0000;
        validate_user_image_range(target, info.size_of_image as u64)?;
        if info.reloc_rva == 0 && info.reloc_size == 0 {
            if info.image_base + info.size_of_image as u64 > crate::memory::user_vmap::DLIB_REGION_START {
                return Err("wxe: fixed executable overlaps reserved libraries");
            }
        } else {
            if info.reloc_rva == 0 || info.reloc_size == 0 {
                return Err("wxe: invalid base relocation directory");
            }
            let dir = rva_to_file_offset(&data, &info, info.reloc_rva, info.reloc_size as usize)
                .ok_or("wxe: invalid base relocation directory")?;
            relocate_pe64(&mut data, &info, dir, target)?;
            info.image_base = target;
        }
    }

    let pd_phys = virtual_mem::create_user_page_directory_no_low_identity()
        .ok_or("Failed to create user page directory")?;
    let mmap_rand = random_page_offset(ASLR_MMAP_MAX_PAGES);
    use crate::memory::user_vmap::{MMAP_LIMIT, PE32_LARGE_LIMIT, PE32_LIMIT, PE32_LOW};
    let low = match (info.i386, info.large_address) {
        (false, _) => (MMAP_BASE, MMAP_LIMIT),
        (true, true) => (PE32_LOW, PE32_LARGE_LIMIT),
        (true, false) => (PE32_LOW, PE32_LIMIT),
    };
    let mmap_start = low.0 + mmap_rand as u64 * PAGE_SIZE;
    crate::memory::vma::init_process_in(pd_phys, mmap_start, low);
    let environment = environment.map(|vars| wow64_environment(vars, info.i386));
    let place = crate::syscall::windows::background::Place::of_child(account.is_some() && approved.is_none());
    // First, so that nothing else takes its fixed address.
    let mut missing = None;
    let loaded = if let Err(why) = crate::syscall::windows::shared_data::show(pd_phys) {
        Err(why)
    } else if info.i386 {
        pe32::load(data, pd_phys, info, path, line, environment, place, &mut missing)
    } else {
        let pages = shared.as_ref().and_then(|program| program.map(pd_phys).ok());
        let own = if shared.is_some() && pages.is_none() {
            // Its address or the memory is taken, so it gets a copy as before.
            shared = None;
            image::program(path).and_then(|file| {
                data = file;
                info = inspect_pe_inner(&data, false, false)?;
                approval::check(account.as_ref(), &data, &info, path, environment.as_deref())
            })
        } else {
            Ok(())
        };
        let bytes = shared.as_ref().map_or(&data[..], |program| program.image.bytes());
        own.and_then(|()| {
            load_pe_image_into_pd(bytes, pages, pd_phys, &info, path, name, line, environment, managed, place, &mut missing)
        })
    };
    // Transfer only explicitly inheritable Windows objects, before the
    // child is published. An ordinary launch never receives these slots.
    let loaded = loaded.and_then(|result| {
        if let Some((_, filter)) = &inherited {
            crate::syscall::windows::inherit_handles(pd_phys.as_u64(), *filter)?;
        }
        Ok(result)
    });
    let result = match loaded {
        Ok(result) => result,
        Err(err) => {
            crate::syscall::windows::cleanup_process(pd_phys.as_u64());
            crate::memory::vma::destroy_process(pd_phys);
            virtual_mem::destroy_user_page_directory(pd_phys);
            return Err(err);
        }
    };

    let tid = crate::task::scheduler::spawn_blocked_windows(
        if missing.is_some() { startup::missing_library } else { user_thread_trampoline },
        crate::syscall::windows::NORMAL_PRIORITY.saturating_add_signed(boost),
        name,
    );
    if tid == 0 {
        crate::syscall::windows::cleanup_process(pd_phys.as_u64());
        crate::memory::vma::destroy_process(pd_phys);
        virtual_mem::destroy_user_page_directory(pd_phys);
        return Err("Failed to create thread");
    }

    // CLIENT_ID belongs to the new process. Its initial thread is also
    // the process leader in anyOS. Publish both before it can enter user mode.
    use crate::task::{abi::AbiPersonality, scheduler};
    scheduler::set_thread_mmap_next(tid, mmap_start);
    scheduler::set_thread_user_info(tid, pd_phys, result.brk);
    if info.i386 {
        copy_to_user_pd(pd_phys, pe32::TEB + 0x20, &tid.to_le_bytes());
        copy_to_user_pd(pd_phys, pe32::TEB + 0x24, &tid.to_le_bytes());
        scheduler::set_thread_abi(tid, AbiPersonality::WindowsI386);
        scheduler::set_thread_linux_fs_base(tid, pe32::TEB);
    } else {
        let id = (tid as u64).to_le_bytes();
        copy_to_user_pd(pd_phys, WXE_TEB_BASE + 0x40, &id);
        copy_to_user_pd(pd_phys, WXE_TEB_BASE + 0x48, &id);
        scheduler::set_thread_abi(tid, AbiPersonality::WindowsX86_64);
        scheduler::set_thread_windows_gs_base(tid, WXE_TEB_BASE);
    }
    // A program that anyOS starts begins in its own folder, unless the
    // starter is in one of drive C.
    // A Windows child inherits the caller's directory even when loading
    // its image from a different folder.
    let mut cwd_bytes = [0u8; 512];
    let length = scheduler::current_thread_cwd(&mut cwd_bytes);
    let inherited_cwd = core::str::from_utf8(&cwd_bytes[..length]).unwrap_or("");
    let on_c_drive = |dir: &str| crate::syscall::windows::places::on_drive(dir).is_some();
    let windows_parent = matches!(
        scheduler::current_thread_abi(),
        AbiPersonality::WindowsX86_64 | AbiPersonality::WindowsI386
    );
    let cwd = if let Some(dir) = working_directory {
        dir
    } else if account.is_some() {
        WXE_SYSTEM32
    } else if !inherited_cwd.is_empty() && (windows_parent || on_c_drive(inherited_cwd)) {
        inherited_cwd
    } else {
        path.rsplit_once('/')
            .map(|(dir, _)| dir)
            .filter(|dir| !dir.is_empty() && dir.len() < 512)
            .unwrap_or(WXE_DRIVE_C_ROOT)
    };
    scheduler::set_thread_cwd(tid, cwd);
    if result.user_pages > 0 {
        crate::task::scheduler::adjust_thread_user_pages(tid, result.user_pages as i32);
    }

    if scheduler::register_windows_process(tid, windows_parent).is_none() {
        scheduler::kill_thread(tid);
        crate::syscall::windows::cleanup_process(pd_phys.as_u64());
        return Err("Missing Windows process owner");
    }
    if missing.is_none() && !try_store_pending_program(tid, result.entry, result.stack_top, 0) {
        crate::serial_verbose_println!(
            "wxe load_and_run: pending-program table full for '{}' (tid={})",
            path,
            tid
        );
        crate::task::scheduler::kill_thread(tid);
        crate::syscall::windows::cleanup_process(pd_phys.as_u64());
        return Err("Too many pending programs");
    }
    if !args.is_empty() {
        crate::task::scheduler::set_thread_args(tid, args);
    }

    let parent_caps = crate::task::scheduler::current_thread_capabilities();
    let caps = if parent_caps == 0 {
        crate::task::capabilities::CAP_ALL
    } else {
        parent_caps | crate::task::capabilities::CAP_AUTO_GRANTED
    };
    // Another account does not get what the creator may do with the system.
    let caps = if account.is_some() { caps & !crate::task::capabilities::CAP_OF_THE_SYSTEM } else { caps };
    crate::task::scheduler::set_thread_capabilities(tid, caps);
    crate::task::scheduler::set_thread_app_id(tid, &crate::task::app_id::of_loaded(path));
    crate::task::scheduler::set_thread_origin(tid, path.into());

    // As on Windows, a thread that runs as a caller starts programs of its
    // own process.
    let (uid, gid) = account.map_or_else(crate::task::scheduler::current_process_identity, |account| account.ids);
    crate::task::scheduler::set_thread_identity(tid, uid, gid);
    if !windows_parent {
        crate::task::commands::note(tid, path, args);
    } else if let Some(starter) = scheduler::current_starter().filter(|_| account.is_none()) {
        scheduler::set_starter(tid, starter);
    }
    if let Some(limits) = limits {
        crate::task::scheduler::install_limits(tid, limits);
    }
    if account.is_some() {
        // Neither a job of the creator nor whom that one works for
        crate::task::scheduler::install_limits(tid, crate::task::restriction::Limits {
            asker: approved.map_or(0, |approved| approved.asker), ..crate::task::restriction::Limits::NONE
        });
    }
    if approval::too_late(tid) {
        scheduler::kill_thread(tid);
        crate::syscall::windows::cleanup_process(pd_phys.as_u64());
        return Err("wxe: whoever has asked for the program has signed out");
    }
    if !scheduler::job_admits(tid) {
        scheduler::kill_thread(tid);
        crate::syscall::windows::cleanup_process(pd_phys.as_u64());
        return Err(super::JOB_FULL);
    }
    if let Some(parent) = crate::task::scheduler::current_thread_page_directory() {
        crate::memory::vma::reservation::inherit_limit(parent, pd_phys);
    }
    crate::syscall::windows::bind_process_identity(pd_phys.as_u64(), tid, uid, info.console, boost);
    crate::serial_verbose_println!(
        "wxe spawn: '{}' -> T{} ({}, {} pages, preferred={:#x}, entry={:#x})",
        path,
        tid,
        if info.i386 { "pe32" } else { "pe32+" },
        result.user_pages,
        info.image_base,
        result.entry
    );

    // A Windows creator has already passed its block, adapted to the child's
    // architecture. Copying its variables again would undo that.
    if !windows_parent {
        if let Some(creator) = crate::task::scheduler::current_thread_page_directory() {
            crate::task::env::clone_selected(creator.as_u64(), pd_phys.as_u64(), for_windows);
        }
    } else {
        crate::drivers::gpu::wishes::inherit(pd_phys);
    }
    super::apply_spawn_stdio(tid, stdio);
    crate::syscall::windows::console_events::begin(pd_phys.as_u64(), info.console, new_group);
    if let Some((files, _)) = inherited {
        files.install(tid);
    }
    // As on Windows, the request means nothing to a program with windows.
    if let Some(streams) = new_console.filter(|_| info.console) {
        if !crate::syscall::windows::console::set_new_console(pd_phys.as_u64(), tid, streams) {
            scheduler::kill_thread(tid);
            crate::syscall::windows::cleanup_process(pd_phys.as_u64());
            return Err("wxe: console closed before child launch");
        }
    }
    // The child may end at once. Only a handle from before its start is certain.
    if let Some(handle) = handle {
        *handle = crate::syscall::windows::open_child(pd_phys.as_u64(), approved.is_some());
    }

    if let Some(dll) = &missing {
        crate::serial_println!("wxe loader: T{} missing required DLL {:?} (0xc0000135)", tid, dll);
    }
    // A Windows parent owns its error policy. Services and elevated programs
    // do not inherit the native launcher's streams.
    let diagnostic = if windows_parent || account.is_some() { None } else { missing };
    crate::syscall::windows::set_startup(pd_phys.as_u64(), show, diagnostic);
    crate::task::scheduler::start_windows_process(tid, suspended);
    Ok(tid)
}

/// All pages of the program for this process alone, with their contents.
#[cfg(target_arch = "x86_64")]
fn map_own_image(data: &[u8], pd: PhysAddr, info: &PeImageInfo, start: u64, pages: u64) -> Result<u32, &'static str> {
    reserve_image(pd, start, pages)?;
    let flags = PAGE_WRITABLE | PAGE_USER | virtual_mem::page_nx_flag();
    let mapped = virtual_mem::map_pages_range_in_pd(pd, VirtAddr::new(start), pages, flags, true)?;
    let header = data.len().min(info.size_of_headers as usize);
    if header > 0 {
        copy_to_user_pd(pd, info.image_base, &data[..header]);
    }
    for i in 0..info.section_count as usize {
        copy_section_to_user(data, pd, info.image_base, &parse_section(data, info.sections_offset + i * 40)?)?;
    }
    Ok(mapped)
}

#[cfg(target_arch = "x86_64")]
/// `mapped` is the number of pages of a shared image that is there already.
fn load_pe_image_into_pd(
    data: &[u8],
    mapped: Option<u32>,
    pd_phys: PhysAddr,
    info: &PeImageInfo,
    path: &str,
    name: &str,
    line: args::CommandLine<'_>,
    environment: Option<Vec<String>>,
    managed: bool,
    place: crate::syscall::windows::background::Place,
    missing: &mut Option<String>,
) -> Result<super::LoadResult, &'static str> {
    let image_start = align_down(info.image_base, PAGE_SIZE);
    let image_delta = info.image_base - image_start;
    let image_size = image_delta
        .checked_add(info.size_of_image as u64)
        .ok_or("wxe: image size overflow")?;
    let image_pages = align_up(image_size, PAGE_SIZE) / PAGE_SIZE;

    let image_mapped = match mapped {
        Some(pages) => pages,
        None => map_own_image(data, pd_phys, info, image_start, image_pages)?,
    };

    // A kernel for tests always has the highest place: it is the one that can be too high.
    let fixed = cfg!(feature = "display-escape-test");
    let stack_aslr_offset = if fixed { 0 } else { random_page_offset(ASLR_STACK_MAX_PAGES) as u64 * PAGE_SIZE };
    let aslr_stack_top = crate::memory::user_vmap::WINDOWS_STACK_TOP - stack_aslr_offset;
    let stack_bottom = aslr_stack_top - USER_STACK_PAGES * PAGE_SIZE;
    let stack_mapped = virtual_mem::map_pages_range_in_pd(
        pd_phys,
        VirtAddr::new(stack_bottom),
        USER_STACK_PAGES,
        PAGE_WRITABLE | PAGE_USER | virtual_mem::page_nx_flag(),
        true,
    )?;
    protect_stack_guard(pd_phys, stack_bottom)?;

    let tramp_mapped = install_sigreturn_trampoline(pd_phys)?;

    let stub_pages = install_import_stub_page(pd_phys)?;

    let mut imports = WxeLoadContext {
        missing: None,
        local_d3d11: environment.as_ref().is_some_and(|vars| {
            vars.iter().any(|entry| entry.eq_ignore_ascii_case("WXE_D3D11_PROVIDER=application"))
        }),
        app_dir: path
            .rsplit_once('/')
            .map_or(String::new(), |(dir, _)| dir.into()),
        package_dirs: Vec::new(),
        private: Vec::new(),
        init_order: Vec::new(),
        depth: 0,
        modules: Vec::new(),
        user_pages: stub_pages,
    };
    imports.private = assembly::imports(&imports.app_dir, data, &info);
    // Windows maps ntdll even when only GetModuleHandle / GetProcAddress
    // are used to access it. Never take the process runtime from the app.
    if crate::fs::vfs::get_permissions(&wxe_system32_path("ntdll.dll")).is_ok() {
        ensure_wxe_module_loaded(&mut imports, pd_phys, "ntdll.dll")?;
    }
    if info.import_rva != 0 && info.import_size != 0 {
        resolve_imports_for_image(
            pd_phys,
            data,
            info,
            info.image_base,
            Some(&mut imports),
            "main",
        )?;
    }
    let shim = if managed {
        let module = ensure_wxe_module_loaded(&mut imports, pd_phys, managed::SHIM)?;
        Some(resolve_export_by_name(&mut imports, pd_phys, module, managed::ENTRY, 0)?)
    } else {
        None
    };
    *missing = imports.missing.take();
    // The RichEdit class implementation itself lives in the native UI host.
    // A package with a complete library of that name loads its own.
    let (package_dirs, own_rich_edit) = crate::syscall::windows::appv::of_program(&imports.app_dir, path);
    imports.package_dirs = package_dirs;
    if find_loaded_module(&imports, "user32.dll").is_some() && !own_rich_edit {
        let _ = ensure_wxe_module_loaded(&mut imports, pd_phys, "riched20.dll");
    }

    let runtime = install_wxe_process_block(
        pd_phys,
        info,
        &imports,
        path,
        name,
        line,
        environment,
        aslr_stack_top,
        stack_bottom,
        place,
    )?;
    crate::serial_verbose_println!(
        "wxe loader: process block peb={:#x} teb={:#x} cmdA={:#x} cmdW={:#x} envA={:#x} envW={:#x}",
        WXE_PEB_BASE,
        WXE_TEB_BASE,
        runtime.command_line_a,
        runtime.command_line_w,
        runtime.environment_a,
        runtime.environment_w
    );

    let entry = match shim {
        Some(entry) => entry,
        None => info
            .image_base
            .checked_add(info.entry_rva as u64)
            .ok_or("wxe: entry address overflow")?,
    };
    let (entry, tls_pages) = tls::install(pd_phys, data, info, entry, &imports, path)?;
    for module in &imports.modules {
        protect_pe_image(pd_phys, &module.data, &module.info)?;
    }
    protect_mapped_page_range(pd_phys, WXE_IMPORT_STUB_ADDR, 1, PAGE_USER)?;
    protect_pe_image(pd_phys, data, info)?;

    let brk = image_start
        .checked_add(image_pages * PAGE_SIZE)
        .ok_or("wxe: image brk overflow")?
        .max(PROGRAM_LOAD_ADDR);

    // Windows x64 callees expect a 32-byte home area. Entering via iretq is
    // jump-like, so place RSP in a call-compatible state (`RSP % 16 == 8`).
    let stack_top = (aslr_stack_top & !0xF).saturating_sub(8 + 32);

    Ok(super::LoadResult {
        entry,
        brk,
        user_pages: image_mapped + stack_mapped + tramp_mapped + imports.user_pages + runtime.pages + tls_pages,
        stack_top,
    })
}

#[cfg(target_arch = "x86_64")]
fn install_wxe_process_block(
    pd_phys: PhysAddr,
    info: &PeImageInfo,
    imports: &WxeLoadContext,
    path: &str,
    name: &str,
    line: args::CommandLine<'_>,
    environment: Option<Vec<String>>,
    stack_top: u64,
    stack_bottom: u64,
    place: crate::syscall::windows::background::Place,
) -> Result<WxeRuntimePointers, &'static str> {
    let pages = virtual_mem::map_pages_range_in_pd(
        pd_phys,
        VirtAddr::new(WXE_PROCESS_BLOCK_BASE),
        WXE_PROCESS_BLOCK_PAGES,
        PAGE_WRITABLE | PAGE_USER | virtual_mem::page_nx_flag(),
        true,
    )?;

    let mut block = alloc::vec![0u8; WXE_PROCESS_BLOCK_SIZE];
    let image_path = native_to_windows_image_path(path);
    let command_line = line.text(&image_path);
    let arguments = args::Block::new(WXE_ARGUMENTS_BASE, &command_line, &image_path, line.args)
        .ok_or("wxe: command line too long")?;
    let argument_pages = virtual_mem::map_pages_range_in_pd(
        pd_phys,
        VirtAddr::new(WXE_ARGUMENTS_BASE),
        (arguments.bytes.len() as u64).div_ceil(PAGE_SIZE),
        PAGE_WRITABLE | PAGE_USER | virtual_mem::page_nx_flag(),
        true,
    )?;
    copy_to_user_pd(pd_phys, WXE_ARGUMENTS_BASE, &arguments.bytes);

    let env_entries = environment.unwrap_or_else(|| default_environment_entries(false));
    let variables = variables::Block::new(WXE_VARIABLES_BASE, &env_entries, 8)
        .ok_or("wxe: environment too large")?;
    let variable_pages = virtual_mem::map_pages_range_in_pd(
        pd_phys,
        VirtAddr::new(WXE_VARIABLES_BASE),
        (variables.bytes.len() as u64).div_ceil(PAGE_SIZE),
        PAGE_WRITABLE | PAGE_USER | virtual_mem::page_nx_flag(),
        true,
    )?;
    copy_to_user_pd(pd_phys, WXE_VARIABLES_BASE, &variables.bytes);
    put_block_u64(&mut block, WXE_ENVIRONMENT_PTRS, variables.narrow);
    put_block_u64(&mut block, WXE_ENVIRONMENT_PTRS + 8, variables.wide);
    put_block_u64(&mut block, WXE_ENVIRONMENT_PTRS + 16, variables.envp);
    put_block_u64(&mut block, WXE_ENVIRONMENT_PTRS + 24, variables.wenvp);

    // MinGW also imports writable MSVCRT variables directly through the IAT.
    put_block_u64(&mut block, WXE_CRT_DATA, variables.wenvp);
    put_block_u64(&mut block, WXE_CRT_DATA + 8, arguments.line_w);
    put_block_u64(&mut block, WXE_CRT_DATA + 24, variables.envp);
    put_block_u64(&mut block, WXE_CRT_DATA + 32, arguments.line_a);
    put_block_u32(&mut block, WXE_CRT_DATA + 40, 1); // MB_CUR_MAX in the C locale
    // C-locale lconv with '.' decimal separator and empty monetary fields.
    let locale = WXE_CRT_SCRATCH_BASE + 0x680;
    put_block_u8(&mut block, locale + 0x70, b'.');
    put_block_u64(&mut block, locale, locale + 0x70);
    for i in 1..10 {
        put_block_u64(&mut block, locale + i * 8, locale + 0x71);
    }
    put_block_u64(&mut block, locale + 80, 0x7f7f_7f7f_7f7f_7f7f);

    write_teb(&mut block, stack_top, stack_bottom);
    let nt_build = crate::syscall::windows::child_nt_build();
    write_peb(&mut block, info.image_base, nt_build, place.session);
    write_process_parameters(&mut block, arguments.line_w, 2 * command_line.encode_utf16().count(), &image_path, variables.wide)?;

    put_block_u64(&mut block, WXE_CMDLINE_PTRS, arguments.line_a);
    put_block_u64(&mut block, WXE_CMDLINE_PTRS + 8, arguments.line_w);
    put_block_u32(&mut block, WXE_ARGC_ADDR, arguments.count);
    put_block_u64(&mut block, WXE_ARGV_PTR_ADDR, arguments.argv);
    put_block_u64(&mut block, WXE_WARGV_PTR_ADDR, arguments.wargv);

    copy_to_user_pd(pd_phys, WXE_PROCESS_BLOCK_BASE, &block);

    let mut modules = Vec::new();
    modules.push(crate::syscall::windows::WxeProcessModuleInit {
        name: String::from(name),
        base: info.image_base,
        size: info.size_of_image,
    });
    modules.push(crate::syscall::windows::WxeProcessModuleInit {
        name: windows_basename(&image_path),
        base: info.image_base,
        size: info.size_of_image,
    });
    for module in &imports.modules {
        modules.push(crate::syscall::windows::WxeProcessModuleInit {
            name: native_to_windows_image_path(&module.path),
            base: module.info.image_base,
            size: module.info.size_of_image,
        });
    }

    crate::syscall::windows::register_process(crate::syscall::windows::WxeProcessInit {
        place,
        nt_build,
        language: crate::syscall::windows::child_language(),
        local_d3d11: imports.local_d3d11,
        assemblies: imports.private.clone(),
        pe32_imports: None,
        pd: pd_phys.as_u64(),
        peb_base: WXE_PEB_BASE,
        teb_base: WXE_TEB_BASE,
        main_stack: (stack_bottom, stack_top),
        main_image_base: info.image_base,
        command_line_a: arguments.line_a,
        command_line_w: arguments.line_w,
        environment_a: variables.narrow,
        environment_w: variables.wide,
        image_path: image_path.clone(),
        app_dir: imports.app_dir.clone(),
        package_dirs: Some(imports.package_dirs.clone()),
        modules,
    });

    // Seed the per-process environment store from the same block so
    // GetEnvironmentVariableW/SetEnvironmentVariableW have something to read.
    let pd_u64 = pd_phys.as_u64();
    for entry in &env_entries {
        if let Some((key, value)) = entry.split_once('=') {
            crate::task::env::set(pd_u64, &key.to_ascii_uppercase(), value);
        }
    }

    Ok(WxeRuntimePointers {
        pages: pages + argument_pages + variable_pages,
        command_line_a: arguments.line_a,
        command_line_w: arguments.line_w,
        environment_a: variables.narrow,
        environment_w: variables.wide,
    })
}

fn write_teb(block: &mut [u8], stack_top: u64, stack_bottom: u64) {
    // NT_TIB.StackBase / StackLimit must describe the *actual* (ASLR-adjusted)
    // user stack, otherwise stack-walking / SEH / __chkstk see a range that
    // doesn't contain RSP.
    put_block_u64(block, WXE_TEB_BASE + 0x08, stack_top); // StackBase
    let limit = crate::syscall::windows::faults::initial_guard(stack_bottom) + PAGE_SIZE;
    put_block_u64(block, WXE_TEB_BASE + 0x10, limit); // StackLimit
    put_block_u64(block, WXE_TEB_BASE + 0x1478, stack_bottom); // DeallocationStack
    put_block_u64(block, WXE_TEB_BASE + 0x30, WXE_TEB_BASE); // NtTib.Self
    put_block_u64(block, WXE_TEB_BASE + 0x60, WXE_PEB_BASE); // ProcessEnvironmentBlock
}

fn write_peb(block: &mut [u8], image_base: u64, nt_build: u32, session: u32) {
    put_block_u8(block, WXE_PEB_BASE + 0x02, 0);
    put_block_u64(block, WXE_PEB_BASE + 0x10, image_base);
    put_block_u64(block, WXE_PEB_BASE + 0x20, WXE_PROCESS_PARAMS_BASE);
    put_block_u32(block, WXE_PEB_BASE + 0x118, 10);
    put_block_u32(block, WXE_PEB_BASE + 0x11C, 0);
    put_block_u32(block, WXE_PEB_BASE + 0x120, nt_build);
    put_block_u32(block, WXE_PEB_BASE + 0x2c0, session);
}

fn write_process_parameters(
    block: &mut [u8],
    command_line_w: u64,
    command_line_w_len: usize,
    image_path: &str,
    environment: u64,
) -> Result<(), &'static str> {
    let image_path_addr = WXE_CMDLINE_W_ADDR + 0x0800;
    let image_path_w_len = write_utf16_z(block, image_path_addr, image_path, 0x0400)?;

    put_block_u32(block, WXE_PROCESS_PARAMS_BASE, 0x0900);
    put_block_u32(block, WXE_PROCESS_PARAMS_BASE + 0x04, 0x0900);
    put_block_u32(block, WXE_PROCESS_PARAMS_BASE + 0x08, 1);
    put_unicode_string(
        block,
        WXE_PROCESS_PARAMS_BASE + 0x60,
        image_path_addr,
        image_path_w_len,
    );
    put_unicode_string(
        block,
        WXE_PROCESS_PARAMS_BASE + 0x70,
        command_line_w,
        command_line_w_len,
    );
    put_block_u64(block, WXE_PROCESS_PARAMS_BASE + 0x80, environment);
    Ok(())
}

fn put_unicode_string(block: &mut [u8], addr: u64, buffer: u64, byte_len: usize) {
    let len = byte_len.min(u16::MAX as usize) as u16;
    let max_len = len.saturating_add(2);
    put_block_u16(block, addr, len);
    put_block_u16(block, addr + 2, max_len);
    put_block_u64(block, addr + 8, buffer);
}

fn write_ascii_z(
    block: &mut [u8],
    addr: u64,
    value: &str,
    max_bytes: usize,
) -> Result<usize, &'static str> {
    let off = block_offset(addr).ok_or("wxe: process block address OOB")?;
    if max_bytes == 0 || off >= block.len() {
        return Err("wxe: process block string OOB");
    }
    let len = value.len().min(max_bytes - 1);
    if off + len + 1 > block.len() {
        return Err("wxe: process block string overflow");
    }
    block[off..off + len].copy_from_slice(&value.as_bytes()[..len]);
    block[off + len] = 0;
    Ok(len)
}

fn write_utf16_z(
    block: &mut [u8],
    addr: u64,
    value: &str,
    max_bytes: usize,
) -> Result<usize, &'static str> {
    let off = block_offset(addr).ok_or("wxe: process block address OOB")?;
    let max_units = max_bytes / 2;
    if max_units == 0 || off >= block.len() {
        return Err("wxe: process block UTF-16 string OOB");
    }
    let mut units = 0usize;
    for ch in value.encode_utf16().take(max_units - 1) {
        let pos = off + units * 2;
        if pos + 2 > block.len() {
            return Err("wxe: process block UTF-16 string overflow");
        }
        block[pos..pos + 2].copy_from_slice(&ch.to_le_bytes());
        units += 1;
    }
    let nul = off + units * 2;
    if nul + 2 > block.len() {
        return Err("wxe: process block UTF-16 string overflow");
    }
    block[nul] = 0;
    block[nul + 1] = 0;
    Ok(units * 2)
}

/// Variables of anyOS that a first Windows process takes over: the language
/// and the switches of WXE. PATH, HOME or GIT describe native programs and
/// would replace or accompany the variables of Windows. `wxe run --env` and
/// the registry have their own way, see `default_environment_entries`.
fn for_windows(name: &str) -> bool {
    name == "LANG" || name == libgpu_abi::adapter::PROGRAM_KEY || (name.starts_with("WXE_") && !name.starts_with("WXE_ENV_"))
}

fn default_environment_entries(wow64: bool) -> Vec<String> {
    let mut entries = profile_environment(wow64, Some(&own_profile()));
    // `wxe run --env NAME=VALUE` stores WXE_ENV_NAME in the native launcher.
    // Only a first Windows process takes these. Its children inherit.
    let mut own = alloc::vec![0u8; 8192];
    let len = crate::task::scheduler::current_thread_page_directory()
        .map_or(0, |pd| crate::task::env::list(pd.as_u64(), &mut own).min(own.len()));
    for entry in own[..len].split(|&b| b == 0).filter_map(|e| core::str::from_utf8(e).ok()) {
        let Some((name, value)) = entry.strip_prefix("WXE_ENV_").and_then(|e| e.split_once('=')) else {
            continue;
        };
        entries.retain(|e| !e.split_once('=').is_some_and(|(n, _)| n.eq_ignore_ascii_case(name)));
        entries.push(alloc::format!("{name}={value}"));
    }
    entries
}

/// The unqualified program directories and the processor names describe the
/// process itself. A child of the other architecture gets its own values
/// from the qualified names, for an inherited and an explicit block alike.
fn wow64_environment(mut vars: Vec<String>, wow64: bool) -> Vec<String> {
    fn name(entry: &str) -> &str {
        entry.split_once('=').map_or(entry, |(name, _)| name)
    }
    let marked = vars.iter().any(|v| name(v).eq_ignore_ascii_case("PROCESSOR_ARCHITEW6432"));
    // A block without the processor names was built by the caller. It keeps
    // its contents, as does one that already fits the child.
    let Some(at) = vars.iter().position(|v| name(v).eq_ignore_ascii_case("PROCESSOR_ARCHITECTURE")) else {
        return vars;
    };
    if marked == wow64 {
        return vars;
    }
    let sources = if wow64 {
        [("ProgramFiles", "ProgramFiles(x86)"), ("CommonProgramFiles", "CommonProgramFiles(x86)")]
    } else {
        [("ProgramFiles", "ProgramW6432"), ("CommonProgramFiles", "CommonProgramW6432")]
    };
    for (target, source) in sources {
        let value = vars.iter().find(|v| name(v).eq_ignore_ascii_case(source))
            .and_then(|v| v.split_once('=')).map(|(_, value)| alloc::format!("{target}={value}"));
        let slot = vars.iter_mut().find(|v| name(v).eq_ignore_ascii_case(target));
        if let (Some(value), Some(slot)) = (value, slot) {
            *slot = value;
        }
    }
    if wow64 {
        vars[at] = String::from("PROCESSOR_ARCHITECTURE=x86");
        vars.insert(at + 1, String::from("PROCESSOR_ARCHITEW6432=AMD64"));
    } else {
        vars[at] = String::from("PROCESSOR_ARCHITECTURE=AMD64");
        vars.retain(|v| !name(v).eq_ignore_ascii_case("PROCESSOR_ARCHITEW6432"));
    }
    vars
}

/// The environment of a service: that of the machine. Of its starter it takes only
/// the language and the settings of WXE, for example the version of Windows.
#[cfg(target_arch = "x86_64")]
pub(crate) fn service_environment(starter: Vec<String>) -> Vec<String> {
    let mut entries = profile_environment(false, Some(SERVICE_PROFILE));
    entries.extend(starter.into_iter().filter(|e| e.split_once('=').is_some_and(|(name, _)| for_windows(name))));
    entries
}

const SERVICE_PROFILE: &str = "C:\\Users\\Default";

/// The profile of the account that the current thread runs as.
pub(crate) fn own_profile() -> String {
    crate::syscall::windows::places::profile(crate::task::scheduler::current_thread_uid())
}

/// Machine defaults, optionally including a local profile.
/// Never include private overrides from the caller's process environment.
pub(crate) fn profile_environment(wow64: bool, profile: Option<&str>) -> Vec<String> {
    let mut entries = Vec::new();
    entries.push(String::from("OS=Windows_NT"));
    entries.push(String::from("COMSPEC=C:\\Windows\\System32\\cmd.exe"));
    entries.push(String::from("SystemDrive=C:"));
    entries.push(String::from("SystemRoot=C:\\Windows"));
    entries.push(String::from("WINDIR=C:\\Windows"));
    if let Some(profile) = profile {
        entries.push(alloc::format!("USERPROFILE={profile}"));
        entries.push(alloc::format!("APPDATA={profile}\\AppData\\Roaming"));
        entries.push(alloc::format!("LOCALAPPDATA={profile}\\AppData\\Local"));
    }
    entries.push(String::from("PROGRAMDATA=C:\\ProgramData"));
    // Both architectures see the explicit 32-bit and 64-bit directories.
    // The unqualified names refer to the current process architecture.
    entries.push(String::from("ProgramW6432=C:\\Program Files"));
    entries.push(String::from("CommonProgramW6432=C:\\Program Files\\Common Files"));
    entries.push(String::from("ProgramFiles(x86)=C:\\Program Files (x86)"));
    entries.push(String::from("CommonProgramFiles(x86)=C:\\Program Files (x86)\\Common Files"));
    if wow64 {
        entries.push(String::from("ProgramFiles=C:\\Program Files (x86)"));
        entries.push(String::from("CommonProgramFiles=C:\\Program Files (x86)\\Common Files"));
        entries.push(String::from("PROCESSOR_ARCHITECTURE=x86"));
        entries.push(String::from("PROCESSOR_ARCHITEW6432=AMD64"));
    } else {
        entries.push(String::from("ProgramFiles=C:\\Program Files"));
        entries.push(String::from("CommonProgramFiles=C:\\Program Files\\Common Files"));
        entries.push(String::from("PROCESSOR_ARCHITECTURE=AMD64"));
    }
    #[cfg(target_arch = "x86_64")]
    {
        // Report the native CPU even to WoW64. PROCESSOR_ARCHITECTURE
        // above describes the process, while this identifies the machine.
        let signature = unsafe { core::arch::x86_64::__cpuid(1) }.eax;
        let base = (signature >> 8) & 15;
        let family = base + if base == 15 { (signature >> 20) & 255 } else { 0 };
        let mut model = (signature >> 4) & 15;
        if matches!(base, 6 | 15) {
            model |= (signature >> 12) & 0xf0;
        }
        let stepping = signature & 15;
        let vendor = core::str::from_utf8(crate::arch::x86::cpuid::vendor())
            .unwrap_or("Unknown").trim_end_matches('\0');
        entries.push(alloc::format!(
            "PROCESSOR_IDENTIFIER=AMD64 Family {family} Model {model} Stepping {stepping}, {vendor}"
        ));
        entries.push(alloc::format!("PROCESSOR_LEVEL={family}"));
        entries.push(alloc::format!("PROCESSOR_REVISION={model:02x}{stepping:02x}"));
        let count = crate::arch::hal::cpu_count().clamp(1, 64);
        entries.push(alloc::format!("NUMBER_OF_PROCESSORS={count}"));
    }
    temp::defaults(&mut entries, profile);
    entries.push(String::from("PATHEXT=.COM;.EXE;.BAT;.CMD;.VBS;.VBE;.JS;.JSE;.WSF;.WSH;.MSC"));
    entries.push(String::from(
        "PATH=C:\\Windows\\System32;C:\\Windows;C:\\Program Files\\Sysinternals;C:\\Program Files\\Microsoft\\Edit",
    ));
    entries
}

use crate::syscall::windows::native_to_dos_path as native_to_windows_image_path;

fn windows_basename(path: &str) -> String {
    path.rsplit(|c| c == '\\' || c == '/')
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or(path)
        .to_string()
}

fn block_offset(addr: u64) -> Option<usize> {
    if addr < WXE_PROCESS_BLOCK_BASE {
        return None;
    }
    let off = (addr - WXE_PROCESS_BLOCK_BASE) as usize;
    if off < WXE_PROCESS_BLOCK_SIZE {
        Some(off)
    } else {
        None
    }
}

fn put_block_u8(block: &mut [u8], addr: u64, value: u8) {
    if let Some(off) = block_offset(addr) {
        block[off] = value;
    }
}

fn put_block_u16(block: &mut [u8], addr: u64, value: u16) {
    if let Some(off) = block_offset(addr) {
        block[off..off + 2].copy_from_slice(&value.to_le_bytes());
    }
}

fn put_block_u32(block: &mut [u8], addr: u64, value: u32) {
    if let Some(off) = block_offset(addr) {
        block[off..off + 4].copy_from_slice(&value.to_le_bytes());
    }
}

fn put_block_u64(block: &mut [u8], addr: u64, value: u64) {
    if let Some(off) = block_offset(addr) {
        block[off..off + 8].copy_from_slice(&value.to_le_bytes());
    }
}

#[cfg(target_arch = "x86_64")]
fn install_import_stub_page(pd_phys: PhysAddr) -> Result<u32, &'static str> {
    let pages = virtual_mem::map_pages_range_in_pd(
        pd_phys,
        VirtAddr::new(WXE_IMPORT_STUB_ADDR),
        1,
        PAGE_WRITABLE | PAGE_USER | virtual_mem::page_nx_flag(),
        true,
    )?;
    copy_to_user_pd(pd_phys, WXE_IMPORT_STUB_ADDR, &IMPORT_STUBS);
    Ok(pages)
}

// The page is immutable before any DLL runs. Each importer can reuse its
// slots, including late loads, by correlating the caller RIP with the image.
// Slot zero remains the fallback for absent DLLs and overflow.
const IMPORT_STUB_SIZE: usize = 17;
const IMPORT_STUB_COUNT: usize = PAGE_SIZE as usize / IMPORT_STUB_SIZE;

#[cfg(target_arch = "x86_64")]
static IMPORT_STUBS: [u8; IMPORT_STUB_SIZE * IMPORT_STUB_COUNT] = {
    let code: [u8; IMPORT_STUB_SIZE] = [
        0x4C, 0x8B, 0x14, 0x24, // mov r10, [rsp] (return address)
        0xBA, 0, 0, 0, 0, // mov edx, slot
        0xB8, 0xFF, 0x02, 0, 0, // mov eax, WXE_PRIV_UNRESOLVED_STUB
        0x0F, 0x05, // syscall returns zero
        0xC3, // ret
    ];
    let mut page = [0; IMPORT_STUB_SIZE * IMPORT_STUB_COUNT];
    let mut i = 0;
    while i < page.len() {
        page[i] = if i % IMPORT_STUB_SIZE == 5 {
            (i / IMPORT_STUB_SIZE) as u8
        } else {
            code[i % IMPORT_STUB_SIZE]
        };
        i += 1;
    }
    page
};

#[cfg(target_arch = "x86_64")]
fn reserve_image(pd: PhysAddr, start: u64, pages: u64) -> Result<(), &'static str> {
    use crate::memory::{user_vmap, vma};
    // The PE loader installs pages directly. Reserve any part of the image
    // that intersects an mmap arena before a heap or stack can use it.
    let end = start + pages * PAGE_SIZE;
    for (lo, hi) in [
        vma::low_window(pd),
        (user_vmap::MMAP64_BASE, vma::MMAP64_LIMIT),
    ] {
        let (a, b) = (start.max(lo), end.min(hi));
        if a < b && !vma::alloc_fixed_region64(pd, a, b - a) {
            return Err("wxe: PE image collides with reserved memory");
        }
    }
    Ok(())
}

#[cfg(target_arch = "x86_64")]
fn relocate_pe64(
    data: &mut [u8],
    info: &PeImageInfo,
    dir: usize,
    target: u64,
) -> Result<(), &'static str> {
    let header_end = (info.size_of_headers as usize)
        .max(info.sections_offset + info.section_count as usize * 40);
    reloc::apply(
        data,
        dir..dir + info.reloc_size as usize,
        target.wrapping_sub(info.image_base),
        info.size_of_image,
        |bytes, rva, len| {
            rva_to_file_offset(bytes, info, rva, len).filter(|&off| off >= header_end)
        },
    )
}

#[cfg(target_arch = "x86_64")]
fn map_pe_module_into_pd(
    data: &mut [u8],
    pd_phys: PhysAddr,
    info: &mut PeImageInfo,
) -> Result<u32, &'static str> {
    use crate::memory::vma;
    let mut image_start = align_down(info.image_base, PAGE_SIZE);
    let mut size = align_up(info.image_base - image_start + info.size_of_image as u64, PAGE_SIZE);
    let occupied = |start, size| virtual_mem::any_mapped_in_pd(pd_phys, start, size / PAGE_SIZE);
    // Two MSVC-built DLLs commonly have the same default ImageBase.
    // Check both committed pages and reserved, uncommitted ranges. Below the
    // load floor every library moves.
    if !info.i386 && image_start < PROGRAM_LOAD_ADDR || occupied(image_start, size) || reserve_image(pd_phys, image_start, size / PAGE_SIZE).is_err() {
        if info.i386 {
            return Err("wxe: PE32 address range occupied");
        }
        if !info.position_independent && (info.reloc_rva == 0 || info.reloc_size == 0) {
            return Err("wxe: fixed DLL base is occupied");
        }
        let dir = rva_to_file_offset(data, info, info.reloc_rva, info.reloc_size as usize)
            .ok_or("wxe: invalid base relocation directory")?;
        const GRANULARITY: u64 = 65536;
        size = align_up(info.size_of_image as u64, PAGE_SIZE);
        let full = size + GRANULARITY - PAGE_SIZE;
        let region = vma::alloc_region64(pd_phys, full).ok_or("wxe: no space for DLL")?;
        image_start = align_up(region, GRANULARITY);
        if occupied(image_start, size) {
            vma::free_region64(pd_phys, region, full);
            return Err("wxe: DLL mapping overlaps committed memory");
        }
        let result = if info.position_independent { Ok(()) } else {
            relocate_pe64(data, info, dir, image_start)
        };
        if let Err(error) = result {
            vma::free_region64(pd_phys, region, full);
            return Err(error);
        }
        vma::free_region64(pd_phys, region, image_start - region);
        vma::free_region64(pd_phys, image_start + size, region + full - image_start - size);
        info.image_base = image_start;
    }
    map_reserved_pe(data, pd_phys, info, image_start, size)
}

#[cfg(target_arch = "x86_64")]
fn map_reserved_pe(
    data: &[u8], pd_phys: PhysAddr, info: &PeImageInfo, image_start: u64, size: u64,
) -> Result<u32, &'static str> {
    let image_pages = size / PAGE_SIZE;
    let mapped = virtual_mem::map_pages_range_in_pd(
        pd_phys,
        VirtAddr::new(image_start),
        image_pages,
        PAGE_WRITABLE | PAGE_USER | virtual_mem::page_nx_flag(),
        true,
    ).map_err(|err| {
        crate::memory::vma::free_region64(pd_phys, image_start, image_pages * PAGE_SIZE);
        err
    })?;

    let header_len = core::cmp::min(info.size_of_headers as usize, data.len());
    if header_len > 0 {
        copy_to_user_pd(pd_phys, info.image_base, &data[..header_len]);
    }

    for idx in 0..info.section_count as usize {
        let section = parse_section(data, info.sections_offset + idx * 40)?;
        copy_section_to_user(data, pd_phys, info.image_base, &section)?;
    }

    Ok(mapped)
}

/// Discover one dependency at a time before reserving the importer's
/// mapping or TLS slot. The caller walks the dependency graph iteratively.
#[cfg(target_arch = "x86_64")]
fn plugin_dependency(pd: PhysAddr, data: &[u8], info: &PeImageInfo) -> Result<Option<String>, &'static str> {
    if info.import_rva == 0 && info.import_size == 0 {
        return Ok(None);
    }
    for i in 0..MAX_IMPORT_DESCRIPTORS {
        let delta = (i * 20) as u32;
        if delta + 20 > info.import_size {
            break;
        }
        let rva = info.import_rva.checked_add(delta).ok_or("wxe: invalid import RVA")?;
        let off = rva_to_file_offset(data, info, rva, 20).ok_or("wxe: import descriptor OOB")?;
        let name = read_u32(data, off + 12)?;
        let thunk = read_u32(data, off + 16)?;
        if name == 0 && thunk == 0 && read_u32(data, off)? == 0 {
            return Ok(None);
        }
        if name == 0 || thunk == 0 {
            return Err("wxe: malformed import descriptor");
        }
        let raw = read_cstr_rva(data, info, name, 260)?;
        if raw.is_empty() || raw.contains(['/', '\\', ':']) || raw == "." || raw == ".." {
            return Err("wxe: invalid dependency basename");
        }
        if crate::syscall::windows::lookup_current_module_base(&raw).is_none()
            && load_system_leaf(pd, &raw).is_none()
        {
            let name = normalize_dll_name(&raw);
            return Ok(Some(contract_host(&name).map(String::from).unwrap_or(name)));
        }
    }
    Err("wxe: unterminated plugin imports")
}

/// Take back a library that was mapped into the current process, but whose
/// pages do not count for it yet.
#[cfg(target_arch = "x86_64")]
fn remove_image(pd: PhysAddr, info: &PeImageInfo) {
    let (base, bytes) = (info.image_base, align_up(info.size_of_image as u64, PAGE_SIZE));
    crate::syscall::handlers::discard_process_pages(base, base + bytes);
    crate::memory::vma::free_region64(pd, base, bytes);
}

/// LoadLibrary on a program: the image is there for its resources, metadata
/// and exports. As on Windows its imports, TLS and entry point are not used.
#[cfg(target_arch = "x86_64")]
fn load_program_image(
    pd: PhysAddr,
    path: &str,
    mut data: image::DllImage,
    mut info: PeImageInfo,
) -> Result<(crate::syscall::windows::WxeProcessModuleInit, u64), &'static str> {
    if managed::needs_shim(&data, &info) {
        return managed::place(pd, path, &data, info);
    }
    let pages = image::map64(&mut data, path, pd, &mut info)?;
    let base = info.image_base;
    if let Err(error) = protect_pe_image(pd, &data, &info) {
        remove_image(pd, &info);
        return Err(error);
    }
    crate::task::scheduler::adjust_current_user_pages(pages as i32);
    let module = crate::syscall::windows::WxeProcessModuleInit {
        name: native_to_windows_image_path(path),
        base,
        size: info.size_of_image,
    };
    Ok((module, 0))
}

/// Map one additional DLL in the caller's address space. All callbacks
/// run after SYSCALL returns to the generated LoadLibrary wrapper.
#[cfg(target_arch = "x86_64")]
pub(crate) fn load_plugin(
    path: &str,
    index: usize,
    missing: &mut Option<String>,
) -> Result<(crate::syscall::windows::WxeProcessModuleInit, u64), &'static str> {
    let pd = crate::task::scheduler::current_thread_page_directory().ok_or("wxe: no process")?;
    let (uid, gid, mode) =
        crate::fs::vfs::get_permissions(path).map_err(|_| "wxe: plugin missing")?;
    if !crate::fs::permissions::check_permission(uid, gid, mode, crate::fs::permissions::PERM_READ)
    {
        return Err("wxe: plugin permission denied");
    }
    let (mut data, mut info) = image::dll64(path)?;
    if info.i386 {
        if resources::only(&data, &info) {
            return managed::place(pd, path, &data, info);
        }
        return managed::load(pd, path, &data, info);
    }
    if info.image_base % PAGE_SIZE != 0 {
        return Err("wxe: invalid plugin image");
    }
    if !info.is_dll {
        return load_program_image(pd, path, data, info);
    }
    if let Some(dependency) = plugin_dependency(pd, &data, &info)? {
        *missing = Some(dependency);
        return Err("wxe: dependency requires a separate load");
    }
    let pages = image::map64(&mut data, path, pd, &mut info)?;
    let base = info.image_base;
    let result = (|| {
        resolve_imports_for_image(pd, &data, &info, base, None, path)?;
        protect_pe_image(pd, &data, &info)?;
        tls::plugin(pd, &data, &info, index)
    })();
    let (entry, extra) = result.map_err(|err| {
        remove_image(pd, &info);
        err
    })?;
    crate::task::scheduler::adjust_current_user_pages((pages + extra) as i32);
    let module = crate::syscall::windows::WxeProcessModuleInit {
        name: native_to_windows_image_path(path),
        base,
        size: info.size_of_image,
    };
    Ok((module, entry))
}

#[cfg(target_arch = "x86_64")]
fn protect_pe_image(
    pd_phys: PhysAddr,
    data: &[u8],
    info: &PeImageInfo,
) -> Result<(), &'static str> {
    let image_start = align_down(info.image_base, PAGE_SIZE);
    let image_delta = info.image_base - image_start;
    let image_size = image_delta
        .checked_add(info.size_of_image as u64)
        .ok_or("wxe: image protect size overflow")?;

    // What is not loaded gets its protection with its pages.
    for (start, end) in info.gaps.between(0, align_up(image_size, PAGE_SIZE) as u32) {
        protect_mapped_page_range(
            pd_phys,
            image_start + start as u64,
            (end - start) as u64 / PAGE_SIZE,
            PAGE_USER | virtual_mem::page_nx_flag(),
        )?;
    }
    for idx in 0..info.section_count as usize {
        let section = parse_section(data, info.sections_offset + idx * 40)?;
        protect_section(pd_phys, info.image_base, &section, &info.gaps)?;
    }
    Ok(())
}

/// The library behind an API set contract that has no file in System32, or
/// one that the caller may not read. Windows resolves a contract without any
/// file, so a restricted token does not matter.
#[cfg(target_arch = "x86_64")]
pub(crate) fn contract_host(name: &str) -> Option<&'static str> {
    use crate::fs::{permissions, vfs};
    let host = api_set::host(name)?;
    let path = wxe_system32_path(name);
    let hidden = match vfs::stat(&path) {
        Err(vfs::FsError::NotFound) => true,
        Err(_) => false,
        Ok(_) => vfs::get_permissions(&path)
            .is_ok_and(|(uid, gid, mode)| !permissions::check_permission(uid, gid, mode, permissions::PERM_READ)),
    };
    hidden.then_some(host)
}

/// The library behind any contract. A contract file only forwards the names
/// it knows; the others come from here.
#[cfg(target_arch = "x86_64")]
pub(crate) fn contract_library(name: &str) -> Option<&'static str> {
    api_set::host(name)
}

/// What a library of Windows itself needs and thus brings into each process.
/// The generated libraries import nothing, but programs look for these with
/// GetModuleHandle and do not load them.
#[cfg(target_arch = "x86_64")]
fn brought_by(name: &str) -> Option<&'static str> {
    matches!(name, "advapi32.dll" | "ole32.dll" | "combase.dll" | "oleaut32.dll" | "ws2_32.dll").then_some("rpcrt4.dll")
}

/// Resolve an import of a dynamically loaded plugin from the generated
/// System32 libraries. Stateful dependencies require the normal attach path.
#[cfg(target_arch = "x86_64")]
fn load_system_leaf(pd: PhysAddr, dll: &str) -> Option<u64> {
    let name = normalize_dll_name(dll);
    if name.is_empty() || !name.bytes().all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c)) {
        return None;
    }
    // A selected local provider may have imports and a DLL initializer.
    // Let LoadLibrary resolve it as a full dependency rather than a leaf.
    if brought_along(&name) || crate::syscall::windows::application_d3d11(pd.as_u64(), &name) {
        return None;
    }
    if let Some(host) = contract_host(&name) {
        // Hosts are never contracts themselves, so this ends after one step.
        return crate::syscall::windows::lookup_current_module_base(host)
            .or_else(|| load_system_leaf(pd, host));
    }
    let path = wxe_system32_path(&name);
    let (uid, gid, mode) = crate::fs::vfs::get_permissions(&path).ok()?;
    if !crate::fs::permissions::check_permission(uid, gid, mode, crate::fs::permissions::PERM_READ) {
        return None;
    }
    let (mut data, mut info) = image::dll64(&path).ok()?;
    if info.i386 || !info.is_dll || info.entry_rva != 0 || info.tls_rva != 0 || info.tls_size != 0
        || info.import_rva != 0 || info.import_size != 0 || info.image_base % PAGE_SIZE != 0
    {
        return None;
    }
    let pages = image::map64(&mut data, &path, pd, &mut info).ok()?;
    let base = info.image_base;
    let module = crate::syscall::windows::WxeProcessModuleInit {
        name: native_to_windows_image_path(&path),
        base,
        size: info.size_of_image,
    };
    if protect_pe_image(pd, &data, &info).is_err()
        || crate::syscall::windows::register_leaf_module(module).is_none()
    {
        remove_image(pd, &info);
        return crate::syscall::windows::lookup_current_module_base(&name);
    }
    crate::task::scheduler::adjust_current_user_pages(pages as i32);
    if let Some(other) = brought_by(&name) {
        if crate::syscall::windows::lookup_current_module_base(other).is_none() {
            let _ = load_system_leaf(pd, other);
        }
    }
    Some(base)
}

#[cfg(target_arch = "x86_64")]
enum ImportSource<'a> {
    Startup(&'a mut WxeLoadContext, usize),
    Resident(u64),
}

#[cfg(target_arch = "x86_64")]
fn resolve_imports_for_image(
    pd_phys: PhysAddr,
    data: &[u8],
    info: &PeImageInfo,
    image_base: u64,
    mut ctx: Option<&mut WxeLoadContext>,
    image_name: &str,
) -> Result<(), &'static str> {
    if info.import_rva == 0 || info.import_size == 0 {
        return Ok(());
    }

    let mut next_slot = 1;
    for desc_idx in 0..MAX_IMPORT_DESCRIPTORS {
        let desc_rva = info
            .import_rva
            .checked_add((desc_idx * 20) as u32)
            .ok_or("wxe: import descriptor RVA overflow")?;
        if (desc_rva - info.import_rva) >= info.import_size {
            return Err("wxe: import descriptor table is not terminated");
        }
        let desc_off =
            rva_to_file_offset(data, info, desc_rva, 20).ok_or("wxe: import descriptor OOB")?;
        let original_first_thunk = read_u32(data, desc_off)?;
        let name_rva = read_u32(data, desc_off + 12)?;
        let first_thunk = read_u32(data, desc_off + 16)?;

        if original_first_thunk == 0 && name_rva == 0 && first_thunk == 0 {
            return Ok(());
        }
        if name_rva == 0 || first_thunk == 0 {
            return Err("wxe: malformed import descriptor");
        }

        let dll_name = read_cstr_rva(data, info, name_rva, 260)?;
        // Keep the existing fallback for missing APIs. A malformed image
        // or failed mapping must abort the load, including its importers.
        let source = if let Some(loader) = ctx.as_deref_mut() {
            match ensure_wxe_module_loaded(loader, pd_phys, &dll_name) {
                Ok(idx) => Some(ImportSource::Startup(loader, idx)),
                Err("wxe: imported DLL missing") if !startup::system(&normalize_dll_name(&dll_name)) => {
                    loader.missing.get_or_insert(dll_name.clone());
                    None
                }
                Err("wxe: imported DLL missing") => {
                    crate::serial_verbose_println!(
                        "wxe loader: '{}' import DLL '{}' unavailable, stubbing its imports",
                        image_name,
                        dll_name
                    );
                    None
                }
                Err(err) => return Err(err),
            }
        } else {
            // A plugin can import the executable and all DLLs already in
            // this process. Do not retain their original file buffers.
            let base = crate::syscall::windows::lookup_current_module_base(&dll_name)
                .or_else(|| load_system_leaf(pd_phys, &dll_name))
                .ok_or_else(|| {
                    crate::serial_verbose_println!("wxe loader: missing plugin dependency {}", dll_name);
                    "wxe: plugin dependency is not loaded"
                })?;
            Some(ImportSource::Resident(base))
        };
        // The generic fallback returns zero, which would mean success for
        // NCrypt SECURITY_STATUS results. Never publish such an import.
        let key_storage = normalize_dll_name(&dll_name) == "ncrypt.dll";
        let mut missing_key_api = key_storage && source.is_none();
        let library = contract_library(&normalize_dll_name(&dll_name));
        let mut source = source;
        let lookup_rva = if original_first_thunk != 0 {
            original_first_thunk
        } else {
            first_thunk
        };

        // An entry left as it is in the file would be called as an address.
        let mut complete = false;
        for thunk_idx in 0..MAX_IMPORTS_PER_DLL {
            let thunk_rva = lookup_rva
                .checked_add((thunk_idx * 8) as u32)
                .ok_or("wxe: import thunk RVA overflow")?;
            let thunk_off =
                rva_to_file_offset(data, info, thunk_rva, 8).ok_or("wxe: import thunk OOB")?;
            let thunk = read_u64(data, thunk_off)?;
            if thunk == 0 {
                complete = true;
                break;
            }

            let target = if let Some(source) = source.as_mut() {
                let (symbol, addr) = if thunk & IMAGE_ORDINAL_FLAG64 != 0 {
                    let ordinal = thunk as u16;
                    let addr = match source {
                        ImportSource::Startup(loader, idx) => {
                            resolve_export_by_ordinal(loader, pd_phys, *idx, ordinal, 0).ok()
                        }
                        ImportSource::Resident(base) => {
                            crate::syscall::windows::resolve_user_export_by_ordinal(
                                *base, ordinal, 0,
                            )
                        }
                    };
                    (alloc::format!("#{}", ordinal), addr)
                } else {
                    let name_rva = u32::try_from(thunk)
                        .ok()
                        .and_then(|v| v.checked_add(2))
                        .ok_or("wxe: import name RVA overflow")?;
                    let symbol = read_cstr_rva(data, info, name_rva, MAX_SYMBOL_BYTES)?;
                    let addr = match source {
                        ImportSource::Startup(loader, idx) => {
                            resolve_export_by_name(loader, pd_phys, *idx, &symbol, 0).ok().or_else(|| {
                                let host = ensure_wxe_module_loaded(loader, pd_phys, library?).ok()?;
                                resolve_export_by_name(loader, pd_phys, host, &symbol, 0).ok()
                            })
                        }
                        ImportSource::Resident(base) => {
                            crt_variable(&dll_name, &symbol).or_else(|| {
                                crate::syscall::windows::resolve_user_export_by_name(
                                    *base, &symbol, 0,
                                )
                            }).or_else(|| {
                                let host = crate::syscall::windows::lookup_current_module_base(library?)
                                    .or_else(|| load_system_leaf(pd_phys, library?))?;
                                crate::syscall::windows::resolve_user_export_by_name(host, &symbol, 0)
                            })
                        }
                    };
                    (symbol, addr)
                };
                if key_storage && addr.is_none() {
                    crate::serial_verbose_println!("wxe loader: missing key storage API {}", symbol);
                    missing_key_api = true;
                    continue;
                }
                addr.unwrap_or_else(|| {
                    let slot = if next_slot < IMPORT_STUB_COUNT {
                        next_slot += 1;
                        next_slot - 1
                    } else {
                        0
                    };
                    crate::serial_verbose_println!(
                        "wxe loader: unresolved import {}!{} -> stub slot={} image={:#x} size={:#x}",
                        dll_name, symbol, slot, image_base, info.size_of_image
                    );
                    WXE_IMPORT_STUB_ADDR + (slot * IMPORT_STUB_SIZE) as u64
                })
            } else {
                WXE_IMPORT_STUB_ADDR
            };

            let iat_rva = first_thunk
                .checked_add((thunk_idx * 8) as u32)
                .ok_or("wxe: IAT RVA overflow")?;
            if iat_rva as u64 + 8 > info.size_of_image as u64 {
                return Err("wxe: IAT outside image");
            }
            let iat_addr = image_base
                .checked_add(iat_rva as u64)
                .ok_or("wxe: IAT address overflow")?;
            copy_to_user_pd(pd_phys, iat_addr, &target.to_le_bytes());
        }
        if !complete {
            return Err("wxe: too many imports from one DLL");
        }
        if missing_key_api {
            return Err("wxe: unresolved key storage import");
        }
    }

    crate::serial_verbose_println!(
        "wxe loader: '{}' import descriptor limit reached",
        image_name
    );
    Err("wxe: too many import descriptors")
}

#[cfg(target_arch = "x86_64")]
fn ensure_wxe_module_loaded(
    ctx: &mut WxeLoadContext,
    pd_phys: PhysAddr,
    raw_name: &str,
) -> Result<usize, &'static str> {
    let name = normalize_dll_name(raw_name);
    if let Some(idx) = find_loaded_module(ctx, &name) {
        return Ok(idx);
    }
    if ctx.modules.len() >= MAX_WXE_DLLS {
        return Err("wxe: too many imported DLLs");
    }

    if ctx.depth >= 32 {
        return Err("wxe: DLL dependency chain too deep");
    }

    // A caller can explicitly select a matching application-local D3D11
    // and DXGI pair. Never search the cwd or redirect other system imports.
    let local_provider = ctx.local_d3d11 && matches!(name.as_str(), "d3d11.dll" | "dxgi.dll");
    let system = wxe_system32_path(&name);
    let system_image = if local_provider {
        None
    } else {
        match image::dll64(&system) {
            Ok(data) => Some(data),
            Err("wxe: imported DLL missing") => None,
            Err(error) => return Err(error),
        }
    };
    // As on Windows, the program's own copy comes before one that a setup put
    // into System32. That one may be older than the program needs.
    let local = |ctx: &WxeLoadContext| ctx.private.iter().find(|(dll, _)| dll == &name)
        .map(|(_, path)| path.clone())
        .unwrap_or_else(|| alloc::format!("{}/{}", ctx.app_dir, name));
    let system_image = system_image.filter(|(_, info)| {
        ctx.app_dir.is_empty() || !(is_foreign(info) || brought_along(&name)) || crate::fs::vfs::stat(&local(ctx)).is_err()
    });
    let (path, (mut data, mut info)) = if let Some(data) = system_image {
        (system, data)
    } else if let Some(host) = contract_host(&name) {
        return ensure_wxe_module_loaded(ctx, pd_phys, host);
    } else {
        if name == "ntdll.dll" || ctx.app_dir.is_empty() || name.contains([':', '\0']) {
            return Err("wxe: imported DLL missing");
        }
        let local = local(ctx);
        let (uid, gid, mode) =
            crate::fs::vfs::get_permissions(&local).map_err(|_| "wxe: imported DLL missing")?;
        if !crate::fs::permissions::check_permission(
            uid,
            gid,
            mode,
            crate::fs::permissions::PERM_READ,
        ) {
            return Err("wxe: application DLL permission denied");
        }
        let data = image::dll64(&local)?;
        (local, data)
    };
    if info.i386 {
        return Err("wxe: PE machine and optional header mismatch");
    }
    if !info.is_dll {
        return Err("wxe: expected IMAGE_FILE_DLL");
    }
    let mapped_pages = image::map64(&mut data, &path, pd_phys, &mut info)?;
    let data = alloc::sync::Arc::new(data);
    ctx.user_pages = ctx.user_pages.saturating_add(mapped_pages);

    let idx = ctx.modules.len();
    ctx.modules.push(WxeLoadedModule {
        path,
        name,
        data,
        info,
    });

    let module_info = ctx.modules[idx].info;
    if module_info.import_rva != 0 && module_info.import_size != 0 {
        let module_data = ctx.modules[idx].data.clone();
        let module_name = ctx.modules[idx].name.clone();
        ctx.depth += 1;
        let result = resolve_imports_for_image(
            pd_phys,
            &module_data,
            &module_info,
            module_info.image_base,
            Some(ctx),
            &module_name,
        );
        ctx.depth -= 1;
        result?;
    }
    ctx.init_order.push(idx);

    crate::serial_verbose_println!(
        "wxe loader: mapped DLL '{}' base={:#x} pages={}",
        ctx.modules[idx].name,
        module_info.image_base,
        mapped_pages
    );
    if let Some(other) = brought_by(&ctx.modules[idx].name) {
        // A file that is missing only makes this library look alone.
        let _ = ensure_wxe_module_loaded(ctx, pd_phys, other);
    }
    Ok(idx)
}

/// Whether a library in System32 comes from a setup program. The routes of WXE
/// need neither an entry point nor imports.
fn is_foreign(info: &PeImageInfo) -> bool {
    info.entry_rva != 0 && info.import_size != 0
}

/// Programs bring this library along with more functions than the routes have,
/// and it is none of the KnownDLLs. Their file wins, see brought_along.h.
#[cfg(target_arch = "x86_64")]
pub(crate) fn brought_along(name: &str) -> bool {
    name == "dbghelp.dll"
}

#[cfg(target_arch = "x86_64")]
pub(crate) fn foreign_library(path: &str) -> bool {
    image::dll64(path).is_ok_and(|(_, info)| is_foreign(&info))
}

#[cfg(target_arch = "x86_64")]
fn find_loaded_module(ctx: &WxeLoadContext, name: &str) -> Option<usize> {
    ctx.modules
        .iter()
        .position(|module| module.name.eq_ignore_ascii_case(name))
}

fn crt_variable(dll: &str, name: &str) -> Option<u64> {
    // Data imports are per-process writable storage, never code addresses.
    if dll.eq_ignore_ascii_case("msvcrt.dll") {
        match name {
            "__argc" => return Some(WXE_ARGC_ADDR),
            "__argv" => return Some(WXE_ARGV_PTR_ADDR),
            "__wargv" => return Some(WXE_WARGV_PTR_ADDR),
            "_iob" => return Some(WXE_CRT_SCRATCH_BASE + 0x80),
            "__mb_cur_max" => return Some(WXE_CRT_DATA + 40),
            "__winitenv" => return Some(WXE_CRT_DATA),
            "_wcmdln" => return Some(WXE_CRT_DATA + 8),
            "_fmode" => return Some(WXE_CRT_DATA + 16),
            "_commode" => return Some(WXE_CRT_DATA + 20),
            "__initenv" => return Some(WXE_CRT_DATA + 24),
            "_acmdln" => return Some(WXE_CRT_DATA + 32),
            _ => {}
        }
    }
    None
}

#[cfg(target_arch = "x86_64")]
fn resolve_export_by_name(
    ctx: &mut WxeLoadContext,
    pd_phys: PhysAddr,
    module_idx: usize,
    name: &str,
    depth: u32,
) -> Result<u64, &'static str> {
    if let Some(addr) = crt_variable(&ctx.modules[module_idx].name, name) {
        return Ok(addr);
    }
    if depth > MAX_FORWARDER_DEPTH {
        return Err("wxe: export forwarder depth exceeded");
    }

    let ordinal_index = {
        let module = ctx
            .modules
            .get(module_idx)
            .ok_or("wxe: imported DLL index invalid")?;
        if module.info.export_rva == 0 || module.info.export_size == 0 {
            return Err("wxe: imported DLL has no exports");
        }
        let dir_off = rva_to_file_offset(&module.data, &module.info, module.info.export_rva, 40)
            .ok_or("wxe: export directory OOB")?;
        let number_of_names = read_u32(&module.data, dir_off + 24)? as usize;
        let address_of_names = read_u32(&module.data, dir_off + 32)?;
        let address_of_ordinals = read_u32(&module.data, dir_off + 36)?;
        if number_of_names > MAX_EXPORTS_PER_DLL {
            return Err("wxe: export name table too large");
        }

        let mut found = None;
        // PE name pointers are lexically sorted. GTK imports thousands of
        // names, making a linear scan for each thunk prohibitively slow.
        let (mut lo, mut hi) = (0, number_of_names);
        while lo < hi {
            let idx = (lo + hi) / 2;
            let name_ptr_off = rva_to_file_offset(
                &module.data,
                &module.info,
                address_of_names
                    .checked_add((idx * 4) as u32)
                    .ok_or("wxe: export name overflow")?,
                4,
            )
            .ok_or("wxe: export name table OOB")?;
            let export_name_rva = read_u32(&module.data, name_ptr_off)?;
            let export_name = read_cstr_rva(&module.data, &module.info, export_name_rva, MAX_SYMBOL_BYTES)?;
            if export_name.as_str() < name {
                lo = idx + 1;
            } else if export_name.as_str() > name {
                hi = idx;
            } else {
                let ord_off = rva_to_file_offset(
                    &module.data,
                    &module.info,
                    address_of_ordinals
                        .checked_add((idx * 2) as u32)
                        .ok_or("wxe: export ordinal overflow")?,
                    2,
                )
                .ok_or("wxe: export ordinal table OOB")?;
                found = Some(read_u16(&module.data, ord_off)? as u32);
                break;
            }
        }
        found
    };

    match ordinal_index {
        Some(index) => resolve_export_by_ordinal_index(ctx, pd_phys, module_idx, index, depth),
        None => Err("wxe: imported export not found"),
    }
}

#[cfg(target_arch = "x86_64")]
fn resolve_export_by_ordinal(
    ctx: &mut WxeLoadContext,
    pd_phys: PhysAddr,
    module_idx: usize,
    ordinal: u16,
    depth: u32,
) -> Result<u64, &'static str> {
    let ordinal_index = {
        let module = ctx
            .modules
            .get(module_idx)
            .ok_or("wxe: imported DLL index invalid")?;
        let dir_off = rva_to_file_offset(&module.data, &module.info, module.info.export_rva, 40)
            .ok_or("wxe: export directory OOB")?;
        let base = read_u32(&module.data, dir_off + 16)?;
        let ordinal = ordinal as u32;
        if ordinal < base {
            return Err("wxe: export ordinal below base");
        }
        ordinal - base
    };
    resolve_export_by_ordinal_index(ctx, pd_phys, module_idx, ordinal_index, depth)
}

#[cfg(target_arch = "x86_64")]
fn resolve_export_by_ordinal_index(
    ctx: &mut WxeLoadContext,
    pd_phys: PhysAddr,
    module_idx: usize,
    ordinal_index: u32,
    depth: u32,
) -> Result<u64, &'static str> {
    if depth > MAX_FORWARDER_DEPTH {
        return Err("wxe: export forwarder depth exceeded");
    }

    let (function_rva, module_base, export_rva, export_size, forwarder) = {
        let module = ctx
            .modules
            .get(module_idx)
            .ok_or("wxe: imported DLL index invalid")?;
        let dir_off = rva_to_file_offset(&module.data, &module.info, module.info.export_rva, 40)
            .ok_or("wxe: export directory OOB")?;
        let number_of_functions = read_u32(&module.data, dir_off + 20)?;
        let address_of_functions = read_u32(&module.data, dir_off + 28)?;
        if ordinal_index >= number_of_functions
            || number_of_functions as usize > MAX_EXPORTS_PER_DLL
        {
            return Err("wxe: export ordinal out of range");
        }
        let func_off = rva_to_file_offset(
            &module.data,
            &module.info,
            address_of_functions + ordinal_index * 4,
            4,
        )
        .ok_or("wxe: export address table OOB")?;
        let function_rva = read_u32(&module.data, func_off)?;
        // A sparse export table leaves absent ordinals at RVA zero.
        if function_rva == 0 {
            return Err("wxe: unassigned export ordinal");
        }
        let forwarder = if function_rva >= module.info.export_rva
            && function_rva
                < module
                    .info
                    .export_rva
                    .saturating_add(module.info.export_size)
        {
            Some(read_cstr_rva(
                &module.data,
                &module.info,
                function_rva,
                512,
            )?)
        } else {
            None
        };
        (
            function_rva,
            module.info.image_base,
            module.info.export_rva,
            module.info.export_size,
            forwarder,
        )
    };

    if let Some(target) = forwarder {
        resolve_forwarder(ctx, pd_phys, &target, depth + 1)
    } else if function_rva >= export_rva && function_rva < export_rva.saturating_add(export_size) {
        Err("wxe: malformed export forwarder")
    } else {
        module_base
            .checked_add(function_rva as u64)
            .ok_or("wxe: export address overflow")
    }
}

#[cfg(target_arch = "x86_64")]
fn resolve_forwarder(
    ctx: &mut WxeLoadContext,
    pd_phys: PhysAddr,
    target: &str,
    depth: u32,
) -> Result<u64, &'static str> {
    let dot = target.find('.').ok_or("wxe: malformed export forwarder")?;
    let mut dll_name = String::from(&target[..dot]);
    if !dll_name.ends_with(".dll") && !dll_name.ends_with(".DLL") {
        dll_name.push_str(".dll");
    }
    let export = &target[dot + 1..];
    let module_idx = ensure_wxe_module_loaded(ctx, pd_phys, &dll_name)?;
    if let Some(ordinal) = export.strip_prefix('#') {
        let ordinal = parse_decimal_u16(ordinal).ok_or("wxe: malformed forwarder ordinal")?;
        resolve_export_by_ordinal(ctx, pd_phys, module_idx, ordinal, depth)
    } else {
        resolve_export_by_name(ctx, pd_phys, module_idx, export, depth)
    }
}

fn wxe_system32_path(name: &str) -> String {
    alloc::format!("{}/{}", WXE_SYSTEM32, name)
}

fn normalize_dll_name(name: &str) -> String {
    crate::syscall::windows::normalize_module_name(name)
}

fn rva_to_file_offset(data: &[u8], info: &PeImageInfo, rva: u32, len: usize) -> Option<usize> {
    let rva_end = (rva as u64).checked_add(len as u64)?;
    if info.flat {
        let place = info.gaps.place(rva, len)?;
        return (rva_end <= info.size_of_image as u64 && place + len <= data.len()).then_some(place);
    }
    if rva_end <= info.size_of_headers as u64 && (rva_end as usize) <= data.len() {
        return Some(rva as usize);
    }

    for idx in 0..info.section_count as usize {
        let section = parse_section(data, info.sections_offset + idx * 40).ok()?;
        let section_start = section.virtual_address as u64;
        let section_span = section.virtual_size.max(section.raw_size) as u64;
        let section_end = section_start.checked_add(section_span)?;
        if rva as u64 >= section_start && rva_end <= section_end {
            let delta = (rva as u64).checked_sub(section_start)?;
            if delta.checked_add(len as u64)? > section.raw_size as u64 {
                return None;
            }
            let raw = (section.raw_ptr as u64).checked_add(delta)? as usize;
            if raw.checked_add(len).map_or(false, |end| end <= data.len()) {
                return Some(raw);
            }
        }
    }
    None
}

fn read_cstr_rva(
    data: &[u8],
    info: &PeImageInfo,
    rva: u32,
    max_len: usize,
) -> Result<String, &'static str> {
    let off = rva_to_file_offset(data, info, rva, 1).ok_or("wxe: string RVA OOB")?;
    let cap = core::cmp::min(data.len(), off.saturating_add(max_len));
    let mut end = off;
    while end < cap && data[end] != 0 {
        end += 1;
    }
    if end == cap {
        return Err("wxe: unterminated PE string");
    }
    if rva_to_file_offset(data, info, rva, end - off + 1) != Some(off) {
        return Err("wxe: PE string crosses section boundary");
    }
    let text = core::str::from_utf8(&data[off..end]).map_err(|_| "wxe: PE string is not UTF-8")?;
    Ok(text.to_string())
}

fn parse_decimal_u16(value: &str) -> Option<u16> {
    let mut out = 0u32;
    for byte in value.bytes() {
        if !byte.is_ascii_digit() {
            return None;
        }
        out = out.checked_mul(10)?.checked_add((byte - b'0') as u32)?;
        if out > u16::MAX as u32 {
            return None;
        }
    }
    Some(out as u16)
}

fn inspect_pe64(data: &[u8]) -> Result<PeImageInfo, &'static str> {
    inspect_pe(data, false)
}

fn inspect_pe(data: &[u8], allow_i386: bool) -> Result<PeImageInfo, &'static str> {
    inspect_pe_inner(data, allow_i386, false)
}

fn inspect_pe_inner(
    data: &[u8],
    allow_i386: bool,
    allow_low_exe: bool,
) -> Result<PeImageInfo, &'static str> {
    inspect_pe_headers(data, data.len() as u64, allow_i386, allow_low_exe)
}

// Header inspection can also operate on a bounded prefix of a pinned
// file. Only section payload offsets refer to bytes outside the prefix.
fn inspect_pe_headers(
    data: &[u8],
    file_len: u64,
    allow_i386: bool,
    allow_low_exe: bool,
) -> Result<PeImageInfo, &'static str> {
    if data.len() < 0x40 {
        return Err("wxe: file too small for DOS header");
    }
    if read_u16(data, 0)? != IMAGE_DOS_SIGNATURE {
        return Err("wxe: missing MZ DOS signature");
    }

    let pe_offset = read_u32(data, 0x3c)? as usize;
    if pe_offset
        .checked_add(24)
        .map_or(true, |end| end > data.len())
    {
        return Err("wxe: PE header offset out of bounds");
    }
    if read_u32(data, pe_offset)? != IMAGE_NT_SIGNATURE {
        return Err("wxe: missing PE signature");
    }

    let coff = pe_offset + 4;
    let machine = read_u16(data, coff)?;
    let section_count = read_u16(data, coff + 2)?;
    let optional_size = read_u16(data, coff + 16)? as usize;
    let opt = coff + 20;
    if opt
        .checked_add(optional_size)
        .map_or(true, |end| end > data.len())
    {
        return Err("wxe: optional header out of bounds");
    }
    let i386 = machine == 0x14c && allow_i386;
    let directory_offset = if i386 { 96 } else { 112 };
    if optional_size < directory_offset {
        return Err("wxe: optional header too small");
    }
    if section_count as usize > MAX_PE_SECTIONS {
        return Err("wxe: too many PE sections");
    }
    if (!i386 && machine != IMAGE_FILE_MACHINE_AMD64)
        || read_u16(data, opt)? != (if i386 { 0x10b } else { IMAGE_NT_OPTIONAL_HDR64_MAGIC })
    {
        return Err("wxe: PE machine and optional header mismatch");
    }

    let subsystem = read_u16(data, opt + 68)?;
    if !matches!(subsystem, IMAGE_SUBSYSTEM_WINDOWS_CUI | IMAGE_SUBSYSTEM_WINDOWS_GUI) {
        return Err("wxe: expected Windows console or GUI subsystem");
    }

    let image_base = if i386 { read_u32(data, opt + 28)? as u64 } else { read_u64(data, opt + 24)? };
    let size_of_image = read_u32(data, opt + 56)?;
    let size_of_headers = read_u32(data, opt + 60)?;
    if i386 {
        if image_base < 0x10000 || image_base % 65536 != 0 || size_of_image == 0
            || size_of_image as u64 > MAX_PE_IMAGE_SIZE
            || image_base + size_of_image as u64 > 1u64 << 32
        {
            return Err("wxe: invalid PE32 image range");
        }
    } else if (allow_low_exe || read_u16(data, coff + 18)? & 0x2000 != 0) && image_base < PROGRAM_LOAD_ADDR {
        // A library with such an address is moved, see map_pe_module_into_pd.
        if image_base < 0x10000 || image_base % 65536 != 0 {
            return Err("wxe: invalid low executable base");
        }
        validate_user_image_range(PROGRAM_LOAD_ADDR, size_of_image as u64)?;
    } else {
        validate_user_image_range(image_base, size_of_image as u64)?;
    }

    let data_dirs = opt + directory_offset;
    let number_of_rva_and_sizes = read_u32(data, data_dirs - 4)?;
    if number_of_rva_and_sizes as usize > (optional_size - directory_offset) / 8 {
        return Err("wxe: data directories exceed the optional header");
    }
    let (export_rva, export_size) = read_data_dir(
        data,
        data_dirs,
        number_of_rva_and_sizes,
        IMAGE_DIRECTORY_ENTRY_EXPORT,
    )?;
    let (import_rva, import_size) = read_data_dir(
        data,
        data_dirs,
        number_of_rva_and_sizes,
        IMAGE_DIRECTORY_ENTRY_IMPORT,
    )?;
    let (reloc_rva, reloc_size) = if number_of_rva_and_sizes > 5 && optional_size >= directory_offset + 6 * 8
        && read_u16(data, coff + 18)? & 1 == 0
    {
        read_data_dir(data, data_dirs, number_of_rva_and_sizes, IMAGE_DIRECTORY_ENTRY_BASERELOC)?
    } else {
        (0, 0)
    };
    let (tls_rva, tls_size) = read_data_dir(
        data,
        data_dirs,
        number_of_rva_and_sizes,
        IMAGE_DIRECTORY_ENTRY_TLS,
    )?;

    let sections_offset = opt
        .checked_add(optional_size)
        .ok_or("wxe: section table offset overflow")?;
    let section_table_size = (section_count as usize)
        .checked_mul(40)
        .ok_or("wxe: section table size overflow")?;
    if sections_offset
        .checked_add(section_table_size)
        .map_or(true, |end| end > data.len())
    {
        return Err("wxe: section table out of bounds");
    }

    if size_of_headers > size_of_image {
        return Err("wxe: headers exceed image");
    }
    for i in 0..section_count as usize {
        let section = parse_section(data, sections_offset + i * 40)?;
        if section.raw_size != 0
            && section.raw_ptr as u64 + section.raw_size as u64 > file_len
        {
            return Err("wxe: section outside file");
        }
        if section.virtual_address as u64 + section.virtual_size.max(section.raw_size) as u64
            > size_of_image as u64
        {
            return Err("wxe: section outside image");
        }
    }
    Ok(PeImageInfo {
        console: subsystem == IMAGE_SUBSYSTEM_WINDOWS_CUI,
        i386,
        is_dll: read_u16(data, coff + 18)? & 0x2000 != 0,
        large_address: read_u16(data, coff + 18)? & 0x20 != 0,
        entry_rva: read_u32(data, opt + 16)?,
        image_base,
        size_of_image,
        size_of_headers,
        section_count,
        sections_offset,
        resources: read_data_dir(data, data_dirs, number_of_rva_and_sizes, 2)?,
        export_rva,
        export_size,
        import_rva,
        import_size,
        // Without absolute addresses the linker writes no fixups. Such a
        // DLL still moves freely unless its relocations were stripped.
        // The TLS directory itself holds addresses and needs fixups.
        position_independent: read_u16(data, opt + 70)? & 0x40 != 0
            && read_u16(data, coff + 18)? & 1 == 0
            && tls_rva == 0 && reloc_rva == 0 && reloc_size == 0,
        dynamic_base: read_u16(data, opt + 70)? & 0x40 != 0,
        flat: false,
        gaps: gaps::Gaps::default(),
        reloc_rva,
        reloc_size,
        tls_rva,
        tls_size,
    })
}

/// The checked headers of a file for inspection as an image.
#[cfg(target_arch = "x86_64")]
struct InspectedImage {
    prefix: Vec<u8>,
    headers: usize,
    size: u64,
    sections: Vec<PeSection>,
}

#[cfg(target_arch = "x86_64")]
fn read_image_file(id: u32, mut offset: u64, mut data: &mut [u8]) -> Result<(), u32> {
    while !data.is_empty() {
        let n = crate::fs::vfs::read_at(id, offset, data).map_err(|_| 30u32)?;
        if n == 0 {
            return Err(193);
        }
        offset += n as u64;
        data = &mut data[n..];
    }
    Ok(())
}

#[cfg(target_arch = "x86_64")]
fn inspect_image(id: u32, file_len: u64) -> Result<InspectedImage, u32> {
    const BAD_IMAGE: u32 = 193;
    let prefix_size = file_len.min(128 << 10) as usize;
    let mut prefix = Vec::new();
    prefix.try_reserve_exact(prefix_size).map_err(|_| 8u32)?;
    prefix.resize(prefix_size, 0);
    read_image_file(id, 0, &mut prefix)?;
    let pe = inspect_pe_headers(&prefix, file_len, true, true).map_err(|_| BAD_IMAGE)?;
    let headers = pe.size_of_headers as usize;
    let count = pe.section_count as usize;
    if count == 0 || headers < pe.sections_offset + count * 40 || headers > prefix.len() {
        return Err(BAD_IMAGE);
    }
    let mut end = headers as u64;
    let mut sections = Vec::new();
    sections.try_reserve_exact(count).map_err(|_| 8u32)?;
    for index in 0..count {
        let section = parse_section(&prefix, pe.sections_offset + index * 40).map_err(|_| BAD_IMAGE)?;
        let dest = section.virtual_address as u64;
        if dest < end || (section.raw_size > 0 && section.raw_ptr < pe.size_of_headers) {
            return Err(BAD_IMAGE);
        }
        end = dest + section.virtual_size.max(section.raw_size) as u64;
        sections.push(section);
    }
    Ok(InspectedImage { prefix, headers, size: pe.size_of_image as u64, sections })
}

/// Check the headers of a file and return the size of its image.
#[cfg(target_arch = "x86_64")]
pub(crate) fn inspection_image_size(id: u32, file_len: u64) -> Result<u64, u32> {
    inspect_image(id, file_len).map(|image| image.size)
}

/// The same with the places of its parts, to load them on first access.
#[cfg(target_arch = "x86_64")]
pub(crate) fn inspection_layout(id: u32, file_len: u64) -> Result<Option<crate::fs::vfs::mapped::Layout>, u32> {
    let image = inspect_image(id, file_len)?;
    let mut parts = Vec::new();
    parts.try_reserve_exact(image.sections.len() + 1).map_err(|_| 8u32)?;
    parts.push((0, 0, image.headers as u64));
    let sections = image.sections.iter().filter(|section| section.raw_size != 0);
    parts.extend(sections.map(|s| (s.virtual_address as u64, s.raw_ptr as u64, s.raw_size as u64)));
    Ok(crate::fs::vfs::mapped::Layout::new(parts, image.size, file_len))
}

/// Make a file-inspection image only. No imports, relocation, TLS, code
/// execution or loader registration occur for these read-only mappings.
#[cfg(target_arch = "x86_64")]
pub(crate) fn inspection_image(id: u32, file_len: u64) -> Result<crate::fs::vfs::shm::Object, u32> {
    use crate::fs::vfs;
    let image = inspect_image(id, file_len)?;
    let mut data = vfs::shm::Object::zeroed_snapshot(image.size).map_err(|_| 8u32)?;
    data.initialize_at(0, &image.prefix[..image.headers]).map_err(|_| 8u32)?;
    let mut scratch = Vec::new();
    scratch.try_reserve_exact(64 << 10).map_err(|_| 8u32)?;
    scratch.resize(64 << 10, 0);
    for section in &image.sections {
        let mut copied = 0;
        while copied < section.raw_size as usize {
            let n = scratch.len().min(section.raw_size as usize - copied);
            read_image_file(id, section.raw_ptr as u64 + copied as u64, &mut scratch[..n])?;
            data.initialize_at(section.virtual_address as u64 + copied as u64, &scratch[..n]).map_err(|_| 8u32)?;
            copied += n;
        }
    }
    Ok(data)
}

fn validate_user_image_range(image_base: u64, size_of_image: u64) -> Result<(), &'static str> {
    if image_base < PROGRAM_LOAD_ADDR {
        return Err("wxe: image base is below the user load floor");
    }
    if size_of_image == 0 || size_of_image > MAX_PE_IMAGE_SIZE {
        return Err("wxe: invalid PE image size");
    }
    let image_end = image_base
        .checked_add(size_of_image)
        .ok_or("wxe: image address overflow")?;
    if image_end >= WXE_PROCESS_BLOCK_BASE {
        return Err("wxe: PE image overlaps reserved user address space");
    }
    Ok(())
}

#[cfg(target_arch = "x86_64")]
fn copy_section_to_user(
    data: &[u8],
    pd_phys: PhysAddr,
    image_base: u64,
    section: &PeSection,
) -> Result<(), &'static str> {
    if section.raw_size == 0 {
        return Ok(());
    }
    let raw_start = section.raw_ptr as usize;
    let raw_size = section.raw_size as usize;
    if raw_start
        .checked_add(raw_size)
        .map_or(true, |end| end > data.len())
    {
        return Err("wxe: section raw data out of bounds");
    }
    let dst = image_base
        .checked_add(section.virtual_address as u64)
        .ok_or("wxe: section virtual address overflow")?;
    let section_bytes = core::cmp::min(
        raw_size,
        section.virtual_size.max(section.raw_size) as usize,
    );
    copy_to_user_pd(pd_phys, dst, &data[raw_start..raw_start + section_bytes]);
    Ok(())
}

#[cfg(target_arch = "x86_64")]
fn protect_section(
    pd_phys: PhysAddr,
    image_base: u64,
    section: &PeSection,
    gaps: &gaps::Gaps,
) -> Result<(), &'static str> {
    let section_len = section.virtual_size.max(section.raw_size) as u64;
    if section_len == 0 {
        return Ok(());
    }
    let start = image_base
        .checked_add(section.virtual_address as u64)
        .ok_or("wxe: section protect address overflow")?;
    let end = start
        .checked_add(section_len)
        .ok_or("wxe: section protect size overflow")?;
    let page_start = align_down(start, PAGE_SIZE);
    let page_end = align_up(end, PAGE_SIZE);

    let mut flags = PAGE_USER;
    if section.characteristics & IMAGE_SCN_MEM_WRITE != 0 {
        flags |= PAGE_WRITABLE;
    }
    if section.characteristics & IMAGE_SCN_MEM_EXECUTE == 0 {
        flags |= virtual_mem::page_nx_flag();
    }
    if gaps.is_empty() {
        return protect_mapped_page_range(pd_phys, page_start, (page_end - page_start) / PAGE_SIZE, flags);
    }
    let rva = |address: u64| u32::try_from(address - image_base).map_err(|_| "wxe: section protect address overflow");
    for (from, to) in gaps.between(rva(page_start)?, rva(page_end)?) {
        protect_mapped_page_range(pd_phys, image_base + from as u64, (to - from) as u64 / PAGE_SIZE, flags)?;
    }
    Ok(())
}

#[cfg(target_arch = "x86_64")]
/// The first access to this page of the initial thread's stack is its overflow.
fn protect_stack_guard(pd_phys: PhysAddr, bottom: u64) -> Result<(), &'static str> {
    let page = crate::syscall::windows::faults::initial_guard(bottom);
    protect_mapped_page_range(
        pd_phys, page, 1, virtual_mem::PTE_USER_NONE | virtual_mem::page_nx_flag(),
    )
}

fn protect_mapped_page_range(
    pd_phys: PhysAddr,
    start: u64,
    pages: u64,
    flags: u64,
) -> Result<(), &'static str> {
    if !virtual_mem::set_range_flags_in_pd(pd_phys, VirtAddr::new(start), pages, flags) {
        return Err("wxe: failed to protect PE page");
    }
    Ok(())
}

/// Windows maps the pages that the virtual size fills and leaves the rest of
/// the file alone. Installers keep their package in there, far larger than the
/// image. Without a virtual size, the size in the file counts.
fn parse_section(data: &[u8], off: usize) -> Result<PeSection, &'static str> {
    let virtual_size = read_u32(data, off + 8)?;
    let mapped = if virtual_size == 0 { u32::MAX } else { virtual_size.checked_next_multiple_of(4096).unwrap_or(u32::MAX) };
    Ok(PeSection {
        virtual_size,
        virtual_address: read_u32(data, off + 12)?,
        raw_size: read_u32(data, off + 16)?.min(mapped),
        raw_ptr: read_u32(data, off + 20)?,
        characteristics: read_u32(data, off + 36)?,
    })
}

#[cfg(target_arch = "x86_64")]
fn copy_to_user_pd(pd_phys: PhysAddr, dst: u64, src: &[u8]) {
    if src.is_empty() {
        return;
    }
    unsafe {
        let saved_flags: u64;
        core::arch::asm!("pushfq; pop {}", out(reg) saved_flags, options(nomem));
        core::arch::asm!("cli", options(nostack));
        let old_pt = virtual_mem::current_cr3();
        core::arch::asm!("mov cr3, {}", in(reg) pd_phys.as_u64());

        core::ptr::copy_nonoverlapping(src.as_ptr(), dst as *mut u8, src.len());

        core::arch::asm!("mov cr3, {}", in(reg) old_pt);
        core::arch::asm!("push {}; popfq", in(reg) saved_flags);
    }
}

fn read_data_dir(
    data: &[u8],
    data_dirs: usize,
    count: u32,
    index: usize,
) -> Result<(u32, u32), &'static str> {
    if count as usize <= index {
        return Ok((0, 0));
    }
    let off = data_dirs
        .checked_add(index * 8)
        .ok_or("wxe: data directory offset overflow")?;
    Ok((read_u32(data, off)?, read_u32(data, off + 4)?))
}

fn read_u16(data: &[u8], off: usize) -> Result<u16, &'static str> {
    let bytes = data.get(off..off + 2).ok_or("wxe: truncated u16")?;
    Ok(u16::from_le_bytes([bytes[0], bytes[1]]))
}

fn read_u32(data: &[u8], off: usize) -> Result<u32, &'static str> {
    let bytes = data.get(off..off + 4).ok_or("wxe: truncated u32")?;
    Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

fn read_u64(data: &[u8], off: usize) -> Result<u64, &'static str> {
    let bytes = data.get(off..off + 8).ok_or("wxe: truncated u64")?;
    Ok(u64::from_le_bytes([
        bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
    ]))
}

fn align_down(value: u64, align: u64) -> u64 {
    value & !(align - 1)
}

fn align_up(value: u64, align: u64) -> u64 {
    (value + align - 1) & !(align - 1)
}
