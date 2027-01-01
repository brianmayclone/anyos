//! wxe Windows x86_64 NT syscall dispatch.
//!
//! The actual PE loader and WXE `ntdll.dll` own the service-number profile.
//! This dispatcher implements the first console-oriented NT service slice and
//! fails closed with Windows NTSTATUS values for everything else.

use super::SyscallRegs;
use crate::sync::spinlock::Spinlock;
use alloc::{
    string::{String, ToString},
    vec::Vec,
};

#[cfg(target_arch = "x86_64")]
pub(crate) mod atl;
#[cfg(target_arch = "x86_64")]
mod access32;
#[cfg(target_arch = "x86_64")]
pub(crate) mod faults;
mod atoms;
pub(crate) mod background;
mod codepage;
pub(crate) mod console;
pub(crate) mod console_events;
mod processor_times;
#[cfg(target_arch = "x86_64")]
mod pseudo_console;
mod trace;
#[cfg(target_arch = "x86_64")]
mod durations;
#[cfg(target_arch = "x86_64")]
mod frees;
#[cfg(target_arch = "x86_64")]
pub(crate) mod samples;
mod stalls;
mod crt;
pub(crate) use crt::native_to_dos_path;
mod files;
pub(crate) mod places;
#[cfg(target_arch = "x86_64")]
pub(crate) mod driver_setup;
pub(crate) mod elevate;
mod tools;
mod event;
pub(crate) mod waits;
mod handles;
#[cfg(target_arch = "x86_64")]
pub(crate) use handles::inherit_handles;
mod net;
pub(crate) mod open_file;
mod overlapped;
#[cfg(target_arch = "x86_64")]
mod sections;
#[cfg(target_arch = "x86_64")]
mod threads;
#[cfg(target_arch = "x86_64")]
mod unload32;
#[cfg(target_arch = "x86_64")]
mod remote;
#[cfg(target_arch = "x86_64")]
mod debugger;
mod priority;
#[cfg(target_arch = "x86_64")]
#[path = "processor_x86.rs"]
pub(crate) mod processor;
#[cfg(target_arch = "x86_64")]
pub(crate) mod shared_data;
#[cfg(target_arch = "x86_64")]
mod power;
mod library;
mod restrict;
#[cfg(target_arch = "x86_64")]
mod protection;
#[cfg(target_arch = "x86_64")]
mod job_names;
#[cfg(target_arch = "x86_64")]
mod toolhelp;
#[cfg(target_arch = "x86_64")]
#[cfg(feature = "kunit")]
pub(crate) use ui::{peers::same_side as window_reached, Taken as HelperHandles};
#[cfg(target_arch = "x86_64")]
pub(crate) use threads::{register_module, register_plugin, register_plugin32, ThreadModule, NORMAL_PRIORITY};
pub(crate) mod hives;
pub(crate) mod registry;
mod registry_watch;
mod rename;
#[cfg(target_arch = "x86_64")]
pub(crate) mod appv;
mod resources;
mod object_path;
mod object_security;
mod activation;
mod rpc;
mod mailslot;
mod named_pipe;
mod queue_output;
mod pipe_files;
mod pipe_handles;
mod security;
mod secrets;
#[cfg(target_arch = "x86_64")]
mod services;
#[cfg(target_arch = "x86_64")]
pub(crate) mod service_request;
pub(crate) mod sharing;
mod small_heap;
#[cfg(target_arch = "x86_64")]
mod display_driver;
#[cfg(target_arch = "x86_64")]
mod graphics_worker;
mod process_identity;
pub(crate) use process_identity::{bind_process_identity, is_or_was_started_by};
mod region_info;
#[cfg(target_arch = "x86_64")]
pub(crate) mod system_region;
mod ui;
pub(crate) use ui::forget_clipboard;

/// The answer to a request against `restrict::RULE_FIXED_CODE`
const STATUS_DYNAMIC_CODE_BLOCKED: u32 = 0xc000_0604;
const STATUS_SUCCESS: u32 = 0x0000_0000;
const STATUS_ACCESS_VIOLATION: u32 = 0xC000_0005;
const STATUS_INVALID_HANDLE: u32 = 0xC000_0008;
const STATUS_INVALID_PARAMETER: u32 = 0xC000_000D;
const STATUS_NO_MEMORY: u32 = 0xC000_0017;
const STATUS_CONFLICTING_ADDRESSES: u32 = 0xC000_0018;
const STATUS_ACCESS_DENIED: u32 = 0xC000_0022;
const STATUS_OBJECT_NAME_INVALID: u32 = 0xC000_0033;
const STATUS_OBJECT_NAME_NOT_FOUND: u32 = 0xC000_0034;
const STATUS_OBJECT_NAME_COLLISION: u32 = 0xC000_0035;
const STATUS_USER_MAPPED_FILE: u32 = 0xc000_0243;
const STATUS_OBJECT_PATH_NOT_FOUND: u32 = 0xC000_003A;
pub const STATUS_NOT_IMPLEMENTED: u32 = 0xC000_0002;
const STATUS_NOT_SUPPORTED: u32 = 0xC000_00BB;

const WXE_NT_TERMINATE_PROCESS: u32 = 0x0001;
const WXE_NT_TERMINATE_THREAD: u32 = 0x0002;
const WXE_NT_CLOSE: u32 = 0x0003;
const WXE_NT_READ_FILE: u32 = 0x0004;
const WXE_NT_WRITE_FILE: u32 = 0x0005;
const WXE_NT_DELAY_EXECUTION: u32 = 0x0006;
const WXE_NT_QUERY_SYSTEM_TIME: u32 = 0x0007;
const WXE_NT_QUERY_PERFORMANCE_COUNTER: u32 = 0x0008;
const WXE_NT_ALLOCATE_VIRTUAL_MEMORY: u32 = 0x0009;
const WXE_NT_FREE_VIRTUAL_MEMORY: u32 = 0x000A;
const WXE_NT_PROTECT_VIRTUAL_MEMORY: u32 = 0x000B;
const WXE_NT_QUERY_INFORMATION_PROCESS: u32 = 0x000C;
const WXE_NT_QUERY_INFORMATION_THREAD: u32 = 0x000D;
const WXE_NT_CREATE_FILE: u32 = 0x000E;
const WXE_NT_OPEN_FILE: u32 = 0x000F;
const WXE_NT_QUERY_SYSTEM_INFORMATION: u32 = 0x0011;
const WXE_NT_QUERY_SECTION: u32 = 0x0012;
const WXE_NT_QUERY_INFORMATION_FILE: u32 = 0x0010;

const WXE_PRIV_GET_MODULE_HANDLE_EX_A: u32 = 0x028e;
const WXE_PRIV_GET_MODULE_HANDLE_EX_W: u32 = 0x028f;
const WXE_PRIV_GET_MODULE_HANDLE_A: u32 = 0x0100;
const WXE_PRIV_GET_MODULE_HANDLE_W: u32 = 0x0101;
const WXE_PRIV_GET_PROC_ADDRESS: u32 = 0x0102;
const WXE_PRIV_LOAD_LIBRARY_A: u32 = 0x0103;
const WXE_PRIV_LOAD_LIBRARY_W: u32 = 0x0104;
const WXE_PRIV_CREATE_FILE_A: u32 = 0x0105;
const WXE_PRIV_CREATE_FILE_W: u32 = 0x0106;
const WXE_PRIV_GET_FILE_ATTRIBUTES_A: u32 = 0x0107;
const WXE_PRIV_GET_FILE_ATTRIBUTES_W: u32 = 0x0108;
const WXE_PRIV_GET_FILE_SIZE_EX: u32 = 0x0109;
const WXE_PRIV_MESSAGE_BOX_A: u32 = 0x010B;
const WXE_PRIV_MESSAGE_BOX_W: u32 = 0x010C;
const WXE_PRIV_SET_FILE_POINTER_EX: u32 = 0x010A;

// CRT / Win32 helper services (return values directly in RAX, not NTSTATUS).
const WXE_PRIV_HEAP_ALLOC: u32 = 0x0200;
const WXE_PRIV_HEAP_FREE: u32 = 0x0201;
const WXE_PRIV_HEAP_REALLOC: u32 = 0x0202;
const WXE_PRIV_HEAP_SIZE: u32 = 0x0203;
const WXE_PRIV_CONSOLE_WRITE_W: u32 = 0x0210;
const WXE_PRIV_CONSOLE_READ_W: u32 = 0x0211;
const WXE_PRIV_CONSOLE_WRITE_A: u32 = 0x0212;
const WXE_PRIV_GET_CONSOLE_SCREEN_INFO: u32 = 0x0213;
const WXE_PRIV_CONSOLE_GET_MODE: u32 = 0x0214;
const WXE_PRIV_CONSOLE_SET_MODE: u32 = 0x0215;
const WXE_PRIV_CONSOLE_INPUT_EVENTS: u32 = 0x0216;
const WXE_PRIV_CONSOLE_OPEN: u32 = 0x0217;
const WXE_PRIV_CONSOLE_CLOSE: u32 = 0x0218;
const WXE_PRIV_CONSOLE_KEYS: u32 = 0x0219;
const WXE_PRIV_CONSOLE_PROCESSES: u32 = 0x0328;
const WXE_PRIV_CONSOLE_EVENTS: u32 = 0x032f;
const WXE_PRIV_GET_STARTUP_INFO_W: u32 = 0x0220;
const WXE_PRIV_GET_ENV_VAR_W: u32 = 0x0221;
const WXE_PRIV_SET_ENV_VAR_W: u32 = 0x0222;
const WXE_PRIV_VIRTUAL_QUERY: u32 = 0x0228;
const WXE_PRIV_GET_MODULE_FILENAME_A: u32 = 0x0227;
const WXE_PRIV_GET_MODULE_FILENAME_W: u32 = 0x0223;
const WXE_PRIV_EXPAND_ENV_W: u32 = 0x0224;
const WXE_PRIV_GET_CURRENT_DIR_W: u32 = 0x0225;
const WXE_PRIV_SET_CURRENT_DIR_W: u32 = 0x0226;
const WXE_PRIV_GET_FILE_SIZE: u32 = 0x0260;
const WXE_PRIV_SET_END_OF_FILE: u32 = 0x0261;
const WXE_PRIV_FIND_FIRST_W: u32 = 0x0262;
const WXE_PRIV_FIND_CLOSE: u32 = 0x0263;
const WXE_PRIV_MULTIBYTE_TO_WIDE: u32 = 0x0264;
const WXE_PRIV_WIDE_TO_MULTIBYTE: u32 = 0x0265;
const WXE_PRIV_IS_TEXT_UNICODE: u32 = 0x0266;
const WXE_PRIV_SET_FILE_POINTER: u32 = 0x0267;
const WXE_PRIV_SYSTEM_INFO: u32 = 0x0229;
const WXE_PRIV_FWRITE: u32 = 0x0231;
const WXE_PRIV_FPUTC: u32 = 0x0232;
const WXE_PRIV_PLUGIN_STARTED: u32 = 0x0279;
const WXE_PRIV_COMMAND_LINE_ARGV: u32 = 0x0233;
const WXE_PRIV_VSWPRINTF: u32 = 0x0230;
const WXE_PRIV_OSF_HANDLE: u32 = 0x0240;
const WXE_PRIV_MEMCPY: u32 = 0x0250;
const WXE_PRIV_MEMMOVE: u32 = 0x0251;
const WXE_PRIV_MEMSET: u32 = 0x0252;
const WXE_PRIV_MEMCMP: u32 = 0x0253;
/// Called by the shared unresolved-import stub: logs the caller RIP (a1) so the
/// pre-crash sequence of still-missing imports is visible in anyos.log.
const WXE_PRIV_UNRESOLVED_STUB: u32 = 0x02FF;

const NT_CURRENT_PROCESS: u64 = 0xFFFF_FFFF_FFFF_FFFF;
const NT_CURRENT_THREAD: u64 = 0xFFFF_FFFF_FFFF_FFFE;
const STD_INPUT_HANDLE: u64 = 0xFFFF_FFFF_FFFF_FFF6; // (DWORD)-10 sign-extended
const STD_OUTPUT_HANDLE: u64 = 0xFFFF_FFFF_FFFF_FFF5; // (DWORD)-11 sign-extended
const STD_ERROR_HANDLE: u64 = 0xFFFF_FFFF_FFFF_FFF4; // (DWORD)-12 sign-extended

const PAGE_SIZE: u64 = 4096;
const MAX_NT_IO_COPY: u32 = 0x1000_0000;
const WINDOWS_TICK_HZ: u64 = 10_000_000;
const UNIX_TO_WINDOWS_EPOCH_SECS: u64 = 11_644_473_600;
const WXE_PEB_BASE: u64 = 0x0000_7FFE_E000_1000;
const WXE_PROCESS_BLOCK_BASE: u64 = 0x0000_7FFE_E000_0000;
const WXE_TEB_BASE: u64 = WXE_PROCESS_BLOCK_BASE + 0x8000;
const INVALID_HANDLE_VALUE: u64 = 0xFFFF_FFFF_FFFF_FFFF;
const INVALID_FILE_ATTRIBUTES: u64 = 0xFFFF_FFFF;
const FILE_ATTRIBUTE_READONLY: u32 = 0x0000_0001;
const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x0000_0010;
const FILE_ATTRIBUTE_NORMAL: u32 = 0x0000_0080;
const GENERIC_WRITE: u64 = 0x4000_0000;
const GENERIC_ALL: u64 = 0x1000_0000;
const FILE_WRITE_DATA: u64 = 0x0000_0002;
const FILE_APPEND_DATA: u64 = 0x0000_0004;
const CREATE_NEW: u64 = 1;
const CREATE_ALWAYS: u64 = 2;
const OPEN_EXISTING: u64 = 3;
const OPEN_ALWAYS: u64 = 4;
const TRUNCATE_EXISTING: u64 = 5;
const FILE_BEGIN: u64 = 0;
const FILE_CURRENT: u64 = 1;
const FILE_END: u64 = 2;
const MAX_WXE_STRING: usize = 4096;
/// Largest value of an environment variable, with its terminator.
const MAX_VARIABLE: usize = 32768;
/// Largest UTF-16 environment block in bytes that a new process may get.
const MAX_ENVIRONMENT: usize = 0x5_0000;
pub(crate) const MAX_WXE_MODULES_PER_PROCESS: usize = 192;
// Win64 dynamic modules use one index in the existing one-page TLS vector.
// Keep launch-time import graphs and PE32 at their existing smaller bound.
#[cfg(target_arch = "x86_64")]
pub(crate) const MAX_WXE_DYNAMIC_MODULES64: usize = 4096 / 8;
// Name lookup uses binary search. Allow the full 16-bit ordinal index range.
pub(crate) const MAX_WXE_SYMBOL_BYTES: usize = 4096;
pub(crate) const MAX_WXE_EXPORTS: usize = u16::MAX as usize + 1;
const MAX_WXE_FORWARD_DEPTH: u32 = 8;
const WXE_DRIVE_C_ROOT: &str = "/System/var/wxe/drive_c";

#[derive(Clone)]
pub struct WxeProcessModuleInit {
    pub name: String,
    pub base: u64,
    pub size: u32,
}

// Keep the exact export addresses of the PE32 runtime mapped at launch.
// The count tracks occupied missing-import slots in its shared process block.
pub(crate) type Pe32Imports = (alloc::sync::Arc<alloc::collections::BTreeMap<String, u32>>, usize);

pub struct WxeProcessInit {
    pub(crate) nt_build: u32,
    pub(crate) language: u16,
    pub(crate) local_d3d11: bool,
    pub(crate) pe32_imports: Option<Pe32Imports>,
    pub(crate) place: background::Place,
    pub pd: u64,
    pub peb_base: u64,
    pub teb_base: u64,
    pub main_stack: (u64, u64),
    pub main_image_base: u64,
    pub command_line_a: u64,
    pub command_line_w: u64,
    pub environment_a: u64,
    pub environment_w: u64,
    /// DOS path of the main image (e.g. `C:\Windows\System32\cmd.exe`).
    pub image_path: String,
    pub app_dir: String,
    /// Library directories of the App-V package, if they are known already.
    pub package_dirs: Option<Vec<String>>,
    /// DLL name and native path of files bound by side-by-side manifests.
    pub assemblies: Vec<(String, String)>,
    pub modules: Vec<WxeProcessModuleInit>,
}

#[derive(Clone)]
struct WxeProcessModule {
    // Mappings stay resident while the loader cannot safely detach dynamic
    // dependency trees. Track explicit references separately from that pin.
    explicit_refs: u32,
    pinned: bool,
    path: String,
    size: u32,
    name: String,
    base: u64,
}

struct WxeProcessState {
    execution_temp: crate::task::loader::windows_temp::ExecutionTemp,
    /// wShowWindow of the STARTUPINFO, if the creator set it.
    startup_show: Option<u8>,
    /// The first thread opens a console window before the program runs.
    new_console: Option<console::Streams>,
    events: console_events::State,
    // Import indices belong to one process and reset on process creation.
    stub_counts: Vec<core::sync::atomic::AtomicU32>,
    nt_build: u32,
    /// Language of the user when the first program started, as a LANGID.
    language: u16,
    local_d3d11: bool,
    /// Distance from the normal priority, see `priority`
    boost: i8,
    /// Control and state mask of PROCESS_POWER_THROTTLING_STATE
    throttling: [u32; 2],
    pe32_imports: Option<Pe32Imports>,
    identity: Option<(u32, u16)>,
    /// First thread of the Windows program that has started this one
    creator: Option<u32>,
    session: u32,
    /// Without a desktop, see `background`
    background: bool,
    /// `RULE_` bits, see `restrict`
    rules: u32,
    console_modes: [u32; 2],
    /// Descriptors opened as CONIN$, see crt::open_console.
    console_inputs: Vec<u32>,
    /// The next unit of the line where the buffer of ReadConsole was full, or
    /// 0: the LF after a CR, or the second half of a surrogate pair.
    console_rest: u16,
    created_filetime: u64,
    pd: u64,
    peb_base: u64,
    teb_base: u64,
    main_stack: (u64, u64),
    main_image_base: u64,
    command_line_a: u64,
    command_line_w: u64,
    environment_a: u64,
    environment_w: u64,
    image_path: String,
    app_dir: String,
    assemblies: Vec<(String, String)>,
    package_dirs: Option<Vec<String>>,
    modules: Vec<WxeProcessModule>,
    ui: ui::Desktop,
    open_files: Vec<Option<sharing::Open>>,
    pool: small_heap::Pool,
    classes: Vec<ui::Class>,
    helper_windows: Vec<Option<ui::HelperWindow>>,
    handles: handles::Handles,
    #[cfg(target_arch = "x86_64")]
    views: Vec<sections::View>,
    #[cfg(target_arch = "x86_64")]
    workers: threads::Workers,
    #[cfg(target_arch = "x86_64")]
    main_guard: alloc::sync::Arc<faults::StackGuard>,
    /// Exception dispatcher of a PE32+ process, looked up at the first fault
    #[cfg(target_arch = "x86_64")]
    exception_entry: u64,
    /// `WxeLibraryCall` of ntdll, looked up at the first call
    #[cfg(target_arch = "x86_64")]
    library_entry: u64,
    find_slots: Vec<Option<files::CrtSearch>>,
    /// Listings of open directory handles, dropped with the handle
    listings: Vec<(u32, files::CrtSearch)>,
    crt_searches: Vec<Option<files::CrtSearch>>,
    accelerators: [Option<(u64, u64)>; 8],
}

static WXE_PROCESSES: Spinlock<Vec<WxeProcessState>> = Spinlock::new(Vec::new());

pub fn register_process(init: WxeProcessInit) {
    let mut modules = Vec::new();
    for module in init.modules.into_iter().take(MAX_WXE_MODULES_PER_PROCESS) {
        modules.push(WxeProcessModule {
            explicit_refs: 0,
            pinned: true,
            name: normalize_module_name(&module.name),
            path: module.name,
            size: module.size,
            base: module.base,
        });
    }

    #[cfg(target_arch = "x86_64")]
    let main_guard = faults::StackGuard::new(init.teb_base, init.main_stack, init.pe32_imports.is_some());
    let execution_temp = Default::default();
    let created_filetime = filetime_now();
    let ui = ui::Desktop::new();
    let stub_counts = if crate::drivers::serial::is_verbose() {
        (0..=trace::SLOTS).map(|_| core::sync::atomic::AtomicU32::new(0)).collect()
    } else {
        Vec::new()
    };
    let mut table = WXE_PROCESSES.lock();
    let previous = table.iter().position(|proc| proc.pd == init.pd).map(|i| table.swap_remove(i));
    table.push(WxeProcessState {
        execution_temp,
        startup_show: None,
        new_console: None,
        events: Default::default(),
        stub_counts,
        nt_build: init.nt_build,
        language: init.language,
        local_d3d11: init.local_d3d11,
        boost: 0,
        throttling: [0; 2],
        pe32_imports: init.pe32_imports,
        identity: None,
        creator: None,
        session: init.place.session,
        background: init.place.background,
        rules: 0,
        console_modes: [0x1f7, 3],
        console_inputs: Vec::new(),
        console_rest: 0,
        created_filetime,
        pd: init.pd,
        peb_base: init.peb_base,
        teb_base: init.teb_base,
        main_stack: init.main_stack,
        main_image_base: init.main_image_base,
        command_line_a: init.command_line_a,
        command_line_w: init.command_line_w,
        environment_a: init.environment_a,
        environment_w: init.environment_w,
        image_path: init.image_path,
        app_dir: init.app_dir,
        assemblies: init.assemblies,
        package_dirs: init.package_dirs,
        ui,
        open_files: Vec::new(),
        pool: small_heap::Pool::default(),
        classes: Vec::new(),
        helper_windows: Vec::new(),
        handles: handles::Handles::default(),
        #[cfg(target_arch = "x86_64")]
        views: Vec::new(),
        #[cfg(target_arch = "x86_64")]
        workers: threads::Workers::default(),
        #[cfg(target_arch = "x86_64")]
        main_guard,
        #[cfg(target_arch = "x86_64")]
        exception_entry: 0,
        #[cfg(target_arch = "x86_64")]
        library_entry: 0,
        find_slots: Vec::new(),
        listings: Vec::new(),
        crt_searches: Vec::new(),
        accelerators: [None; 8],
        modules,
    });
    #[cfg(target_arch = "x86_64")]
    processor::set_programs(table.len());
    drop(table);
    drop(previous);
}

/// Handle of the calling PE32+ process to a child that has not started yet.
#[cfg(target_arch = "x86_64")]
pub(crate) fn open_child(pd: u64, foreign: bool) -> u64 {
    handles::open_child(pd, foreign)
}

/// Place of a window inside a window of another process, for the compositor.
pub(crate) fn embedded_placement(host: u32, out: u64) -> bool {
    ui::peers::placement(host, out)
}

/// Wakes between the native host of a window and the program, for the host.
pub(crate) fn window_news(op: u32, seen: u32, ms: u32) -> u32 {
    ui::host_news::dispatch(op, seen, ms)
}

/// What a program still held when it ended. Closing it can wait for the disk.
struct Remains {
    pd: u64,
    process: Option<WxeProcessState>,
}

/// For the reaper, from threads that must not wait any more.
static REMAINS: Spinlock<Vec<Remains>> = Spinlock::new(Vec::new());

impl Remains {
    fn can_wait(&self) -> bool {
        #[cfg(target_arch = "x86_64")]
        if debugger::owns(self.pd)
            || self.process.as_ref().is_some_and(|p| !p.views.is_empty() || p.handles.has_sections())
        {
            return true;
        }
        self.process.as_ref().is_some_and(|p| p.open_files.iter().any(Option::is_some))
    }

    fn release(self) {
        // Dropping the last section reference can close a VFS descriptor.
        // Some names go with the handles.
        let names = self.process.as_ref().map_or(Vec::new(), |process| sharing::names_to_delete(&process.open_files));
        drop(self.process);
        delete_names(names);
        #[cfg(target_arch = "x86_64")]
        debugger::owner_ended(self.pd);
    }
}

fn delete_names(names: Vec<String>) {
    for name in names {
        let _ = crate::fs::vfs::shm::unlink(&name);
    }
}

/// The last thread of a program closes its files here while it still runs, so
/// that whoever waits for the program finds them closed.
#[cfg(target_arch = "x86_64")]
pub(crate) fn close_files(pd: u64) {
    let (files, views, sections) = {
        let mut table = WXE_PROCESSES.lock();
        let Some(process) = table.iter_mut().find(|proc| proc.pd == pd) else { return };
        (core::mem::take(&mut process.open_files), core::mem::take(&mut process.views),
            process.handles.take_sections())
    };
    let names = sharing::names_to_delete(&files);
    drop((files, views, sections));
    delete_names(names);
    debugger::owner_ended(pd);
}

/// A thread of a program ends itself.
#[cfg(target_arch = "x86_64")]
pub(crate) fn thread_ends(pd: u64, code: u32) {
    handles::record_thread(pd, code);
}

/// Forget a process. Only for callers that may wait.
pub fn cleanup_process(pd: u64) {
    detach_process(pd).release();
}

/// The same for a thread that has ended or recovers from a crash. It never
/// continues after it has waited, and would keep a lock of the file system.
/// So the reaper closes what `close_files` has not closed before.
pub(crate) fn cleanup_ended_process(pd: u64) {
    let remains = detach_process(pd);
    if remains.can_wait() {
        REMAINS.lock().push(remains);
    } else {
        remains.release();
    }
}

/// Only for the reaper, before it gives the address spaces to new processes.
pub(crate) fn release_remains() {
    let remains = core::mem::take(&mut *REMAINS.lock());
    remains.into_iter().for_each(Remains::release);
}

fn detach_process(pd: u64) -> Remains {
    rpc::cleanup(pd);
    activation::cleanup(pd);
    registry_watch::cleanup(pd);
    #[cfg(target_arch = "x86_64")]
    {
        services::cleanup(pd);
        display_driver::cleanup(pd);
        console::cleanup(pd);
        console_events::cleanup(pd);
        pseudo_console::cleanup(pd);
        crate::task::jobs::cleanup(pd);
        debugger::process_ended(pd);
        handles::record_times(pd);
        samples::ended(pd);
    }
    let process = {
        let mut table = WXE_PROCESSES.lock();
        let ended = table.iter().position(|proc| proc.pd == pd).map(|i| table.swap_remove(i));
        #[cfg(target_arch = "x86_64")]
        processor::set_programs(table.len());
        ended
    };
    // After the removal nobody can address the windows of this process.
    ui::peers::finish_process(pd);
    Remains { pd, process }
}

// Keep the first requests and periodic samples for each hot service.
// Synchronous serial output for every file probe can dominate deployment.
fn trace_service(nr: u32, op: u64, size: u64) -> bool {
    use core::sync::atomic::AtomicU32;
    if let Some(index) = trace::poll_index(nr, op, size) {
        let Some(count) = trace::poll(index) else { return false };
        if count > 4 {
            crate::serial_verbose_println!("wxe poll {:#06x} index={} total={}", nr, index, count);
        }
        return true;
    }
    // Keep service counters independent. One message pump can poll TlsGetValue
    // millions of times while another thread creates its first window.
    static COUNTS: [AtomicU32; 0x340] = [const { AtomicU32::new(0) }; 0x340];
    // Rare services stay complete. A program that calls one of them for every
    // frame must not spend its time in the serial port.
    let mut complete = 4;
    match nr {
        // Preserve lifecycle and readiness signals, including integration
        // tests waiting for an application's first blocking message loop.
        libwxeui::REGISTER | libwxeui::REGISTER_W | libwxeui::CREATE_A
        | libwxeui::CREATE_W | libwxeui::CREATE_PROC | libwxeui::DESTROY
        | libwxeui::GET_MESSAGE | libwxeui::TRANSLATE_ACCEL
        | WXE_PRIV_LOAD_LIBRARY_A | WXE_PRIV_LOAD_LIBRARY_W => return true,
        libwxeui::REGISTER..=libwxeui::LAST_SERVICE
        | WXE_PRIV_GET_MODULE_HANDLE_W | WXE_PRIV_GET_MODULE_HANDLE_EX_A
        | WXE_NT_ALLOCATE_VIRTUAL_MEMORY | WXE_NT_PROTECT_VIRTUAL_MEMORY
        | 0x0309 | WXE_PRIV_VIRTUAL_QUERY | WXE_NT_READ_FILE | WXE_NT_WRITE_FILE
        | WXE_NT_CLOSE | WXE_PRIV_GET_PROC_ADDRESS
        | WXE_PRIV_MULTIBYTE_TO_WIDE | WXE_PRIV_WIDE_TO_MULTIBYTE
        | WXE_PRIV_GET_FILE_ATTRIBUTES_A | WXE_PRIV_CREATE_FILE_A
        | WXE_PRIV_GET_FILE_ATTRIBUTES_W | WXE_PRIV_CREATE_FILE_W
        | sections::CREATE | sections::CREATE_A | sections::MAP | sections::UNMAP
        | handles::DUPLICATE | files::CRT_CLOSE
        | WXE_PRIV_GET_FILE_SIZE | WXE_PRIV_GET_FILE_SIZE_EX | WXE_PRIV_SET_FILE_POINTER
        | WXE_PRIV_SET_FILE_POINTER_EX | WXE_PRIV_FIND_FIRST_W | WXE_PRIV_FIND_CLOSE
        | WXE_PRIV_EXPAND_ENV_W | sharing::ranges::LOCK_EX | sharing::ranges::UNLOCK_EX
        | overlapped::READ | overlapped::WRITE | handles::WAIT | handles::WAIT_ALL | waits::WAIT_ANY | waits::WAIT_WORD | waits::WAKE_WORD
        | waits::WAIT_NEWS | waits::TELL
        | handles::QUEUE_CONDITION | handles::WAIT_CONDITION | handles::WAKE_CONDITION
        | handles::WAKE_ALL | handles::SET_EVENT | handles::RESET_EVENT
        | handles::RELEASE_MUTEX | handles::RELEASE_SEMAPHORE
        | handles::TLS_GET | handles::TLS_SET | handles::FLS_SET
        | 0x0290..=0x0293 | 0x0295 | 0x0297 | 0x0299 | 0x029a | 0x029d
        | 0x02a2..=0x02a5 | 0x02a8 | 0x02aa | 0x02b4 | 0x02c3 | 0x02d2 | 0x02d3 => {}
        _ => complete = 256,
    }
    let counter = match nr {
        // The runtime reads the registry and time zones here thousands of
        // times while a large program starts.
        library::FIRST..=library::LAST => trace::library_counter(nr - library::FIRST),
        _ => COUNTS.get(nr as usize),
    };
    let Some(counter) = counter else { return true };
    let interval = if matches!(nr, handles::TLS_GET | 0x0309) { 262144 } else { 4096 };
    let Some(count) = trace::sample_after(counter, complete, interval) else { return false };
    if count > complete {
        crate::serial_verbose_println!("wxe service {:#06x} total={}", nr, count);
    }
    true
}

pub fn dispatch(regs: &mut SyscallRegs) -> u64 {
    if !crate::drivers::serial::is_verbose() {
        #[cfg(target_arch = "x86_64")]
        if samples::active() {
            return durations::measured(regs.rax as u32, || serve(regs));
        }
        return serve(regs);
    }
    let (nr, a1, a2) = (regs.rax as u32, regs.r10, regs.rdx);
    let error = || read_user_u32(last_error_address()).unwrap_or(0);
    let before = error();
    #[cfg(target_arch = "x86_64")]
    let result = durations::measured(nr, || serve(regs));
    #[cfg(not(target_arch = "x86_64"))]
    let result = serve(regs);
    let after = error();
    if after != before && after != 0 {
        trace::refused(nr, a1, a2, after);
    }
    result
}

fn serve(regs: &mut SyscallRegs) -> u64 {
    let nr = regs.rax as u32;
    let a1 = regs.r10;
    let a2 = regs.rdx;
    let a3 = regs.r8;
    let a4 = regs.r9;

    if let Some(pd) = current_process_pd() {
        stalls::enter(pd, nr, a1, a2);
    }

    // Count calls before gating individual lines so summaries remain available.
    if crate::drivers::serial::is_verbose() && !matches!(
        nr,
        WXE_PRIV_HEAP_ALLOC..=WXE_PRIV_HEAP_SIZE
            | WXE_PRIV_MEMCPY..=WXE_PRIV_MEMCMP
            | small_heap::NEXT
            | handles::FLS_GET // Per-allocation CRT lookups can dominate manifest imports.
            | WXE_PRIV_UNRESOLVED_STUB
            | WXE_NT_QUERY_PERFORMANCE_COUNTER
            | WXE_NT_QUERY_SYSTEM_TIME
            | WXE_NT_DELAY_EXECUTION
            | ui::peers::PEERS | 0x02a0 | 0x02db | 0x02c1 // Child and local RPC polls can run once per millisecond.
            | AOS // It asks for the end of its command all the time.
            | 0x02e4 // WinMM writes and drain polls run continuously during playback.
            | 0x02b2 | 0x02b3 // OutputDebugStringA/W already log their payload
            // Translation and procedure lookup run for each dispatched message.
            // Keep window registration, creation and destruction in the trace.
            | libwxeui::TRY_MESSAGE | libwxeui::TRANSLATE | libwxeui::PROCEDURE
    ) && !(nr == handles::WAIT && a2 == 0) && !(nr == 0x02c2 && a1 == 8) && trace_service(nr, a1, a2)
        && crate::boot::WXE_TRACE.load(core::sync::atomic::Ordering::Relaxed)
    {
        crate::serial_verbose_println!(
            "wxe svc {:#06x} rip={:#x} a1={:#x} a2={:#x} a3={:#x} a4={:#x}",
            nr,
            regs.rip,
            a1,
            a2,
            a3,
            a4
        );
    }

    match nr {
        library::FIRST..=library::LAST => return library::call(regs),
        libwxeui::REGISTER..=libwxeui::LAST_SERVICE => return ui::dispatch(nr, regs),
        sharing::ranges::LOCK..=sharing::ranges::UNLOCK_EX => return sharing::ranges::dispatch(regs, nr),
        overlapped::READ | overlapped::WRITE => {
            return overlapped::transfer(regs, nr == overlapped::WRITE);
        }
        0x02ca => return overlapped::flush(a1),
        overlapped::RESULT => return overlapped::result(a1, a2, a3, a4 as u32 != 0),
        0x030d => {
            let result = if super::syscall_capability_allowed(super::SYS_PIPE2) {
                match a1 {
                    21..=23 => mailslot::command(a1, a2, a3, a4),
                    15 if mailslot::lookup(a2).is_some() => Ok(1), // Synchronous ReadFile / WriteFile
                    _ => named_pipe::command(a1, a2, a3, a4),
                }
            } else {
                Err(5)
            };
            // PE32 programs only get the lower half of the result.
            if matches!((a1, &result), (9 | 12, Ok(value)) if value >> 33 & 1 != 0) {
                write_user_u32(last_error_address(), 234); // ERROR_MORE_DATA
            }
            return result.unwrap_or_else(|error| {
                write_user_u32(last_error_address(), error);
                0
            });
        }
        0x02a1 => return net::lookup(a1, a2, a3),
        0x0306 => return net::inet(a1, a2, a3),
        0x030a => return files::final_path(a1, a2, a3 as u32, a4 as u32).unwrap_or_else(|error| {
            write_user_u32(last_error_address(), error);
            0
        }),
        0x030b => return if crate::fs::vfs::stat(WXE_DRIVE_C_ROOT).is_ok() { 1 << 2 } else { 0 },
        0x0309 => return crate::task::scheduler::yield_to_ready() as u64,
        0x02ad => return net::start_http(a1 as u32, a2 as u32),
        0x0320 => return match a2 {
            1 => open_file::open(a1),
            2 => driver_setup::install(a1),
            _ => net::open_page(a1),
        },
        small_heap::NEXT => return small_heap::next(a1),
        object_security::SERVICE => return object_security::command(a1, a2, a3, a4).unwrap_or_else(|error| {
            write_user_u32(last_error_address(), error);
            0
        }),
        #[cfg(target_arch = "x86_64")]
        power::SERVICE => return power::dispatch(a1, a2, a3).unwrap_or_else(|error| {
            write_user_u32(last_error_address(), error);
            0
        }),
        0x0301 => return tools::scheduled_tasks(a1),
        0x0324 => return tools::run("wxe install-powershell"),
        #[cfg(target_arch = "x86_64")]
        elevate::CALL => return elevate::dispatch(a1, a2, a3 as u32),
        AOS => {
            let folder = || {
                let mut buf = [0u8; 512];
                let n = crate::task::scheduler::current_thread_cwd(&mut buf);
                core::str::from_utf8(&buf[..n]).unwrap_or("/").into()
            };
            return super::handlers::commands::dispatch(a1, a2, a3, folder).unwrap_or_else(|error| -(error as i64) as u64);
        }
        #[cfg(target_arch = "x86_64")]
        0x0304 | 0x0305 => {
            let process = nr == 0x0304;
            let expected = if process { u64::MAX } else { u64::MAX - 1 };
            let user = stack_arg(regs, 5).unwrap_or(0);
            let times = if a1 == expected {
                crate::task::scheduler::windows_cpu_times(process)
                    .map(|(created, kernel, cpu)| [created, kernel, cpu, 0]).ok_or(6)
            } else if process {
                handles::process_times(a1)
            } else {
                Err(6) // ERROR_INVALID_HANDLE
            };
            let error = if let Err(code) = times {
                code
            } else if [a2, a3, a4, user].contains(&0) {
                87 // ERROR_INVALID_PARAMETER
            } else if let Ok([created, kernel, cpu, ended]) = times {
                let hz = crate::arch::hal::timer_frequency_hz().max(1);
                let created_ms = crate::time::unix_ms_at_boot_ms(created * 1000 / hz);
                let stamp = (created_ms + UNIX_TO_WINDOWS_EPOCH_SECS * 1000) * (WINDOWS_TICK_HZ / 1000);
                if write_user_u64(a2, stamp) && write_user_u64(a3, ended)
                    && write_user_u64(a4, kernel * WINDOWS_TICK_HZ / hz)
                    && write_user_u64(user, cpu * WINDOWS_TICK_HZ / hz)
                {
                    return 1;
                }
                998 // ERROR_NOACCESS
            } else {
                6
            };
            write_user_u32(last_error_address(), error);
            return 0;
        }
        // Fixed user-mode MSI transaction worker. Both ends must be pipes
        // owned by this process. No caller-supplied path, arguments or UID.
        0x0303 => {
            if ![super::SYS_SPAWN, super::SYS_PIPE2, super::SYS_OPEN, super::SYS_READ,
                super::SYS_WRITE, super::SYS_MKDIR, super::SYS_UNLINK]
                .iter().all(|&nr| super::syscall_capability_allowed(nr))
            {
                return 0;
            }
            let Some(files) = crate::task::scheduler::InheritedFiles::pipe_pair(a1 as u32, a2 as u32)
            else { return 0 };
            return net::start_helper("wxe --msi-pipe", files);
        }
        0x0302 => {
            if !super::syscall_capability_allowed(super::SYS_SPAWN)
                || !super::syscall_capability_allowed(super::SYS_PIPE2)
            {
                return 0;
            }
            let Some(files) = crate::task::scheduler::InheritedFiles::pipe_pair(a1 as u32, a2 as u32)
            else { return 0 };
            return net::start_helper("wxe --license-pipe", files);
        }
        // Only the read-only native network queries cross this bridge.
        0x02ae => {
            if a1 == net::TCP_TABLE {
                return net::tcp_table(a2, a3);
            }
            if matches!(a1, 0 | 5 | 7 | 9) && super::syscall_capability_allowed(super::SYS_NET_CONFIG) {
                return super::handlers::sys_net_config(a1 as u32, a2) as u64;
            }
            return u32::MAX as u64;
        }
        0x02a5 => return super::handlers::sys_kbd_get_layout() as u64,
        0x0322 => return child_language() as u64,
        ui::peers::PEERS => return ui::peers::dispatch(a1, a2, a3, a4),
        secrets::KEY => return secrets::key(a1, a2 as u32).err().unwrap_or(0) as u64,
        #[cfg(target_arch = "x86_64")]
        0x0314 => return crate::arch::x86::smbios::copy_raw(a1, a2 as u32) as u64,
        #[cfg(target_arch = "x86_64")]
        #[cfg(target_arch = "x86_64")]
        0x0311 => return handles::object_info(a1, a2),
        ASSEMBLY_FILE => return assembly_file(a1, a2, a3 as u32) as u64,
        0x0312 => return activation::dispatch(a1 as u32, a2, a3 as u32) as u64,
        #[cfg(target_arch = "x86_64")]
        0x0310 => {
            if !super::syscall_capability_allowed(super::SYS_STAT) {
                return 5;
            }
            return files::named_principal(a1, a2, a3).err().unwrap_or(0) as u64;
        }
        // The WXE caller's effective anyOS principal, in one PE32-sized
        // word. Keep the success bit separate, since uid/gid zero is valid.
        0x02aa => {
            let uid = super::handlers::sys_getuid();
            let gid = super::handlers::sys_getgid();
            return write_user_u32(a1, uid | (gid << 16)) as u64;
        }
        // Query-only token membership. No caller-supplied identity.
        0x02ab if a1 == 0 && a2 as u32 == 0x80000101 => {
            let uid = super::handlers::sys_getuid() as u16;
            return (security::authenticated(uid) || crate::task::users::windows_setup::installer(uid)) as u64;
        }
        // Whether an account manages this computer, for what its token tells.
        // Installers may ask for others, everybody else for the own account.
        0x02ab if a2 as u32 == 0x80000103 => {
            let own = super::handlers::sys_getuid() as u16;
            return (a1 >= 1000 && a1 <= u16::MAX as u64
                && (a1 == own as u64 || crate::task::users::windows_setup::installer(own))
                && crate::task::users::lookup_uid(a1 as u16)
                    .is_some_and(|user| super::handlers::authorization::administrator(user.uid, user.gid))) as u64;
        }
        // The interactive session for the WTS functions: its number, the
        // user's primary identity, then name, NUL and directory domain.
        0x02ab if a2 as u32 == 0x80000102 => {
            let session = super::handlers::sys_desktop_session(0);
            if session == 0 { return 0; }
            let Some(user) = crate::task::users::lookup_uid(session as u16) else { return 0; };
            let mut value = alloc::vec::Vec::new();
            value.extend_from_slice(&(session >> 16).to_le_bytes());
            value.extend_from_slice(&(user.uid as u32 | (user.gid as u32) << 16).to_le_bytes());
            value.extend_from_slice(user.username_str().as_bytes());
            value.push(0);
            value.extend_from_slice(user.directory_domain().unwrap_or("").as_bytes());
            value.push(0);
            return super::handlers::helpers::copy_to_user_bytes(a1, &value, 264) as u64;
        }
        // Return only the effective principal's local name, never a
        // caller-selected account. Win32 spelling and sizing stay in WXE.
        // Extended identity for GetUserNameExW. The domain comes only from
        // the administrator-provisioned account bound to the effective UID.
        0x02ab if a2 as u32 == 0x80000100 => {
            let uid = super::handlers::sys_getuid() as u16;
            let Some(user) = crate::task::users::lookup_uid(uid) else { return 0; };
            let Some(domain) = user.directory_domain() else { return 0; };
            let value = alloc::format!("{}\0{}", user.username_str(), domain);
            return if super::handlers::helpers::copy_to_user_bytes(a1, value.as_bytes(), 256) {
                value.len() as u64
            } else { 0 };
        }
        0x02ab => return super::handlers::sys_getusername(
            super::handlers::sys_getuid(), a1, a2 as u32,
        ) as u64,
        0x02ac => return super::handlers::sys_get_hostname(a1, a2 as u32) as u64,
        0x02a6 if super::syscall_capability_allowed(super::SYS_PIPE_BYTES_AVAILABLE) => {
            return files::peek_pipe(a1, a2, a3 as u32).unwrap_or(u32::MAX) as u64;
        }
        0x02a2 => return resources::find(a1, a2, a3, a4, 0).unwrap_or(0),
        // FindResourceExW supplies [output length, input LANGID].
        0x030e => {
            return a4.checked_add(4).and_then(read_user_u16)
                .and_then(|lang| resources::find(a1, a2, a3, a4, lang))
                .unwrap_or(0);
        }
        // The WXE runtime owns Windows handle semantics. Reuse the native
        // pipe and descriptor table, including their close-on-exec flags.
        0x02a3 if super::syscall_capability_allowed(super::SYS_PIPE2) => {
            return super::handlers::sys_pipe2(a1, a2 as u32 & 0x10) as u64;
        }
        0x02a4 if matches!(a2, 3..=5) && super::syscall_capability_allowed(super::SYS_FCNTL) => {
            return sharing::completion(a1, a2, a3).err().unwrap_or(0) as u64;
        }
        0x02a4 if matches!(a2, 1 | 2) && super::syscall_capability_allowed(super::SYS_FCNTL) => {
            #[cfg(target_arch = "x86_64")]
            if let Some(value) = handles::inheritance_flags(a1, a2, a3) {
                return value;
            }
            // An unknown Win64 object must never alias a low-numbered fd.
            if a1 > u32::MAX as u64 {
                return u32::MAX as u64;
            }
            return super::handlers::sys_fcntl(a1 as u32, a2 as u32, a3 as u32) as u64;
        }
        WXE_PRIV_GET_MODULE_HANDLE_EX_A | WXE_PRIV_GET_MODULE_HANDLE_EX_W => {
            return module_handle_ex(a1 as u32, a2, a3, nr == WXE_PRIV_GET_MODULE_HANDLE_EX_W);
        }
        WXE_PRIV_GET_MODULE_HANDLE_A => return wxe_get_module_handle(a1, false),
        WXE_PRIV_GET_MODULE_HANDLE_W => return wxe_get_module_handle(a1, true),
        WXE_PRIV_GET_PROC_ADDRESS => return wxe_get_proc_address(a1, a2),
        WXE_PRIV_LOAD_LIBRARY_A | WXE_PRIV_LOAD_LIBRARY_W => {
            return wxe_load_library(a1, nr == WXE_PRIV_LOAD_LIBRARY_W, a3, a4);
        }
        #[cfg(target_arch = "x86_64")]
        WXE_PRIV_PLUGIN_STARTED if a2 != 0 => {
            threads::library_ready(a1);
            return 1;
        }
        WXE_PRIV_PLUGIN_STARTED => return plugin_failure(a1),
        #[cfg(target_arch = "x86_64")]
        unload32::SERVICE => return unload32::call(a1, a2),
        0x02ef => {
            use crate::task::scheduler::affinity::{access, Target};
            return match a1 {
                0 => access(Target::Process, None),
                1 => access(Target::Process, Some(a2)),
                2 => access(Target::Thread, Some(a2)),
                #[cfg(target_arch = "x86_64")]
                3 => return threads::set_affinity(a3, a2),
                _ => return 0,
            }.unwrap_or(0);
        }
        // WinMM playback shares the native per-process queue. Expose only
        // playback, never master gain or another application's stream. The
        // microphone gives sound after the desktop user has allowed it.
        0x02e4 => {
            if !super::syscall_capability_allowed(super::SYS_AUDIO_CTL)
                || !super::syscall_capability_allowed(super::SYS_AUDIO_WRITE)
            {
                return u32::MAX as u64;
            }
            return match a1 {
                0 | 4 | 5 => super::handlers::sys_audio_ctl(a1 as u32, 0, 0),
                1 if a3 <= 16384 && a3 % 4 == 0 => super::handlers::sys_audio_write(a2, a3 as u32),
                #[cfg(target_arch = "x86_64")]
                10 => super::handlers::capture::microphone_present() as u32,
                #[cfg(target_arch = "x86_64")]
                11..=13 => super::handlers::capture::control(a1 as u32, a2, a3 as u32),
                // The sound of the system
                #[cfg(target_arch = "x86_64")]
                14..=16 => super::handlers::capture::control(a1 as u32 + 15, a2, a3 as u32),
                _ => u32::MAX,
            } as u64;
        }
        0x02fe => return release_module(a1),
        WXE_PRIV_CREATE_FILE_A => return wxe_create_file(regs, a1, a2, false),
        WXE_PRIV_CREATE_FILE_W => return wxe_create_file(regs, a1, a2, true),
        #[cfg(target_arch = "x86_64")]
        0x029e => {
            let Some((kernel, user)) = crate::task::scheduler::current_cpu_times() else {
                return 0;
            };
            let hz = crate::arch::hal::timer_frequency_hz().max(1);
            return (write_user_u64(a1, kernel * WINDOWS_TICK_HZ / hz)
                && write_user_u64(a2, user * WINDOWS_TICK_HZ / hz)) as u64;
        }
        #[cfg(target_arch = "x86_64")]
        0x029f => return spawn_child(a1, a2, a3 as u32, a4, None),
        #[cfg(target_arch = "x86_64")]
        0x030c => {
            if a1 > u32::MAX as u64 || !super::syscall_capability_allowed(super::SYS_KILL) {
                return 0;
            }
            // TID zero is reserved for capability discovery by SetInformationJobObject.
            if a1 == 0 { return 2; }
            return crate::task::scheduler::terminate_windows_child(a1 as u32, a2 as u32) as u64;
        }
        #[cfg(target_arch = "x86_64")]
        priority::CLASS => {
            // 32-bit programs hand over the pseudo handle without its upper half.
            let narrow = crate::task::scheduler::current_thread_abi() == crate::task::abi::AbiPersonality::WindowsI386;
            let handle = if narrow && a1 == 0xffff_ffff { NT_CURRENT_PROCESS } else { a1 };
            return match a3 {
                0 => priority::class(handle, a2 as u32),
                _ => priority::throttling(handle, a2, a3 == 2),
            };
        }
        // WxePollIdle(0, NULL) reports the caller's first empty message
        // wait. Windowless GUI threads never poll a native surface.
        #[cfg(target_arch = "x86_64")]
        0x02db if a1 == 0 && a2 == 0 => {
            let Some(pd) = current_process_pd() else { return 0 };
            if let Some(process) = WXE_PROCESSES.lock().iter_mut().find(|p| p.pd == pd) {
                process.ui.input_idle = true;
                return 3;
            }
            return 0;
        }
        // The same for a process handle, whose process need not be a child.
        #[cfg(target_arch = "x86_64")]
        0x02db if a3 == 1 => return handles::input_idle(a1),
        #[cfg(target_arch = "x86_64")]
        0x02a0 | 0x02db => {
            // Validate parentage before consulting UI state. Never hold the
            // process table lock across a scheduler call.
            let release = nr == 0x02a0 && a3 != 0;
            let state = crate::task::scheduler::poll_windows_child(a1 as u32, release)
                .or_else(|| faults::child_code(a1 as u32).map(Some));
            return match state {
                Some(Some(code)) if release || write_user_u32(a2, code) => {
                    faults::forget_child(a1 as u32);
                    1
                }
                Some(None) if nr == 0x02db => {
                    let idle = WXE_PROCESSES.lock().iter().any(|p| {
                        p.identity.is_some_and(|(pid, _)| pid == a1 as u32) && p.ui.input_idle
                    });
                    if idle { 3 } else { 2 }
                }
                Some(None) => 2,
                _ => 0,
            };
        }
        0x0296 => {
            let ms = crate::time::wall_clock_unix_ms();
            let mut timeb = [0u8; 16]; // _timeb64 in UTC, no daylight adjustment
            timeb[..8].copy_from_slice(&(ms / 1000).to_le_bytes());
            timeb[8..10].copy_from_slice(&((ms % 1000) as u16).to_le_bytes());
            return if crate::syscall::handlers::helpers::copy_to_user_bytes(a1, &timeb, 16) {
                0
            } else {
                22 // EINVAL
            };
        }
        // WXE callers handle partial requests in the user runtime. Use
        // the same bounded, hardware-backed path as SYS_RANDOM_STRONG.
        0x02af if super::syscall_capability_allowed(super::SYS_RANDOM_STRONG) => {
            return super::handlers::sys_random_impl(a1, a2 as u32, true) as u64;
        }
        // Expose the aggregate capacities in KiB, never firmware pointers
        // or DIMM identifiers. The PE runtime owns Win32 error semantics.
        // Windows answers restricted processes as well: the reply holds sums
        // and the caller's own counters, nothing about another process.
        0x02b0 => {
            // A distinct request size selects current-process counters. No
            // process ID or foreign page directory can be supplied here.
            if matches!(a2, 72 | 80) {
                let Some(pd) = crate::task::scheduler::current_thread_page_directory() else { return 0 };
                let resident = crate::task::scheduler::current_address_space_pages() * 4096;
                let Some((faults, peak, private, peak_private)) =
                    crate::memory::vma::reservation::usage(pd, resident) else { return 0 };
                // anyOS does not charge paged/nonpaged kernel pool quotas.
                let mut counters = [0u8; 80];
                for (offset, value) in [(0, a2 | ((faults as u64) << 32)), (8, peak),
                    (16, resident), (56, private), (64, peak_private), (72, private)] {
                    counters[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
                }
                return super::handlers::helpers::copy_to_user_bytes(a1, &counters[..a2 as usize], a2 as usize) as u64;
            }
            let installed = crate::boot_info::installed_memory_kib().unwrap_or(0);
            let managed = crate::memory::physical::total_frames() as u64 * 4;
            let mut size = [0u8; 40];
            size[..8].copy_from_slice(&installed.to_le_bytes());
            size[8..16].copy_from_slice(&managed.to_le_bytes());
            // Preserve the original two-field capacity query for old PE runtimes.
            let len = if a2 == 40 {
                let free = (crate::memory::physical::free_frames() as u64 * 4).min(managed);
                let used = crate::task::scheduler::current_address_space_pages() * 4;
                let load = (managed - free) * 100 / managed.max(1);
                size[16..24].copy_from_slice(&free.to_le_bytes());
                size[24..32].copy_from_slice(&used.to_le_bytes());
                size[32..].copy_from_slice(&load.to_le_bytes());
                size.len()
            } else {
                16
            };
            return super::handlers::helpers::copy_to_user_bytes(a1, &size[..len], len) as u64;
        }
        0x029d => {
            // CoCreateGuid returns an HRESULT. Use only a hardware-backed
            // entropy source for a version 4 GUID. Data3 is little-endian.
            let mut guid = [0u8; 16];
            if crate::crypto::random::fill_from_rng(&mut guid) != guid.len() {
                return 0x8007_001f; // HRESULT_FROM_WIN32(ERROR_GEN_FAILURE)
            }
            guid[7] = (guid[7] & 0x0f) | 0x40;
            guid[8] = (guid[8] & 0x3f) | 0x80;
            return if crate::syscall::handlers::helpers::copy_to_user_bytes(a1, &guid, 16) {
                0
            } else {
                0x8000_4003 // E_POINTER
            };
        }
        0x0297..=0x029b | 0x02a8..=0x02a9 | 0x02b4 | 0x02d0..=0x02d1 | 0x02d3 | 0x02d5..=0x02d6 | 0x02da | 0x02e2 => {
            let result = match nr {
                0x02e2 => files::device_control(regs, a1, a2 as u32, a3, a4 as u32),
                0x0297 => files::create_directory(a1),
                0x02da => files::symbolic_link(a1, a2, a3 as u32),
                0x02d3 => files::hard_link(a1, a2, a3),
                0x02d5 | 0x02d6 => files::set_attributes(a1, a2 as u32, nr == 0x02d6),
                0x0298 => files::temp_path(a1 as u32, a2),
                0x0299 => files::temp_file(a1, a2, a3 as u32, a4),
                0x029a => files::delete_file(a1),
                0x02b4 => files::remove_directory(a1),
                0x02a8 => files::move_file(a1, a2, a3 as u32),
                0x02d0 | 0x02d1 => stack_arg(regs, 5).ok_or(87u32).and_then(|total| {
                    files::disk_clusters(a1, nr == 0x02d1, [a2, a3, a4, total])
                }),
                0x02a9 => files::disk_space(a1, a2, a3, a4),
                _ => files::replace_file(a1, a2, a3, a4 as u32),
            };
            return result.unwrap_or_else(|error| {
                write_user_u32(last_error_address(), error);
                0
            });
        }
        #[cfg(target_arch = "x86_64")]
        0x030f => {
            use crate::arch::x86::power;
            let count = (crate::arch::hal::cpu_count() as usize).clamp(1, 64);
            let len = match a1 as u32 {
                11 => count * 24, // ProcessorInformation
                12 => 16,         // SystemPowerInformation
                _ => return 0xc00000bb, // STATUS_NOT_SUPPORTED
            };
            if a2 != 0 || a3 as u32 != 0 {
                return 0xc000000d; // STATUS_INVALID_PARAMETER
            }
            if (stack_arg(regs, 5).unwrap_or(0) as u32) < len as u32 {
                return 0xc0000023; // STATUS_BUFFER_TOO_SMALL
            }
            if a1 as u32 == 12 {
                use crate::task::scheduler::{per_cpu_idle_ticks, per_cpu_total_ticks};
                use core::sync::atomic::{AtomicU64, Ordering};
                // Sample over at least 50 ticks per CPU. Up to the first
                // sample, use the idle fraction since boot.
                static SAMPLE: AtomicU64 = AtomicU64::new(0);
                static IDLE: AtomicU64 = AtomicU64::new(0);
                let mut total = 0u32;
                let mut idle = 0u32;
                for cpu in 0..count {
                    total = total.wrapping_add(per_cpu_total_ticks(cpu));
                    idle = idle.wrapping_add(per_cpu_idle_ticks(cpu));
                }
                let old = SAMPLE.load(Ordering::Relaxed);
                let elapsed = total.wrapping_sub((old >> 32) as u32);
                if elapsed >= count as u32 * 50 && elapsed < 0x80000000 {
                    let sample = ((total as u64) << 32) | idle as u64;
                    if SAMPLE.compare_exchange(old, sample, Ordering::Relaxed, Ordering::Relaxed).is_ok() {
                        let percent = idle.wrapping_sub(old as u32) as u64 * 100 / elapsed as u64;
                        IDLE.store(percent.min(100), Ordering::Relaxed);
                    }
                }
                // No automatic suspend timer or thermal-zone control in WXE.
                let mut row = [0u8; 16];
                row[4] = IDLE.load(Ordering::Relaxed) as u8;
                row[12] = 2; // PO_TZ_INVALID_MODE
                return if crate::syscall::handlers::helpers::copy_to_user_bytes(a4, &row, len) {
                    0
                } else {
                    0xc0000005
                };
            }
            let mut rows = [0u8; 64 * 24];
            // Virtual processors do not name their clock. The time stamp counter
            // runs at the nominal one.
            let max = match power::max_frequency_mhz() {
                0 => (crate::arch::x86::pit::tsc_hz() / 1_000_000) as u32,
                mhz => mhz,
            };
            for (cpu, row) in rows[..len].chunks_exact_mut(24).enumerate() {
                // Leave unavailable frequency samples and current idle
                // state at zero. No per-guest throttle cap is applied.
                let fields = [
                    cpu as u32, max, power::per_cpu_frequency_mhz(cpu),
                    max, power::max_cstate(), 0,
                ];
                for (field, value) in row.chunks_exact_mut(4).zip(fields) {
                    field.copy_from_slice(&value.to_le_bytes());
                }
            }
            return if crate::syscall::handlers::helpers::copy_to_user_bytes(a4, &rows[..len], len) {
                0
            } else {
                0xc0000005 // STATUS_ACCESS_VIOLATION
            };
        }
        0x02e0 | 0x02e1 => {
            let version = if nr == 0x02e0 { 1 } else { a1 as u32 };
            #[cfg(target_arch = "x86_64")]
            let profile = crate::arch::x86::acpi_pm::get_fadt()
                .map_or(0, |table| table.preferred_pm_profile);
            #[cfg(not(target_arch = "x86_64"))]
            let profile = 0u8;
            return match (version, profile) {
                (1, 8) => 2, // V1 represents a tablet as a mobile system.
                (1 | 2, 1..=8) => profile as u64,
                (1 | 2, _) => 1, // No battery device is exposed to WXE yet.
                _ => 0,
            };
        }
        0x02b1 => return files::drive_type(a1, a2 != 0),
        // Debugger output is independent of the application's standard
        // streams. A redirected pipe may contain a private child protocol.
        0x02c3 => return atoms::dispatch(a1, a2, a3, a4),
        0x02c4 => {
            if !super::syscall_capability_allowed(super::SYS_STAT) {
                return 5; // ERROR_ACCESS_DENIED
            }
            return sharing::restart_list(a1, a2, a3, a4).err().unwrap_or(0) as u64;
        }
        0x02c1 => return rpc::dispatch(a1 as u32, a2, a3, a4).err().unwrap_or(0) as u64,
        0x02c2 if a1 == 1 => return security::service_mask(a2, a3, a4).err().unwrap_or(0) as u64,
        #[cfg(target_arch = "x86_64")]
        0x02c2 => return services::dispatch(a1 as u32, a2, a3, a4).err().unwrap_or(0) as u64,
        0x02b2 | 0x02b3 => {
            if a1 != 0 && crate::drivers::serial::is_verbose() {
                if nr == 0x02b3 {
                    if let Some(text) = read_user_utf16_z(a1, MAX_WXE_STRING) {
                        crate::drivers::serial::write_bytes(text.as_bytes());
                    }
                } else if let Some(bytes) = files::terminated(a1, MAX_WXE_STRING, false) {
                    crate::drivers::serial::write_bytes(&bytes[..bytes.len() - 1]);
                }
            }
            #[cfg(target_arch = "x86_64")]
            if a1 != 0 && debugger::active() {
                let units = if nr == 0x02b3 {
                    read_user_utf16_z(a1, MAX_WXE_STRING).map(|text| text.encode_utf16().count())
                } else {
                    files::terminated(a1, MAX_WXE_STRING, false).map(|text| text.len() - 1)
                };
                if let Some(units) = units {
                    debugger::output(a1, units, nr == 0x02b3);
                }
            }
            return 0;
        }
        0x02d9 if a1 == 0 => return crt::environment_block(a2, a3),
        0x02d9 => return crt::expand_profile(a1, a2, a3 as u32, a4 != 0).unwrap_or_else(|error| {
            write_user_u32(last_error_address(), error);
            0
        }),
        0x02d8 => return files::restricted_directory(a1, a2, a3).unwrap_or_else(|error| {
            write_user_u32(last_error_address(), error);
            0
        }),
        0x0290 if named_pipe::lookup(a1).is_some() || mailslot::lookup(a1).is_some() => return 3,
        0x0290 => {
            // FILE_TYPE_UNKNOWN stands for both, the error tells them apart.
            let kind = files::file_type(a1);
            if !matches!(kind, Some(1..)) {
                write_user_u32(last_error_address(), if kind.is_some() { 0 } else { 6 });
            }
            return kind.unwrap_or(0);
        }
        0x02d4 => return files::volume_information(regs, a1, a2, a3 as u32, a4).unwrap_or_else(|error| {
            write_user_u32(last_error_address(), error);
            0
        }),
        0x02d2 => return files::handle_info_ex(a1, a2 as u32, a3, a4 as u32).unwrap_or_else(|error| {
            write_user_u32(last_error_address(), error);
            0
        }),
        files::LIST_DIRECTORY => return files::list_directory(a1, a2, a3, a4).unwrap_or_else(|error| {
            write_user_u32(last_error_address(), error);
            0
        }),
        files::SYSTEM_TIMES => return files::system_times(a1),
        0x0313 => return files::set_handle_info(a1, a2 as u32, a3, a4 as u32).unwrap_or_else(|error| {
            write_user_u32(last_error_address(), error);
            0
        }),
        0x02d7 => return files::set_file_time(a1, a2, a3, a4).unwrap_or_else(|error| {
            write_user_u32(last_error_address(), error);
            0
        }),
        0x0291 => return files::handle_info(a1, a2).unwrap_or(0),
        0x0292 => return files::attributes_ex(a1, a2 as u32, a3).unwrap_or_else(|error| {
            write_user_u32(last_error_address(), error);
            0
        }),
        0x0293 => return crt::path_name(a1, a2 as u32, a3, a4, false).unwrap_or(0),
        0x0294 => return crt::path_name(a1, a3 as u32, a2, 0, true).unwrap_or_else(|| {
            write_user_u32(last_error_address(), 2); // ERROR_FILE_NOT_FOUND
            0
        }),
        WXE_PRIV_GET_FILE_ATTRIBUTES_A => return wxe_get_file_attributes(a1, false),
        WXE_PRIV_GET_FILE_ATTRIBUTES_W => return wxe_get_file_attributes(a1, true),
        WXE_PRIV_GET_FILE_SIZE_EX => return files::file_size(a1, a2, true).unwrap_or(0),
        #[cfg(target_arch = "x86_64")]
        sections::CREATE | sections::CREATE_A | sections::OPEN | sections::OPEN_A => {
            return sections::open(regs, nr).unwrap_or_else(|error| {
                write_user_u32(last_error_address(), error);
                0
            });
        }
        #[cfg(target_arch = "x86_64")]
        sections::MAP => return sections::map(regs, 0).unwrap_or(0),
        #[cfg(target_arch = "x86_64")]
        sections::MAP_AT => return sections::map(regs, stack_arg(regs, 6).unwrap_or(1)).unwrap_or(0),
        #[cfg(target_arch = "x86_64")]
        0x02f5 => return sections::flush(a1, a2, false),
        #[cfg(target_arch = "x86_64")]
        sections::UNMAP => return sections::flush(a1, 0, true),
        files::CRT_OPEN_HANDLE..=files::CRT_FSTAT64 => {
            return files::crt_descriptor(nr, a1, a2).unwrap_or(u64::MAX);
        }
        WXE_PRIV_GET_FILE_SIZE => return files::file_size(a1, a2, false).unwrap_or(u32::MAX as u64),
        WXE_PRIV_SET_END_OF_FILE => return files::set_end(a1, None).unwrap_or_else(|error| {
            write_user_u32(last_error_address(), error);
            0
        }),
        files::CRT_FIND_FIRST..=files::CRT_FIND_CLOSE => {
            return files::crt_find(nr, a1, a2).unwrap_or(INVALID_HANDLE_VALUE);
        }
        WXE_PRIV_FIND_FIRST_W => return files::find_first(a1, a2).inspect(|_| {
            trace::answered("search", &read_wxe_string(a1, true).unwrap_or_default(), 0);
        }).unwrap_or_else(|error| {
            trace::answered("search", &read_wxe_string(a1, true).unwrap_or_default(), error);
            write_user_u32(last_error_address(), error);
            INVALID_HANDLE_VALUE
        }),
        0x0295 => return files::find_next(a1, a2).unwrap_or_else(|| {
            write_user_u32(last_error_address(), 6); // ERROR_INVALID_HANDLE
            0
        }),
        WXE_PRIV_FIND_CLOSE => return files::find_close(a1).unwrap_or_else(|| {
            write_user_u32(last_error_address(), 6); // ERROR_INVALID_HANDLE
            0
        }),
        WXE_PRIV_MULTIBYTE_TO_WIDE => return files::convert(regs, true).unwrap_or(0),
        WXE_PRIV_WIDE_TO_MULTIBYTE => return files::convert(regs, false).unwrap_or(0),
        WXE_PRIV_IS_TEXT_UNICODE => return files::is_unicode(a1, a2 as u32, a3).unwrap_or(0),
        WXE_PRIV_MESSAGE_BOX_A | WXE_PRIV_MESSAGE_BOX_W => {
            return message_box(a1, a2, a3, a4 as u32, nr == WXE_PRIV_MESSAGE_BOX_W);
        }
        WXE_PRIV_SET_FILE_POINTER => {
            return files::seek(a1, a2, a3, a4, false).unwrap_or_else(|| {
                write_user_u32(last_error_address(), 87);
                u32::MAX as u64
            });
        }
        WXE_PRIV_SET_FILE_POINTER_EX => return files::seek(a1, a2, a3, a4, true).unwrap_or(0),
        WXE_PRIV_HEAP_ALLOC => return crt::wxe_heap_alloc(a1),
        WXE_PRIV_HEAP_FREE => return crt::wxe_heap_free(a1),
        WXE_PRIV_HEAP_REALLOC => return crt::wxe_heap_realloc(a1, a2),
        WXE_PRIV_HEAP_SIZE => return crt::wxe_heap_size(a1),
        WXE_PRIV_CONSOLE_WRITE_W => return crt::wxe_console_write_w(a1, a2, a3, a4),
        WXE_PRIV_CONSOLE_READ_W => return crt::wxe_console_read_w(a1, a2, a3, a4),
        WXE_PRIV_CONSOLE_WRITE_A => return crt::wxe_console_write_a(a1, a2, a3, a4),
        WXE_PRIV_GET_CONSOLE_SCREEN_INFO => return crt::wxe_get_console_screen_info(a1, a2),
        WXE_PRIV_CONSOLE_GET_MODE => return crt::console_get_mode(a1, a2),
        WXE_PRIV_CONSOLE_SET_MODE => return crt::console_set_mode(a1, a2),
        WXE_PRIV_CONSOLE_INPUT_EVENTS => return crt::console_input_events(a1, a2),
        WXE_PRIV_CONSOLE_OPEN => return console::open(),
        WXE_PRIV_CONSOLE_CLOSE => return console::close(),
        WXE_PRIV_CONSOLE_KEYS => return console::keys(a1 as u32 != 0),
        #[cfg(target_arch = "x86_64")]
        0x0342 => return pseudo_console::dispatch(a1 as u32, a2, a3, a4 as u32),
        #[cfg(target_arch = "x86_64")]
        0x0343 => return display_driver::call(a1 as u32, a2) as u64,
        #[cfg(target_arch = "x86_64")]
        graphics_worker::CALL => return graphics_worker::call(a1 as u32, a2, a3, a4),
        WXE_PRIV_CONSOLE_PROCESSES => return console::processes(a1, a2 as u32),
        WXE_PRIV_CONSOLE_EVENTS => return console_events::dispatch(a1 as u32, a2 as u32, a3 as u32),
        WXE_PRIV_GET_STARTUP_INFO_W => return crt::wxe_get_startup_info_w(a1),
        WXE_PRIV_GET_ENV_VAR_W => return crt::wxe_get_env_var_w(a1, a2, a3),
        WXE_PRIV_SET_ENV_VAR_W => return crt::wxe_set_env_var_w(a1, a2),
        handles::CREATE_MUTEX | handles::CREATE_MUTEX_W | handles::CREATE_MUTEX_EX..=handles::OPEN_MUTEX_W
        | handles::CREATE_EVENT | handles::CREATE_EVENT_W..=handles::OPEN_EVENT_W
        | handles::CREATE_SEMAPHORE | handles::CREATE_SEMAPHORE_W..=handles::OPEN_SEMAPHORE_W => {
            return handles::sync_object(regs, nr, a1, a2, a3, a4);
        }
        handles::RELEASE_MUTEX => return handles::release_mutex(a1),
        handles::RELEASE_SEMAPHORE => return handles::release_semaphore(a1, a2 as i32, a3),
        handles::SET_EVENT | handles::RESET_EVENT => {
            return handles::set_event(a1, nr == handles::SET_EVENT)
        }
        #[cfg(target_arch = "x86_64")]
        toolhelp::CREATE | toolhelp::NEXT => return toolhelp::dispatch(nr, a1, a2, a3),
        #[cfg(target_arch = "x86_64")]
        handles::OPEN_PROCESS if protection::forbids_process(a3 as u32, a1 as u32) => {
            write_user_u32(last_error_address(), 5);
            return 0;
        }
        handles::OPEN_PROCESS => return handles::open_process(a1 as u32, a2 != 0, a3 as u32),
        handles::GET_PROCESS_ID => return handles::process_query(a1, a2, a3),
        handles::WAIT => return waits::wait(a1, a2 as u32),
        handles::WAIT_ALL => return waits::wait_all(a1 as u32, a2, a3 as u32),
        waits::WAIT_ANY => return waits::wait_any(a1 as u32, a2, a3 as u32),
        waits::WAIT_WORD => return waits::wait_word(a1, a2 as u32, a3 as u32),
        waits::WAKE_WORD => return waits::wake_word(a1, a2 as u32),
        waits::WAIT_NEWS => return waits::wait_news(a1 as u32, a2 as u32, a3, a4 as u32),
        waits::TELL => return waits::tell(a1 as u32),
        hives::SERVICE => return hives::dispatch(a1),
        registry_watch::REGISTRY_WATCH => return registry_watch::dispatch(a1 as u32, a2, a3 as u32),
        handles::DUPLICATE => return handles::duplicate(regs, a1, a2, a3, a4),
        handles::QUEUE_CONDITION..=handles::WAKE_ALL => return handles::condition(nr, a1, a2 as u32),
        handles::FLS_ALLOC..=handles::FLS_EXIT => return handles::fls(nr, a1, a2),
        handles::TLS_ALLOC..=handles::TLS_SET => return handles::tls(nr, a1 as u32, a2),
        #[cfg(target_arch = "x86_64")]
        threads::DISABLE_THREAD_CALLS => return threads::disable_thread_calls(a1),
        threads::NEXT_DETACH => return threads::next_detach(a1),
        #[cfg(target_arch = "x86_64")]
        threads::CREATE => return threads::create(regs),
        #[cfg(target_arch = "x86_64")]
        threads::OPEN => return threads::open(a1 as u32, a2 as u32 != 0, a3 as u32),
        #[cfg(target_arch = "x86_64")]
        threads::RESUME => return threads::resume(a1),
        #[cfg(target_arch = "x86_64")]
        threads::SUSPEND => return threads::suspend(a1, a2, a3),
        #[cfg(target_arch = "x86_64")]
        remote::MEMORY => return remote::memory(a1, a2 as u32, a3),
        #[cfg(target_arch = "x86_64")]
        debugger::SERVICE => return debugger::service(a1, a2, a3, a4),
        restrict::RESTRICT => return restrict::dispatch(a1 as u32, a2, a3),
        #[cfg(target_arch = "x86_64")]
        faults::SERVICE => return faults::service(a1, a2, regs.rsp),
        #[cfg(target_arch = "x86_64")]
        threads::EXIT_CODE => return threads::exit_code(a1, a2),
        #[cfg(target_arch = "x86_64")]
        threads::GET_INFORMATION | threads::SET_INFORMATION => {
            return threads::power_information(nr, a1, a2 as u32, a3, a4 as u32)
        }
        #[cfg(target_arch = "x86_64")]
        threads::GET_PRIORITY | threads::SET_PRIORITY => {
            return threads::priority(nr, a1, a2 as i32)
        }
        WXE_PRIV_VIRTUAL_QUERY => return current_process_pd().map_or(0, |pd| query_image_memory(pd, a1, a2, a3)),
        #[cfg(target_arch = "x86_64")]
        0x02fc | 0x02fd => return bad_pointer(a1, a2, nr == 0x02fd) as u64,
        WXE_PRIV_GET_MODULE_FILENAME_W | WXE_PRIV_GET_MODULE_FILENAME_A => {
            return crt::module_filename(
                a1,
                a2,
                a3 as u32 as usize,
                nr == WXE_PRIV_GET_MODULE_FILENAME_W,
            );
        }
        WXE_PRIV_EXPAND_ENV_W => return crt::wxe_expand_env_w(a1, a2, a3),
        WXE_PRIV_GET_CURRENT_DIR_W => return crt::wxe_get_current_dir_w(a1, a2),
        WXE_PRIV_SET_CURRENT_DIR_W => return crt::wxe_set_current_dir_w(a1),
        WXE_PRIV_SYSTEM_INFO => return system_info(a1),
        WXE_PRIV_FWRITE => return crt::fwrite(a1, a2, a3, a4),
        WXE_PRIV_FPUTC => return crt::fputc(a1 as u8, a2),
        WXE_PRIV_COMMAND_LINE_ARGV => return crt::command_line_argv(a1, a2),
        0x0234 => return crt::vfprintf(regs, a2, a3).unwrap_or(u64::MAX),
        WXE_PRIV_VSWPRINTF => return crt::wxe_vswprintf(regs, a1, a2, a3, a4),
        WXE_PRIV_OSF_HANDLE => return crt::wxe_osf_handle(a1),
        WXE_PRIV_MEMCPY => return crt::wxe_memcpy(a1, a2, a3, false),
        WXE_PRIV_MEMMOVE => return crt::wxe_memcpy(a1, a2, a3, true),
        WXE_PRIV_MEMSET => return crt::wxe_memset(a1, a2, a3),
        WXE_PRIV_MEMCMP => return crt::wxe_memcmp(a1, a2, a3),
        WXE_PRIV_UNRESOLVED_STUB => {
            if !crate::drivers::serial::is_verbose() { return 0; }
            let Some(pd) = current_process_pd() else { return 0 };
            // Release the process table before doing any serial I/O.
            let count = {
                let table = WXE_PROCESSES.lock();
                let index = a2.min(trace::SLOTS as u64) as usize;
                table.iter().find(|p| p.pd == pd)
                    .and_then(|p| p.stub_counts.get(index))
                    .and_then(|counter| trace::sample(counter, 4096))
            };
            if let Some(count) = count {
                crate::serial_verbose_println!(
                    "wxe unresolved-stub CALLED, caller_rip={:#x} slot={} tid={} total={}",
                    a1, a2, crate::task::scheduler::current_tid(), count
                );
            }
            return 0;
        }
        _ => {}
    }

    let status = match nr {
        WXE_NT_TERMINATE_PROCESS => nt_terminate_process(a1, a2),
        WXE_NT_TERMINATE_THREAD => nt_terminate_thread(a1, a2),
        WXE_NT_CLOSE => nt_close(a1),
        WXE_NT_READ_FILE => overlapped::native(regs, a1, a2, false),
        WXE_NT_WRITE_FILE => overlapped::native(regs, a1, a2, true),
        WXE_NT_DELAY_EXECUTION => nt_delay_execution(a1, a2),
        #[cfg(target_arch = "x86_64")]
        WXE_NT_QUERY_SECTION => sections::query_basic(regs),
        WXE_NT_QUERY_SYSTEM_INFORMATION => nt_query_system_information(a1 as u32, a2, a3 as u32, a4),
        WXE_NT_QUERY_SYSTEM_TIME => nt_query_system_time(a1),
        WXE_NT_QUERY_PERFORMANCE_COUNTER => nt_query_performance_counter(a1, a2),
        WXE_NT_ALLOCATE_VIRTUAL_MEMORY => {
            let status = nt_allocate_virtual_memory(regs, a1, a2, a3, a4);
            if status != STATUS_SUCCESS {
                crate::serial_verbose_println!(
                    "wxe: NtAllocateVirtualMemory base={:x?} size={:x?} type={:x?} protect={:x?} -> {:#x}",
                    read_user_u64(a2), read_user_u64(a4), stack_arg(regs, 5), stack_arg(regs, 6), status
                );
            }
            status
        }
        #[cfg(target_arch = "x86_64")]
        WXE_NT_FREE_VIRTUAL_MEMORY => {
            frees::measured(regs.rsp, a2, a3, a4, || nt_free_virtual_memory(a1, a2, a3, a4))
        }
        #[cfg(not(target_arch = "x86_64"))]
        WXE_NT_FREE_VIRTUAL_MEMORY => nt_free_virtual_memory(a1, a2, a3, a4),
        WXE_NT_PROTECT_VIRTUAL_MEMORY => nt_protect_virtual_memory(regs, a1, a2, a3, a4),
        WXE_NT_QUERY_INFORMATION_PROCESS => {
            const HANDLE_TABLE: u64 = 58;
            let (status, size) = match a2 {
                #[cfg(target_arch = "x86_64")]
                HANDLE_TABLE if matches!(a1, NT_CURRENT_PROCESS | 0xffff_ffff) => write_handle_table(a3, a4),
                _ => (nt_query_information_process(a1, a2, a3, a4), 48),
            };
            // The other known class is PROCESS_BASIC_INFORMATION.
            if matches!(a2, 0 | HANDLE_TABLE) && matches!(status, STATUS_SUCCESS | 0xc000_0004) {
                if let Some(length) = stack_arg(regs, 5).filter(|&p| p != 0) {
                    if !write_user_u32(length, size) {
                        return STATUS_ACCESS_VIOLATION as u64;
                    }
                }
            }
            status
        }
        WXE_NT_QUERY_INFORMATION_THREAD => nt_query_information_thread(a1, a2, a3, a4),
        WXE_NT_CREATE_FILE => nt_create_file(regs, a1, a2, a3, a4),
        WXE_NT_OPEN_FILE => nt_open_file(regs, a1, a2, a3, a4),
        WXE_NT_QUERY_INFORMATION_FILE => nt_query_information_file(regs, a1, a2, a3, a4),
        _ => {
            crate::serial_verbose_println!(
                "wxe nt: unsupported service {}({:#x}) rip={:#x} rsp={:#x} args={:#x},{:#x},{:#x},{:#x}",
                service_name(nr),
                nr,
                regs.rip,
                regs.rsp,
                a1,
                a2,
                a3,
                a4
            );
            STATUS_NOT_IMPLEMENTED
        }
    };

    status as u64
}

// Both the Win32 and NT views use the loader's actual address window.
fn highest_user_address() -> u64 {
    crate::task::scheduler::current_thread_page_directory()
        .map(crate::memory::vma::low_window)
        .filter(|&(base, _)| base == crate::memory::user_vmap::PE32_LOW)
        .map_or(0x7fff_fffe_ffff, |(_, end)| end - 1)
}

fn system_info(out: u64) -> u64 {
    let count = (crate::arch::hal::cpu_count() as u32).clamp(1, 64);
    let mut info = [0u8; 48];
    info[0] = 9; // PROCESSOR_ARCHITECTURE_AMD64
    info[4..8].copy_from_slice(&(PAGE_SIZE as u32).to_le_bytes());
    info[8..16].copy_from_slice(&0x10000u64.to_le_bytes());
    info[16..24].copy_from_slice(&highest_user_address().to_le_bytes());
    info[24..32].copy_from_slice(&(u64::MAX >> (64 - count)).to_le_bytes());
    info[32..36].copy_from_slice(&count.to_le_bytes());
    info[36..40].copy_from_slice(&8664u32.to_le_bytes());
    info[40..44].copy_from_slice(&65536u32.to_le_bytes());
    crate::syscall::handlers::helpers::copy_to_user_bytes(out, &info, info.len()) as u64
}

fn nt_terminate_process(process_handle: u64, exit_status: u64) -> u32 {
    let own = process_handle == 0 || process_handle == NT_CURRENT_PROCESS;
    #[cfg(target_arch = "x86_64")]
    let own = own || handles::is_current_process(process_handle);
    if own {
        // ExitProcess can be issued by any worker. Keep the leader waitable
        // and publish the winning status to both native and WXE waiters.
        crate::task::scheduler::exit_process_group(exit_status as u32);
        handles::record_exit(exit_status as u32);
        crate::syscall::handlers::sys_exit(exit_status as u32);
        STATUS_SUCCESS
    } else {
        #[cfg(target_arch = "x86_64")]
        return handles::terminate_process(process_handle, exit_status as u32);
        #[cfg(not(target_arch = "x86_64"))]
        STATUS_INVALID_HANDLE
    }
}

fn nt_terminate_thread(thread_handle: u64, exit_status: u64) -> u32 {
    if thread_handle == 0 || thread_handle == NT_CURRENT_THREAD {
        #[cfg(target_arch = "x86_64")]
        {
            ui::finish_thread();
            registry_watch::finish_thread();
            threads::finish(exit_status as u32);
        }
        crate::syscall::handlers::sys_exit(exit_status as u32);
        STATUS_SUCCESS
    } else {
        STATUS_INVALID_HANDLE
    }
}

fn nt_close(handle: u64) -> u32 {
    match map_fd_handle(handle) {
        Some(fd) if fd <= 2 => STATUS_SUCCESS,
        Some(fd) => {
            if sharing::close(fd) == 0 {
                STATUS_SUCCESS
            } else {
                STATUS_INVALID_HANDLE
            }
        }
        None if handles::close(handle) => STATUS_SUCCESS,
        None => STATUS_INVALID_HANDLE,
    }
}

fn nt_delay_execution(_alertable: u64, delay_interval_ptr: u64) -> u32 {
    let Some(interval) = read_user_i64(delay_interval_ptr) else {
        return STATUS_ACCESS_VIOLATION;
    };

    // Sleep(0) requests a scheduling opportunity, without a timer wait.
    if interval == 0 {
        crate::syscall::handlers::sys_yield();
        return STATUS_SUCCESS;
    }
    if interval < 0 {
        let ticks_100ns = interval.wrapping_neg() as u64;
        let mut ms = ticks_100ns / 10_000;
        if ticks_100ns != 0 && ms == 0 {
            ms = 1;
        }
        // A deadline further away than half the range of the clock would count
        // as passed, and INFINITE is such a time. So sleep hour by hour.
        while ms != 0 && !crate::task::scheduler::user_retirement_requested() {
            let part = ms.min(3_600_000);
            crate::syscall::handlers::sys_sleep(part as u32);
            ms -= part;
        }
        STATUS_SUCCESS
    } else {
        STATUS_NOT_SUPPORTED
    }
}

fn filetime_now() -> u64 {
    // As exact as the time in shared_data.rs, or it would seem to go back.
    crate::time::wall_clock_unix_ns() / (1_000_000_000 / WINDOWS_TICK_HZ)
        + UNIX_TO_WINDOWS_EPOCH_SECS * WINDOWS_TICK_HZ
}

// PE32+ SystemBasicInformation. Expose the guest frame inventory, not
// physical addresses or the host's hardware topology.
fn nt_query_system_information(class: u32, out: u64, length: u32, returned: u64) -> u32 {
    if class == 8 {
        return processor_times::query(out, length, returned);
    }
    if class != 0 {
        return 0xc0000003; // STATUS_INVALID_INFO_CLASS
    }
    let mut info = [0u8; 64];
    if returned != 0 && !write_user_u32(returned, info.len() as u32) {
        return STATUS_ACCESS_VIOLATION;
    }
    if length != info.len() as u32 {
        return 0xc0000004; // STATUS_INFO_LENGTH_MISMATCH
    }
    let count = (crate::arch::hal::cpu_count() as u32).clamp(1, 64);
    let pages = crate::memory::physical::total_frames().min(u32::MAX as usize) as u32;
    let tick = (10_000_000 / crate::arch::hal::timer_frequency_hz().max(1)) as u32;
    info[4..8].copy_from_slice(&tick.to_le_bytes());
    info[8..12].copy_from_slice(&(PAGE_SIZE as u32).to_le_bytes());
    info[12..16].copy_from_slice(&pages.to_le_bytes());
    info[20..24].copy_from_slice(&pages.saturating_sub(1).to_le_bytes());
    info[24..28].copy_from_slice(&65536u32.to_le_bytes());
    info[32..40].copy_from_slice(&0x10000u64.to_le_bytes());
    info[40..48].copy_from_slice(&highest_user_address().to_le_bytes());
    info[48..56].copy_from_slice(&(u64::MAX >> (64 - count)).to_le_bytes());
    info[56] = count as u8;
    if crate::syscall::handlers::helpers::copy_to_user_bytes(out, &info, info.len()) {
        STATUS_SUCCESS
    } else {
        STATUS_ACCESS_VIOLATION
    }
}

fn nt_query_system_time(system_time_ptr: u64) -> u32 {
    if write_user_u64(system_time_ptr, filetime_now()) {
        STATUS_SUCCESS
    } else {
        STATUS_ACCESS_VIOLATION
    }
}

fn nt_query_performance_counter(counter_ptr: u64, frequency_ptr: u64) -> u32 {
    #[cfg(target_arch = "x86_64")]
    let counter = crate::arch::x86::pit::elapsed_100ns();
    #[cfg(not(target_arch = "x86_64"))]
    let counter = crate::syscall::handlers::sys_uptime_ms() as u64 * 10_000;
    if !write_user_u64(counter_ptr, counter) {
        return STATUS_ACCESS_VIOLATION;
    }
    if frequency_ptr != 0 && !write_user_u64(frequency_ptr, 10_000_000) {
        return STATUS_ACCESS_VIOLATION;
    }
    STATUS_SUCCESS
}

/// PAGE_TARGETS_INVALID (PAGE_TARGETS_NO_UPDATE for VirtualProtect) only
/// describes Control Flow Guard targets of executable pages. WXE has no such
/// table, so the page protection alone remains.
fn page_protection(value: u32) -> u32 {
    const TARGETS: u32 = 0x4000_0000;
    if value & TARGETS != 0 && matches!(value & !TARGETS, 0x10 | 0x20 | 0x40) { value & !TARGETS } else { value }
}

fn nt_allocate_virtual_memory(
    regs: &SyscallRegs,
    process_handle: u64,
    base_address_ptr: u64,
    _zero_bits: u64,
    region_size_ptr: u64,
) -> u32 {
    if process_handle != 0 && process_handle != NT_CURRENT_PROCESS {
        return STATUS_INVALID_HANDLE;
    }
    use crate::memory::vma::reservation;
    let kind = stack_arg(regs, 5).unwrap_or(0) as u32;
    let protect = page_protection(stack_arg(regs, 6).unwrap_or(0) as u32);
    let (Some(base), Some(size)) = (read_user_u64(base_address_ptr), read_user_u64(region_size_ptr)) else {
        return STATUS_ACCESS_VIOLATION;
    };
    let Some(pd) = crate::task::scheduler::current_thread_page_directory() else { return STATUS_INVALID_HANDLE };
    let narrow = crate::task::scheduler::current_thread_abi() == crate::task::abi::AbiPersonality::WindowsI386;
    if narrow && (base > u32::MAX as u64 || size > (1u64 << 32) - base) {
        return STATUS_INVALID_PARAMETER;
    }
    // A null address leaves placement to the OS. A commit without an
    // address therefore creates a fresh reservation, never a recommit.
    let top_down = kind & 0x10_0000 != 0; // MEM_TOP_DOWN: placement only
    let kind = kind & !0x10_0000;
    let kind = if base == 0 && kind == 0x1000 { 0x3000 } else { kind };
    if kind == 0x80000 && !top_down { // MEM_RESET is mutually exclusive with allocation flags.
        if !matches!(protect, 1 | 2 | 4 | 8 | 0x10 | 0x20 | 0x40 | 0x80) {
            return STATUS_INVALID_PARAMETER;
        }
        let Some((start, length)) = reservation::reset(pd, base, size) else {
            return STATUS_INVALID_PARAMETER;
        };
        return if write_user_u64(base_address_ptr, start) && write_user_u64(region_size_ptr, length) {
            STATUS_SUCCESS
        } else { STATUS_ACCESS_VIOLATION };
    }
    // Runtimes seal initialized private pages by re-committing them as
    // PAGE_READONLY, and compilers of both widths need pages for code. The
    // reservation layer updates both resident page permissions and the policy
    // used on subsequent demand faults. PAGE_WRITECOPY belongs to mapped
    // views, not to private memory.
    let supported = matches!(protect, 1 | 2 | 4 | 0x10 | 0x20 | 0x40);
    if restrict::code_blocked(protect) {
        return STATUS_DYNAMIC_CODE_BLOCKED;
    }
    if size == 0 || !matches!(kind, 0x1000 | 0x2000 | 0x3000) || !supported {
        return STATUS_INVALID_PARAMETER;
    }
    let start = if kind & 0x2000 != 0 { base & !0xffff } else { base & !(PAGE_SIZE - 1) };
    let Some(limit) = base.checked_add(size).and_then(|v| v.checked_add(PAGE_SIZE - 1)) else {
        return STATUS_INVALID_PARAMETER;
    };
    let aligned = (limit & !(PAGE_SIZE - 1)) - start;
    let new_allocation = base == 0 || kind & 0x2000 != 0;
    let addr = if new_allocation {
        let preferred = (base != 0).then_some(start);
        if preferred.is_some() {
            let Some(proc_pd) = current_process_pd() else { return STATUS_INVALID_HANDLE };
            let table = WXE_PROCESSES.lock();
            let Some(proc) = table.iter().find(|p| p.pd == proc_pd) else { return STATUS_INVALID_HANDLE };
            if proc.modules.iter().any(|m| m.base < start + aligned && start < m.base + m.size as u64) {
                return STATUS_INVALID_PARAMETER;
            }
        }
        let Some(addr) = reservation::reserve(pd, preferred, aligned, protect, kind & 0x1000 != 0, narrow, top_down) else {
            // Programs ask for a place near their code and then for any other.
            let taken = preferred.is_some() && !reservation::over_limit(pd, start, start + aligned);
            return if taken { STATUS_CONFLICTING_ADDRESSES } else { STATUS_NO_MEMORY };
        };
        addr
    } else if kind == 0x1000 && reservation::commit(pd, start, start + aligned, protect) {
        start
    } else if kind == 0x1000 && reservation::over_limit(pd, start, start + aligned) {
        return STATUS_NO_MEMORY;
    } else {
        return STATUS_INVALID_PARAMETER;
    };
    if !write_user_u64(base_address_ptr, addr) || !write_user_u64(region_size_ptr, aligned) {
        if new_allocation { reservation::release(pd, addr); }
        return STATUS_ACCESS_VIOLATION;
    }
    STATUS_SUCCESS
}

fn nt_free_virtual_memory(
    process_handle: u64,
    base_address_ptr: u64,
    region_size_ptr: u64,
    free_type: u64,
) -> u32 {
    if process_handle != 0 && process_handle != NT_CURRENT_PROCESS {
        return STATUS_INVALID_HANDLE;
    }
    let (Some(base), Some(size)) = (read_user_u64(base_address_ptr), read_user_u64(region_size_ptr)) else {
        return STATUS_ACCESS_VIOLATION;
    };
    let Some(pd) = crate::task::scheduler::current_thread_page_directory() else { return STATUS_INVALID_HANDLE };
    use crate::memory::vma::reservation;
    let (address, length) = match free_type as u32 {
        0x8000 if size == 0 && reservation::release(pd, base) => (0, 0),
        0x4000 => match reservation::decommit(pd, base, size) {
            Some(range) => range,
            None => return STATUS_INVALID_PARAMETER,
        },
        _ => return STATUS_INVALID_PARAMETER,
    };
    if !write_user_u64(base_address_ptr, address) || !write_user_u64(region_size_ptr, length) {
        return STATUS_ACCESS_VIOLATION;
    }
    STATUS_SUCCESS
}

/// VirtualQuery for mapped PE images. The loader owns allocation boundaries.
/// Derive current protection from the user mapping, never from a caller's PE.
fn image_region(pd: u64, address: u64) -> Option<(u64, u64)> {
    let table = WXE_PROCESSES.lock();
    let process = table.iter().find(|p| p.pd == pd)?;
    for module in &process.modules {
        let end = align_up(module.base + module.size as u64, PAGE_SIZE);
        if (module.base..end).contains(&address) {
            return Some((module.base, end));
        }
    }
    None
}

// IsBadReadPtr / IsBadWritePtr are advisory snapshots only. No user
// pointer validated here may be trusted by a later operation. Never read or
// modify the application bytes, including mapped device or shared memory.
#[cfg(target_arch = "x86_64")]
fn bad_pointer(address: u64, bytes: u64, write: bool) -> bool {
    use crate::memory::virtual_mem;
    if bytes == 0 {
        return false;
    }
    if !super::handlers::helpers::is_valid_user_ptr(address, bytes) {
        return true;
    }
    let accessible = |page| {
        if write {
            virtual_mem::user_page_writable(page)
        } else {
            image_protection(page) != 0 || in_file(page)
        }
    };
    let first = address & !(PAGE_SIZE - 1);
    (first..address + bytes).step_by(PAGE_SIZE as usize).any(|page| {
        !accessible(page)
            && !(super::handlers::helpers::is_user_range_accessible(page, 1) && accessible(page))
    })
}

/// Access bits (1 read, 2 write, 4 execute) for a protection of image pages.
/// Their frames are private, so a page to copy on write is a writable one.
fn image_access(protection: u32) -> Option<u64> {
    match protection {
        0x02 => Some(1),
        0x04 | 0x08 => Some(3),
        0x10 | 0x20 => Some(5),
        0x40 | 0x80 => Some(7),
        _ => None,
    }
}

/// Protection of pages that may still be in their file.
#[cfg(target_arch = "x86_64")]
fn file_protection(access: u8) -> u32 {
    if access & 5 == 5 { 0x20 } else { u32::from(access & 1) * 2 } // PAGE_EXECUTE_READ, PAGE_READONLY
}

#[cfg(target_arch = "x86_64")]
fn in_file(page: u64) -> bool {
    crate::task::scheduler::current_thread_page_directory()
        .and_then(|pd| crate::memory::vma::lazy_files::next(pd, page))
        .is_some_and(|(start, _, access)| start <= page && file_protection(access) != 0)
}

fn image_protection(page: u64) -> u32 {
    use crate::memory::{address::VirtAddr, virtual_mem};
    entry_protection(virtual_mem::read_pte(VirtAddr::new(page)))
}

fn entry_protection(pte: u64) -> u32 {
    use crate::memory::virtual_mem;
    if pte & 5 != 5 {
        return 0;
    } // present user page
    // Programs put the reported protection back after a change. A page that
    // the next write copies must not look read-only to them.
    let kind = if virtual_mem::foreign::copies_on_write(pte) {
        0x08 // PAGE_WRITECOPY
    } else if pte & 2 != 0 {
        0x04 // PAGE_READWRITE
    } else {
        0x02 // PAGE_READONLY
    };
    // The PAGE_EXECUTE_ variants follow in the same order.
    if pte & virtual_mem::page_nx_flag() == 0 { kind << 4 } else { kind }
}

#[cfg(target_arch = "x86_64")]
use region_info::{first_occupied, installed_protection};
use region_info::{write_region, Region, MEM_PRIVATE};

// A page-table hole alone is insufficient: reserved pages and image
// padding have owners even before any physical pages are populated.
#[cfg(target_arch = "x86_64")]
fn query_free_memory(proc_pd: u64, page: u64, out: u64, len: u64) -> u64 {
    let pd = crate::memory::address::PhysAddr::new(proc_pd);
    crate::memory::vma::released::settle(pd, page, u64::MAX);
    let limit = {
        let table = WXE_PROCESSES.lock();
        let Some(process) = table.iter().find(|p| p.pd == proc_pd) else { return 0 };
        (if process.pe32_imports.is_some() { 1u64 << 32 } else { 1 << 47 }) - 65536
    };
    if len < 48 || page >= limit {
        return 0;
    }
    let below_2g = crate::memory::vma::low_window(pd).1 == crate::memory::user_vmap::PE32_LIMIT;
    let limit = if below_2g { crate::memory::user_vmap::PE32_LIMIT } else { limit };
    if page >= limit {
        return 0;
    }
    let end = crate::memory::vma::gap_end(pd, page, limit).unwrap_or(page);
    let end = {
        let table = WXE_PROCESSES.lock();
        let Some(proc) = table.iter().find(|p| p.pd == proc_pd) else { return 0 };
        proc.modules.iter().map(|m| m.base).filter(|&b| b > page).min().unwrap_or(end).min(end)
    };
    let end = if end > page { first_occupied(pd, page, end) } else { page };
    if end <= page {
        // Neither free nor part of an allocation, so it belongs to the system.
        let free = |at| first_occupied(pd, at, at + PAGE_SIZE) > at && crate::memory::vma::gap_end(pd, at, at + PAGE_SIZE).is_some();
        let owned = |at| allocated_region(proc_pd, at).is_some() || image_region(proc_pd, at).is_some() || free(at);
        let (start, end, protection) = system_region::around(page, limit, |at| installed_protection(pd, at), owned);
        return write_region(out, page, (start, end, protection, protection, MEM_PRIVATE));
    }
    let mut info = [0; 48];
    info[..8].copy_from_slice(&page.to_le_bytes());
    info[24..32].copy_from_slice(&(end - page).to_le_bytes());
    info[32..36].copy_from_slice(&0x10000u32.to_le_bytes()); // MEM_FREE
    info[36..40].copy_from_slice(&1u32.to_le_bytes()); // PAGE_NOACCESS, as Windows reports it
    if crate::syscall::handlers::helpers::copy_to_user_bytes(out, &info, 48) { 48 } else { 0 }
}

fn allocated_region(pd: u64, page: u64) -> Option<Region> {
    let space = crate::memory::address::PhysAddr::new(pd);
    let region = crate::memory::vma::reservation::query(space, page)
        .map(|(start, end, initial, prot, mapped)| {
            (start, end, initial, prot, if mapped { 0x40000 } else { MEM_PRIVATE })
        });
    #[cfg(target_arch = "x86_64")]
    let region = region.or_else(|| shared_data::region(page).or_else(|| sections::query_fixed(pd, page)));
    // The PE loader maps the user stack eagerly, outside the private
    // reservation allocator. Use kernel-owned limits, never the writable
    // TEB fields. Exclude the guard and each worker's TLS/TEB storage.
    #[cfg(target_arch = "x86_64")]
    let region = region.or_else(|| {
        let processes = WXE_PROCESSES.lock();
        let process = processes.iter().find(|p| p.pd == pd)?;
        if let Some((start, end)) = process.pool.bounds(page) {
            return Some((start, end, 4, 4, MEM_PRIVATE));
        }
        let (low, high) = process.main_stack;
        let ((start, end), guard) = if (low..high).contains(&page) {
            ((low, high), process.main_guard.page())
        } else {
            process.workers.stack_bounds(page)?
        };
        // PAGE_READWRITE. The guard page splits the stack in three regions.
        Some(if page == guard {
            (start, page + PAGE_SIZE, 4, 0x104, MEM_PRIVATE)
        } else if page < guard {
            (start, guard, 4, 4, MEM_PRIVATE)
        } else {
            (start, end, 4, 4, MEM_PRIVATE)
        })
    });
    region
}

fn query_image_memory(pd: u64, address: u64, out: u64, len: u64) -> u64 {
    let page = address & !(PAGE_SIZE - 1);
    if let Some(region) = allocated_region(pd, page) {
        return if len < 48 { 0 } else { write_region(out, page, region) };
    }
    let Some((allocation, end)) = image_region(pd, address) else {
        #[cfg(target_arch = "x86_64")]
        return query_free_memory(pd, page, out, len);
        #[cfg(not(target_arch = "x86_64"))]
        return 0;
    };
    if len < 48 {
        return 0;
    }
    let base = address & !(PAGE_SIZE - 1);
    #[cfg(target_arch = "x86_64")]
    let space = crate::memory::address::PhysAddr::new(pd);
    #[cfg(target_arch = "x86_64")]
    let image_protection = |page| installed_protection(space, page);
    // Protection of a page, and the end of the range that surely has it.
    #[cfg(target_arch = "x86_64")]
    let mut extent = {
        use crate::memory::vma::lazy_files;
        let mut late = lazy_files::next(space, base);
        move |page| match late {
            Some((start, end, access)) if start <= page => {
                late = lazy_files::next(space, end);
                (file_protection(access), end)
            }
            _ => (image_protection(page), page + PAGE_SIZE),
        }
    };
    #[cfg(not(target_arch = "x86_64"))]
    let mut extent = |page| (image_protection(page), page + PAGE_SIZE);
    let (prot, mut next) = extent(base);
    while next < end {
        let (other, after) = extent(next);
        if other != prot {
            break;
        }
        next = after;
    }
    let next = next.min(end);
    let mut info = [0; 48];
    info[..8].copy_from_slice(&base.to_le_bytes());
    info[8..16].copy_from_slice(&allocation.to_le_bytes());
    info[16..20].copy_from_slice(&0x80u32.to_le_bytes()); // PAGE_EXECUTE_WRITECOPY
    info[24..32].copy_from_slice(&(next - base).to_le_bytes());
    info[32..36].copy_from_slice(&0x1000u32.to_le_bytes()); // MEM_COMMIT
    info[36..40].copy_from_slice(&prot.max(1).to_le_bytes()); // PAGE_NOACCESS
    info[40..44].copy_from_slice(&0x1000000u32.to_le_bytes()); // MEM_IMAGE
    if crate::syscall::handlers::helpers::copy_to_user_bytes(out, &info, 48) {
        48
    } else {
        0
    }
}

fn nt_protect_virtual_memory(
    regs: &SyscallRegs,
    process_handle: u64,
    base_address_ptr: u64,
    region_size_ptr: u64,
    new_protect: u64,
) -> u32 {
    if process_handle != 0 && process_handle != NT_CURRENT_PROCESS {
        return STATUS_INVALID_HANDLE;
    }
    let (Some(addr), Some(size)) = (
        read_user_u64(base_address_ptr),
        read_user_u64(region_size_ptr),
    ) else {
        return STATUS_ACCESS_VIOLATION;
    };
    let old_protect_ptr = stack_arg(regs, 5).unwrap_or(0);
    let new_protect = u64::from(page_protection(new_protect as u32));
    if restrict::code_blocked(new_protect as u32) {
        return STATUS_DYNAMIC_CODE_BLOCKED;
    }
    #[cfg(target_arch = "x86_64")]
    if shared_data::region(addr).is_some() {
        write_user_u32(last_error_address(), 5); // the PE32+ stub only returns FALSE
        return STATUS_ACCESS_DENIED;
    }
    // PE images have private frames.
    #[cfg(target_arch = "x86_64")]
    if let Some((_, limit)) = current_process_pd().and_then(|pd| image_region(pd, addr)) {
        let start = addr & !(PAGE_SIZE - 1);
        if size == 0 || size > limit - addr {
            return STATUS_INVALID_PARAMETER;
        }
        let end = align_up(addr + size, PAGE_SIZE);
        let Some(prot) = image_access(new_protect as u32) else { return STATUS_INVALID_PARAMETER };
        // A part that is still in its file gets ordinary pages first.
        let whole = crate::task::scheduler::current_thread_page_directory()
            .is_some_and(|pd| crate::memory::vma::lazy_files::settle(pd, start, end));
        if !whole {
            return 0xc000_0006; // STATUS_IN_PAGE_ERROR
        }
        let old = image_protection(start);
        if (start..end).step_by(PAGE_SIZE as usize).any(|p| image_protection(p) == 0) {
            return STATUS_ACCESS_DENIED;
        }
        if !write_user_u32(old_protect_ptr, old) {
            return STATUS_ACCESS_VIOLATION;
        }
        if !crate::memory::virtual_mem::protect_user_pages(start, end, prot) {
            return STATUS_ACCESS_DENIED;
        }
    } else {
        use crate::memory::vma::reservation;
        let narrow = crate::task::scheduler::current_thread_abi() == crate::task::abi::AbiPersonality::WindowsI386;
        let start = addr & !(PAGE_SIZE - 1);
        let Some(end) = addr.checked_add(size).filter(|&v| v <= 1 << 47) else {
            return STATUS_INVALID_PARAMETER;
        };
        let Some(pd) = crate::task::scheduler::current_thread_page_directory() else {
            return STATUS_INVALID_HANDLE;
        };
        #[cfg(target_arch = "x86_64")]
        let view = sections::protect(pd.as_u64(), addr, size, new_protect as u32);
        #[cfg(not(target_arch = "x86_64"))]
        let view = None::<Result<u32, u32>>;
        if let Some(changed) = view {
            match changed {
                Ok(old) if write_user_u32(old_protect_ptr, old) => {}
                Ok(_) => return STATUS_ACCESS_VIOLATION,
                Err(status) => {
                    // The PE32+ stub of VirtualProtect only returns FALSE.
                    write_user_u32(last_error_address(), if status == STATUS_ACCESS_DENIED { 5 } else { 87 });
                    return status;
                }
            }
        } else if let Some((_, _, _, _, false)) = reservation::query(pd, start) {
            if size == 0 || !matches!(new_protect, 1 | 2 | 4 | 0x10 | 0x20 | 0x40) {
                return STATUS_INVALID_PARAMETER;
            }
            if bad_pointer(old_protect_ptr, 4, true) {
                return STATUS_ACCESS_VIOLATION;
            }
            let Some(old) = reservation::protect(pd, start, align_up(end, PAGE_SIZE), new_protect as u32) else {
                return STATUS_ACCESS_DENIED;
            };
            if !write_user_u32(old_protect_ptr, old) {
                return STATUS_ACCESS_VIOLATION;
            }
        } else if narrow {
            // Neither an image nor private memory, such as a thread stack.
            return STATUS_ACCESS_DENIED;
        } else if old_protect_ptr != 0 && !write_user_u32(old_protect_ptr, 0x04) {
            return STATUS_ACCESS_VIOLATION;
        }
    }
    STATUS_SUCCESS
}

/// The host of a bare API set name without a file of its own. PE32 processes
/// already take every system import from their mapped runtime.
#[cfg(target_arch = "x86_64")]
fn unmapped_contract(name: &str) -> Option<&'static str> {
    if name.contains(['/', '\\', ':']) {
        return None;
    }
    let host = crate::task::loader::contract_host(&normalize_module_name(name))?;
    let pd = current_process_pd()?;
    WXE_PROCESSES.lock().iter().any(|p| p.pd == pd && p.pe32_imports.is_none()).then_some(host)
}

/// A name that a contract's own file lacks, from the library of its family.
#[cfg(target_arch = "x86_64")]
fn contract_export(base: u64, name: &str) -> Option<u64> {
    let library = {
        let pd = current_process_pd()?;
        let table = WXE_PROCESSES.lock();
        let process = table.iter().find(|p| p.pd == pd && p.pe32_imports.is_none())?;
        let module = process.modules.iter().find(|m| m.base == base)?;
        crate::task::loader::contract_library(&module.name)?
    };
    resolve_user_export_by_name(lookup_current_module_base(library)?, name, 0)
}

fn wxe_get_module_handle(name_ptr: u64, wide: bool) -> u64 {
    let Some(pd) = current_process_pd() else {
        return 0;
    };

    let raw = if name_ptr == 0 {
        String::new()
    } else {
        let Some(name) = read_wxe_string(name_ptr, wide) else {
            return 0;
        };
        name
    };
    let wanted = normalize_module_name(&raw);
    // An absolute request names a particular file. For example, a Vulkan
    // loader may need the system DXGI while an application provider with
    // the same basename is already mapped. Bare imports retain load order.
    let qualified = if matches!(raw.as_bytes(), [_, b':', b'/' | b'\\', ..])
        || raw.starts_with("\\\\?\\") || raw.starts_with("\\??\\")
    {
        let Some(mut path) = dos_path_to_native(&raw) else { return 0 };
        if !path.rsplit('/').next().unwrap_or("").contains('.') {
            path.push_str(".dll");
        }
        Some(crt::native_to_dos_path(&path))
    } else {
        None
    };
    #[cfg(target_arch = "x86_64")]
    let wanted = unmapped_contract(&raw).map(String::from).unwrap_or(wanted);
    let table = WXE_PROCESSES.lock();
    let Some(proc) = table.iter().find(|proc| proc.pd == pd) else {
        return 0;
    };
    if wanted.is_empty() {
        return if qualified.is_some() { 0 } else { proc.main_image_base };
    }
    proc.modules
        .iter()
        .find(|module| {
            // The program itself is listed by its file name alone.
            let file = if module.base == proc.main_image_base { &proc.image_path } else { &module.path };
            module.name.eq_ignore_ascii_case(&wanted)
                && qualified.as_ref().is_none_or(|path| file.eq_ignore_ascii_case(path))
        })
        .map(|module| module.base)
        .unwrap_or(0)
}

// WXE retains mapped DLLs for the lifetime of the process. A FROM_ADDRESS
// query accepts any interior address, including data in a relocated library.
fn module_handle_ex(flags: u32, target: u64, out: u64, wide: bool) -> u64 {
    const PIN: u32 = 1;
    const UNCHANGED_REFCOUNT: u32 = 2;
    const FROM_ADDRESS: u32 = 4;
    if flags & !(PIN | UNCHANGED_REFCOUNT | FROM_ADDRESS) != 0
        || (flags & PIN != 0 && flags & UNCHANGED_REFCOUNT != 0) || out == 0
    {
        return 0;
    }
    let base = if flags & FROM_ADDRESS == 0 {
        wxe_get_module_handle(target, wide)
    } else {
        let Some(pd) = current_process_pd() else { return 0 };
        let table = WXE_PROCESSES.lock();
        table.iter().find(|p| p.pd == pd)
            .and_then(|p| p.modules.iter().find(|m| {
                target.checked_sub(m.base).is_some_and(|offset| offset < u64::from(m.size))
            }))
            .map_or(0, |m| m.base)
    };
    if !write_user_u64(out, base) || base == 0 {
        return 0;
    }
    (flags & UNCHANGED_REFCOUNT != 0 || retain_module(base, flags & PIN != 0)) as u64
}

fn retain_module(base: u64, pin: bool) -> bool {
    let Some(pd) = current_process_pd() else { return false };
    let mut table = WXE_PROCESSES.lock();
    let Some(module) = table.iter_mut().find(|p| p.pd == pd)
        .and_then(|p| p.modules.iter_mut().find(|m| m.base == base && !m.name.is_empty()))
    else { return false };
    module.pinned |= pin;
    module.explicit_refs = module.explicit_refs.saturating_add(1);
    true
}

fn release_module(base: u64) -> u64 {
    if let Some(pd) = current_process_pd() {
        let mut table = WXE_PROCESSES.lock();
        if let Some(module) = table.iter_mut().find(|p| p.pd == pd)
            .and_then(|p| p.modules.iter_mut().find(|m| m.base == base && !m.name.is_empty()))
        {
            if module.explicit_refs > 0 {
                module.explicit_refs -= 1;
                return 1;
            }
            if module.pinned {
                return 1;
            }
        }
    }
    write_user_u32(last_error_address(), 6);
    0
}

fn wxe_load_library(name_ptr: u64, wide: bool, flags: u64, callback: u64) -> u64 {
    let base = wxe_get_module_handle(name_ptr, wide);
    if base != 0 && retain_module(base, false) {
        return base;
    }
    #[allow(unused_mut)]
    let mut error = 126; // ERROR_MOD_NOT_FOUND
    #[cfg(target_arch = "x86_64")]
    if let Some(name) = read_wxe_string(name_ptr, wide) {
        let contract = unmapped_contract(&name);
        let name = contract.map(String::from).unwrap_or(name);
        let Some(loader) = current_process_pd().and_then(threads::loader) else { return 0 };
        let _guard = loader.lock();
        // A concurrent load may have installed the module while we waited.
        let base = match contract {
            Some(host) => lookup_current_module_base(host).unwrap_or(0),
            None => wxe_get_module_handle(name_ptr, wide),
        };
        if base != 0 && retain_module(base, false) {
            return base;
        }
        // LOAD_WITH_ALTERED_SEARCH_PATH and LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR
        // look for dependencies beside the loaded DLL first.
        let search_parent = wide && flags as u32 & 0x108 != 0;
        if let Some(base) = load_plugin(&name, callback, search_parent, flags, !wide || flags as u32 == 0,
            if wide { flags >> 32 } else { 0 }, &mut error) {
            return base;
        }
        crate::serial_verbose_println!("wxe loader: '{}' not loaded, error {}", name, error);
    }
    write_user_u32(last_error_address(), error);
    0
}

#[cfg(target_arch = "x86_64")]
fn assembly_native(pd: u64, dll: &str) -> Option<String> {
    let table = WXE_PROCESSES.lock();
    let process = table.iter().find(|p| p.pd == pd)?;
    process.assemblies.iter().find(|(name, _)| name == dll).map(|(_, path)| path.clone())
}

#[cfg(target_arch = "x86_64")]
fn package_or_local(pd: u64, app: &str, name: &str) -> String {
    let path = alloc::format!("{app}/{name}");
    if matches!(crate::fs::vfs::lstat(&path), Err(crate::fs::vfs::FsError::NotFound)) {
        return appv::find(pd, app, name).unwrap_or(path);
    }
    path
}

/// The program's own copy of a library that some setup also put into System32.
/// The libraries of WXE itself are always the ones to use.
#[cfg(target_arch = "x86_64")]
fn beside_program(app: &str, name: &str, system: &str) -> Option<String> {
    let local = alloc::format!("{app}/{name}");
    (!app.is_empty() && crate::fs::vfs::stat(&local).is_ok()
        && (crate::task::loader::brought_along(name) || crate::task::loader::foreign_library(system)))
        .then_some(local)
}

#[cfg(target_arch = "x86_64")]
pub(crate) fn application_d3d11(pd: u64, name: &str) -> bool {
    matches!(name, "d3d11.dll" | "dxgi.dll") &&
        WXE_PROCESSES.lock().iter().any(|p| p.pd == pd && p.local_d3d11)
}

#[cfg(target_arch = "x86_64")]
fn load_plugin(name: &str, callback: u64, search_parent: bool, records: u64, bare: bool, default: u64,
    error: &mut u32) -> Option<u64> {
    if name.is_empty() || !crate::syscall::handlers::helpers::is_user_range_writable(callback, 8) {
        return None;
    }
    let pd = current_process_pd()?;
    let app_dir = {
        let processes = WXE_PROCESSES.lock();
        processes.iter().find(|p| p.pd == pd)?.app_dir.clone()
    };
    // The directories of this call replace those SetDefaultDllDirectories
    // chose. Without APPLICATION_DIR and DEFAULT_DIRS the program's directory
    // is left out.
    let chosen = if records & 0x1f00 != 0 { records } else { default };
    let system_only = chosen & 0x1e00 != 0 && chosen & 0x1200 == 0;
    let dll = normalize_module_name(name);
    let path = if name.contains(['/', '\\', ':']) {
        let path = dos_path_to_native(name)?;
        if !places::loadable(&path) {
            return None;
        }
        pseudo_console::library(&dll, path)
    } else if bare && application_d3d11(pd, &dll) {
        if app_dir.is_empty() { return None; }
        alloc::format!("{app_dir}/{dll}")
    } else {
        let system = alloc::format!("{}/Windows/System32/{}", WXE_DRIVE_C_ROOT, dll);
        let packaged = if system_only { None } else { appv::instead_of_system(pd, &app_dir, &dll) };
        if let Some(packaged) = packaged {
            packaged
        } else if crate::fs::vfs::stat(&system).is_ok() {
            let local = if system_only { None } else { beside_program(&app_dir, &dll, &system) };
            local.unwrap_or(system)
        } else if let Some(bound) = assembly_native(pd, &dll) {
            bound
        } else if !app_dir.is_empty() && !system_only {
            package_or_local(pd, &app_dir, &dll)
        } else if let Some(packaged) = appv::system_file(pd, &app_dir, &dll) {
            packaged
        } else {
            return None;
        }
    };
    let pe32 = {
        let table = WXE_PROCESSES.lock();
        let process = table.iter().find(|p| p.pd == pd)?;
        if process.pe32_imports.is_some() && unload32::vacant(process) >= MAX_WXE_MODULES_PER_PROCESS {
            return None;
        }
        process.pe32_imports.clone().map(|imports| {
            let end = process.modules.iter().filter(|m| m.base < 0x6100_0000)
                .map(|m| m.base + u64::from(m.size)).max().unwrap_or(0);
            (imports, end, unload32::vacant(process) as u32)
        })
    };
    if let Some((mut imports, end, slot)) = pe32 {
        // PE32 system imports are supplied by the already mapped runtime.
        // Dynamic plug-ins must name an explicit application file on drive C.
        if !places::loadable(&path) || !dll.ends_with(".dll")
            || !name.contains(['/', '\\']) {
            return None;
        }
        let (loaded, mut assemblies) = {
            let table = WXE_PROCESSES.lock();
            let process = table.iter().find(|p| p.pd == pd)?;
            let loaded: Vec<(String, u64)> = process.modules.iter()
                .filter(|m| !m.name.is_empty()).map(|m| (m.name.clone(), m.base)).collect();
            (loaded, process.assemblies.clone())
        };
        let failed = |err| crate::serial_verbose_println!("wxe pe32: LoadLibrary failed ({})", err);
        let need = crate::task::loader::windows_plugin_dependency32(&path, &app_dir, &mut assemblies, &loaded)
            .map_err(failed).ok()?;
        let retry = need.is_some();
        let (dll, path) = need.unwrap_or((dll, path));
        let (module, entry, bound) = crate::task::loader::load_windows_plugin32(
            &path, end, &mut imports, slot, records, callback.checked_add(8)?, &loaded,
        ).map_err(failed).ok()?;
        let base = module.base;
        crate::serial_verbose_println!("wxe pe32: loaded {} at {:#x}", dll, base);
        let mut table = WXE_PROCESSES.lock();
        let process = table.iter_mut().find(|p| p.pd == pd)?;
        process.pe32_imports = Some(imports);
        process.assemblies = assemblies;
        let system = path.to_ascii_lowercase().starts_with("/system/var/wxe/drive_c/windows/");
        unload32::publish(process, WxeProcessModule {
            explicit_refs: u32::from(!retry), pinned: retry || system || bound.static_tls,
            name: dll, path: module.name, size: module.size, base,
        }, &bound.imports);
        drop(table);
        // The low bit asks the runtime to attach this dependency and call again.
        return write_user_u64(callback, entry).then_some(base | u64::from(retry));
    }
    // Do not recurse on the kernel stack. Dependencies with initializers
    // must finish in user mode before the importer can be published.
    // The libraries of WXE stay in front. Only an explicit absolute path on
    // drive C can add its directory, which then precedes the application
    // directory. Libraries that a setup put into System32 come after both.
    let extra = if search_parent && matches!(name.as_bytes(), [b'C' | b'c', b':', b'/' | b'\\', ..]) {
        Some(path.rsplit_once('/')?.0.to_string())
    } else {
        None
    };
    let mut pending = alloc::vec![(dll, path)];
    while let Some((dll, path)) = pending.last() {
        let index = {
            let table = WXE_PROCESSES.lock();
            table.iter().find(|p| p.pd == pd)?.modules.len()
        };
        if index + pending.len() > MAX_WXE_DYNAMIC_MODULES64 {
            return None;
        }
        let approved = pending.len() == 1 && default & restrict::APPROVED != 0;
        if restrict::image_blocked(path, approved) {
            crate::serial_verbose_println!("wxe: LoadLibrary '{}' refused, signature unchecked", path);
            *error = 577; // ERROR_INVALID_IMAGE_HASH
            return None;
        }
        let mut missing = None;
        let (module, entry) = match crate::task::loader::load_windows_plugin(path, index, &mut missing) {
            Ok(result) => result,
            Err(err) => {
                let Some(dep) = missing else {
                    crate::serial_verbose_println!("wxe: LoadLibrary '{}' failed ({})", path, err);
                    return None;
                };
                if pending.len() >= 32 || pending.iter().any(|(name, _)| name == &dep) {
                    return None;
                }
                let system = alloc::format!("{}/Windows/System32/{}", WXE_DRIVE_C_ROOT, dep);
                let child = if application_d3d11(pd, &dep) {
                    if app_dir.is_empty() { return None; }
                    alloc::format!("{app_dir}/{dep}")
                } else if crate::fs::vfs::stat(&system).is_ok() {
                    extra.as_deref().and_then(|dir| beside_program(dir, &dep, &system))
                        .or_else(|| beside_program(&app_dir, &dep, &system))
                        .unwrap_or(system)
                } else if !app_dir.is_empty() && dep != "ntdll.dll" {
                    let beside = extra.as_deref().map(|dir| alloc::format!("{dir}/{dep}"))
                        .filter(|path| crate::fs::vfs::stat(path).is_ok());
                    match beside {
                        Some(path) => path,
                        None => package_or_local(pd, &app_dir, &dep),
                    }
                } else {
                    return None;
                };
                pending.push((dep, child));
                continue;
            }
        };
        let base = module.base;
        crate::serial_verbose_println!("wxe loader: loaded '{}' base={:#x} size={:#x}", path, base, module.size);
        {
            let mut table = WXE_PROCESSES.lock();
            let process = table.iter_mut().find(|p| p.pd == pd)?;
            process.modules.push(WxeProcessModule {
                explicit_refs: u32::from(pending.len() == 1),
                pinned: pending.len() > 1,
                path: module.name,
                size: module.size,
                base,
                name: dll.clone(),
            });
        }
        #[cfg(target_arch = "x86_64")]
        debugger::library_loaded(base);
        pending.pop();
        if pending.is_empty() || entry != 0 {
            if !write_user_u64(callback, entry) {
                return None;
            }
            // One is never an aligned module base. It requests a retry
            // of the original LoadLibrary after successful attachment.
            return Some(if pending.is_empty() { base } else { 1 });
        }
    }
    None
}

const ASSEMBLY_FILE: u32 = 0x031e;

/// DOS path of a DLL the process's side-by-side manifests bind, in UTF-16.
/// Returns its length without the terminator, 0 if the name is not bound.
fn assembly_file(name: u64, out: u64, capacity: u32) -> u32 {
    let Some(name) = read_wxe_string(name, true) else { return 0 };
    let name = normalize_module_name(&name);
    let path = current_process_pd().and_then(|pd| {
        let table = WXE_PROCESSES.lock();
        let process = table.iter().find(|p| p.pd == pd)?;
        process.assemblies.iter().find(|(dll, _)| *dll == name).map(|(_, path)| path.clone())
    });
    let Some(path) = path else { return 0 };
    let bytes: Vec<u8> = crt::native_to_dos_path(&path).encode_utf16().chain(core::iter::once(0))
        .flat_map(u16::to_le_bytes).collect();
    let units = bytes.len() as u32 / 2;
    if out != 0 && (units > capacity
        || !crate::syscall::handlers::helpers::copy_to_user_bytes(out, &bytes, bytes.len()))
    {
        return 0;
    }
    units - 1
}

fn plugin_failure(base: u64) -> u64 {
    if let Some(pd) = current_process_pd() {
        #[cfg(target_arch = "x86_64")]
        let loader = threads::loader(pd);
        #[cfg(target_arch = "x86_64")]
        let _guard = loader.as_ref().map(|l| l.lock());
        let mut table = WXE_PROCESSES.lock();
        if let Some(proc) = table.iter_mut().find(|p| p.pd == pd) {
            // Reserve the slot until process teardown, as the failed
            // plugin's code may still be on the user stack.
            if let Some(module) = proc.modules.iter_mut().find(|m| m.base == base) {
                module.name.clear();
            }
            #[cfg(target_arch = "x86_64")]
            proc.workers.modules.retain(|m| m.base != base);
        }
    }
    write_user_u32(last_error_address(), 1114); // ERROR_DLL_INIT_FAILED
    0
}

fn wxe_get_proc_address(module_base: u64, proc_name_or_ordinal: u64) -> u64 {
    if module_base == 0 {
        write_user_u32(last_error_address(), 6); // ERROR_INVALID_HANDLE
        return 0;
    }
    let address = if proc_name_or_ordinal <= 0xFFFF {
        resolve_user_export_by_ordinal(module_base, proc_name_or_ordinal as u16, 0)
    } else {
        read_user_cstr_owned(proc_name_or_ordinal, MAX_WXE_SYMBOL_BYTES)
            .and_then(|name| {
                let found = resolve_user_export_by_name(module_base, &name, 0);
                #[cfg(target_arch = "x86_64")]
                let found = found.or_else(|| contract_export(module_base, &name));
                found
            })
    };
    address.unwrap_or_else(|| {
        // Delay loaders report this thread error if an optional import is absent.
        #[cfg(target_arch = "x86_64")]
        if proc_name_or_ordinal <= 0xFFFF {
            crate::serial_println!("wxe: no export #{} in module {:#x}", proc_name_or_ordinal, module_base);
        } else if let Some(name) = read_user_cstr_owned(proc_name_or_ordinal, MAX_WXE_SYMBOL_BYTES) {
            crate::serial_println!("wxe: no export {} in module {:#x}", name, module_base);
        }
        write_user_u32(last_error_address(), 127); // ERROR_PROC_NOT_FOUND
        0
    })
}

const DELETE_ACCESS: u64 = 0x1_0000;

/// A new handle goes to child processes only if the program asked for that.
fn wxe_create_file(regs: &SyscallRegs, name_ptr: u64, desired_access: u64, wide: bool) -> u64 {
    // 32-bit programs pass no attributes here, see open_file in runtime.c.
    let inherit = match security::attributes(regs.r9) {
        Ok((_, inherit)) => inherit,
        Err(error) => {
            write_user_u32(last_error_address(), error);
            return INVALID_HANDLE_VALUE;
        }
    };
    let handle = open_for_program(regs, name_ptr, desired_access, wide);
    if handle != INVALID_HANDLE_VALUE {
        #[cfg(target_arch = "x86_64")]
        if handles::inheritance_flags(handle, 2, !inherit as u64).is_some() {
            return handle;
        }
        if let Some(fd) = map_fd_handle(handle).filter(|&fd| fd > 2) {
            crate::task::scheduler::current_fd_set_cloexec(fd, !inherit);
        }
    }
    handle
}

fn open_for_program(regs: &SyscallRegs, name_ptr: u64, desired_access: u64, wide: bool) -> u64 {
    let Some(name) = read_wxe_string(name_ptr, wide) else {
        return INVALID_HANDLE_VALUE;
    };
    // Win64 arguments occupy eight-byte slots, but dwCreationDisposition
    // is a DWORD. The compiler may leave the upper half of the slot stale.
    let Some(creation) = stack_arg(regs, 5).map(|n| n as u32 as u64) else {
        return INVALID_HANDLE_VALUE;
    };
    if !(CREATE_NEW..=TRUNCATE_EXISTING).contains(&creation) {
        return INVALID_HANDLE_VALUE;
    }
    let overlapped = stack_arg(regs, 6).unwrap_or(0) & 0x4000_0000 != 0;
    // FILE_FLAG_DELETE_ON_CLOSE asks for DELETE access by itself.
    let temporary = stack_arg(regs, 6).unwrap_or(0) & 0x0400_0000 != 0;
    let desired_access = if temporary { desired_access | DELETE_ACCESS } else { desired_access };
    if mailslot::local(&name) {
        let flags = stack_arg(regs, 6).unwrap_or(0) as u32;
        return mailslot::client(&name, desired_access as u32, creation, flags).unwrap_or_else(|error| {
            write_user_u32(last_error_address(), error);
            INVALID_HANDLE_VALUE
        });
    }
    if named_pipe::local(&name) {
        let opened = pipe_files::open(&name, creation).unwrap_or_else(|| {
            named_pipe::client(&name, desired_access as u32, creation, stack_arg(regs, 6).unwrap_or(0) as u32)
        });
        return opened.unwrap_or_else(|error| {
            named_pipe::refused(&name, error);
            write_user_u32(last_error_address(), error);
            INVALID_HANDLE_VALUE
        });
    }
    // The attributes that belong to a new file from the start.
    let marks = stack_arg(regs, 6).unwrap_or(0) as u32 & 0x27;
    // Nobody could remove a new read-only file that is to go with its handle.
    let stuck = temporary && marks & 1 != 0 && creation != OPEN_EXISTING && creation != TRUNCATE_EXISTING
        && files::file_attributes(name_ptr, wide).is_err();
    if stuck || creation == CREATE_ALWAYS && files::would_unhide(name_ptr, marks, wide) {
        trace::answered("open", &name, 5);
        write_user_u32(last_error_address(), 5); // ERROR_ACCESS_DENIED
        return INVALID_HANDLE_VALUE;
    }
    // FILE_FLAG_OPEN_REPARSE_POINT addresses a link instead of its target.
    let link = if creation == OPEN_EXISTING && stack_arg(regs, 6).unwrap_or(0) & 0x0020_0000 != 0 {
        files::open_reparse_point(&name, desired_access, regs.r8 as u32)
    } else {
        None
    };
    let opened = match link {
        Some(link) => link.map(|handle| (handle, FILE_OPENED)),
        None => open_wxe_file_handle(&name, desired_access, creation, regs.r8 as u32, overlapped),
    };
    // A folder opens only with FILE_FLAG_BACKUP_SEMANTICS.
    let opened = opened.and_then(|(handle, info)| {
        if stack_arg(regs, 6).unwrap_or(0) & 0x0200_0000 == 0 && files::is_folder(handle) {
            nt_close(handle);
            return Err(STATUS_ACCESS_DENIED);
        }
        Ok((handle, info))
    });
    match opened {
        Ok((handle, info)) => {
            // Only for a new file. This handle keeps the access it was opened with.
            if info == FILE_CREATED && marks & 7 != 0 {
                if let Err(error) = files::set_attributes(name_ptr, marks, wide) {
                    trace::answered("attributes of the new", &name, error);
                }
            }
            if temporary {
                sharing::delete_on_close(handle);
            }
            if matches!(creation, CREATE_ALWAYS | OPEN_ALWAYS) {
                write_user_u32(last_error_address(), if info == FILE_CREATED { 0 } else { 183 });
            }
            trace::answered("open", &name, 0);
            handle
        }
        Err(status) => {
            let error = match status {
                STATUS_OBJECT_NAME_INVALID => 123,
                STATUS_OBJECT_NAME_NOT_FOUND => 2,
                STATUS_OBJECT_PATH_NOT_FOUND => 3,
                STATUS_OBJECT_NAME_COLLISION => 80,
                sharing::VIOLATION => 32,
                STATUS_USER_MAPPED_FILE => 1224,
                STATUS_INVALID_PARAMETER => 87,
                STATUS_NO_MEMORY => 8,
                _ => 5,
            };
            trace::answered("open", &name, error);
            write_user_u32(last_error_address(), error);
            INVALID_HANDLE_VALUE
        }
    }
}

fn wxe_get_file_attributes(name_ptr: u64, wide: bool) -> u64 {
    files::file_attributes(name_ptr, wide).unwrap_or_else(|error| {
        trace::answered("attributes", &read_wxe_string(name_ptr, wide).unwrap_or_default(), error);
        write_user_u32(last_error_address(), error);
        INVALID_FILE_ATTRIBUTES
    })
}

fn nt_create_file(
    regs: &SyscallRegs,
    file_handle_ptr: u64,
    desired_access: u64,
    object_attributes: u64,
    io_status: u64,
) -> u32 {
    let path = match object_path::read(object_attributes) {
        Ok(path) => path,
        Err(status) => {
            write_io_status(io_status, status, 0);
            return status;
        }
    };
    // NT CreateDisposition numbers differ from Win32. In particular
    // FILE_CREATE (2) must never be treated as CREATE_ALWAYS (2).
    let creation = match stack_arg(regs, 8).map(|arg| arg as u32) {
        Some(1) => OPEN_EXISTING,     // FILE_OPEN
        Some(2) => CREATE_NEW,        // FILE_CREATE
        Some(3) => OPEN_ALWAYS,       // FILE_OPEN_IF
        Some(4) => TRUNCATE_EXISTING, // FILE_OVERWRITE
        Some(5) => CREATE_ALWAYS,     // FILE_OVERWRITE_IF
        _ => {
            // FILE_SUPERSEDE also needs DELETE access and replacement
            // semantics, which the current VFS bridge cannot supply.
            write_io_status(io_status, STATUS_NOT_IMPLEMENTED, 0);
            return STATUS_NOT_IMPLEMENTED;
        }
    };
    let (Some(share), Some(options)) = (stack_arg(regs, 7), stack_arg(regs, 9)) else { return STATUS_ACCESS_VIOLATION };
    let temporary = options & 0x1000 != 0; // FILE_DELETE_ON_CLOSE
    if temporary && desired_access & DELETE_ACCESS == 0 {
        write_io_status(io_status, STATUS_INVALID_PARAMETER, 0);
        return STATUS_INVALID_PARAMETER;
    }
    let status = nt_open_path(&path, desired_access, creation, share as u32, options, file_handle_ptr, io_status);
    if temporary && status == STATUS_SUCCESS {
        if let Some(handle) = read_user_u64(file_handle_ptr) {
            sharing::delete_on_close(handle);
        }
    }
    status
}

fn nt_open_file(
    regs: &SyscallRegs,
    file_handle_ptr: u64,
    desired_access: u64,
    object_attributes: u64,
    io_status: u64,
) -> u32 {
    let path = match object_path::read(object_attributes) {
        Ok(path) => path,
        Err(status) => {
            write_io_status(io_status, status, 0);
            return status;
        }
    };
    let (Some(share), Some(options)) = (stack_arg(regs, 5), stack_arg(regs, 6)) else { return STATUS_ACCESS_VIOLATION };
    nt_open_path(&path, desired_access, OPEN_EXISTING, share as u32, options, file_handle_ptr, io_status)
}

/// A restricted program does not learn whether a closed path exists, what it
/// is, or whether somebody uses it. The worker of the graphics service opens the
/// files of its driver, but only to read them: a handle that may delete would
/// let the kernel remove the file when the worker ends.
fn refuse_closed(native: &str, desired_access: u64, creation: u64) -> Result<(), u32> {
    use crate::fs::vfs::confined;
    let found = if only_reads(desired_access, creation) { confined::query(native) } else { confined::read(native) };
    match found {
        Err(crate::fs::vfs::FsError::PermissionDenied) => Err(STATUS_ACCESS_DENIED),
        _ => Ok(()),
    }
}

/// Reading, executing, attributes and waiting, in an existing file
pub(crate) fn only_reads(desired_access: u64, creation: u64) -> bool {
    const READING: u64 = 0x8000_0000 | 0x2000_0000 | 0x10_0000 | 0x2_0000 | 0x80 | 0x20 | 0x8 | 0x1;
    desired_access & !READING == 0 && creation == OPEN_EXISTING
}

/// Whether the name is what FILE_DIRECTORY_FILE or FILE_NON_DIRECTORY_FILE
/// asks for. A missing directory is made here. Returns how to open the name
/// afterwards, and whether it is new.
fn nt_open_kind(path: &str, desired_access: u64, creation: u64, options: u64) -> Result<(u64, bool), u32> {
    const DIRECTORY: u64 = 0x1;
    const NO_DIRECTORY: u64 = 0x40;
    let (wanted, unwanted) = (options & DIRECTORY != 0, options & NO_DIRECTORY != 0);
    if !wanted && !unwanted || is_null_device(path) || is_console_input_name(path) || is_console_output_name(path) {
        return Ok((creation, false));
    }
    if wanted && (unwanted || matches!(creation, CREATE_ALWAYS | TRUNCATE_EXISTING)) {
        return Err(STATUS_INVALID_PARAMETER);
    }
    // Missing names and refused paths get their status from the open itself.
    let Some(native) = dos_path_to_native(path) else { return Ok((creation, false)) };
    refuse_closed(&native, desired_access, creation)?;
    match crate::fs::vfs::stat(&native) {
        Ok(_) if creation == CREATE_NEW => Err(STATUS_OBJECT_NAME_COLLISION),
        Ok(found) => match found.file_type == crate::fs::file::FileType::Directory {
            true if unwanted => Err(0xC000_00BA),  // STATUS_FILE_IS_A_DIRECTORY
            false if wanted => Err(0xC000_0103),   // STATUS_NOT_A_DIRECTORY
            _ => Ok((creation, false)),
        },
        Err(crate::fs::vfs::FsError::NotFound) if wanted && creation != OPEN_EXISTING => {
            match files::make_directory(path, None) {
                Ok(_) => Ok((OPEN_EXISTING, true)),
                Err(183) if creation == OPEN_ALWAYS => Ok((OPEN_EXISTING, false)),
                Err(183) => Err(STATUS_OBJECT_NAME_COLLISION),
                Err(3) => Err(STATUS_OBJECT_PATH_NOT_FOUND),
                Err(112) => Err(0xC000_007F), // STATUS_DISK_FULL
                Err(123) => Err(STATUS_OBJECT_NAME_INVALID),
                Err(_) => Err(STATUS_ACCESS_DENIED),
            }
        }
        Err(_) => Ok((creation, false)),
    }
}

fn nt_open_path(
    path: &str,
    desired_access: u64,
    creation: u64,
    share: u32,
    options: u64,
    file_handle_ptr: u64,
    io_status: u64,
) -> u32 {
    // Validate outputs before any operation that might truncate an existing file.
    let valid = crate::syscall::handlers::helpers::is_user_range_accessible;
    if !valid(file_handle_ptr, 8) || !valid(io_status, 16) {
        return STATUS_ACCESS_VIOLATION;
    }
    // Before a folder is made: a refused request leaves nothing behind.
    if !sharing::valid(share) {
        write_io_status(io_status, STATUS_INVALID_PARAMETER, 0);
        return STATUS_INVALID_PARAMETER;
    }
    let opened = nt_open_kind(path, desired_access, creation, options).and_then(|(creation, new)| {
        open_wxe_file_handle(path, desired_access, creation, share, false)
            .map(|(handle, info)| (handle, if new { FILE_CREATED } else { info }))
    });
    let (status, info) = match opened {
        Ok((handle, info)) if write_user_u64(file_handle_ptr, handle) => (STATUS_SUCCESS, info),
        Ok((handle, _)) => {
            nt_close(handle);
            (STATUS_ACCESS_VIOLATION, 0)
        }
        Err(status) => (status, 0),
    };
    write_io_status(io_status, status, info);
    status
}

fn nt_query_information_file(
    regs: &SyscallRegs,
    file_handle: u64,
    io_status: u64,
    file_info: u64,
    length: u64,
) -> u32 {
    let class = stack_arg(regs, 5).unwrap_or(5) as u32;
    if class == 16 {
        // FileModeInformation: whether the handle waits for its transfers
        const FILE_SYNCHRONOUS_IO_NONALERT: u32 = 0x20;
        let overlapped = match (named_pipe::lookup(file_handle), map_fd_handle(file_handle)) {
            (Some(end), _) => Some(end.overlapped),
            (None, Some(fd)) => sharing::io(fd).map(|io| io.overlapped)
                .or_else(|| (fd <= 2 || crate::task::scheduler::current_fd_get(fd).is_some()).then_some(false)),
            _ => None,
        };
        let status = match overlapped {
            None => STATUS_INVALID_HANDLE,
            Some(_) if length < 4 => 0xc000_0004, // STATUS_INFO_LENGTH_MISMATCH
            Some(overlapped) => {
                let mode = if overlapped { 0 } else { FILE_SYNCHRONOUS_IO_NONALERT };
                if write_user_u32(file_info, mode) { STATUS_SUCCESS } else { STATUS_ACCESS_VIOLATION }
            }
        };
        write_io_status(io_status, status, if status == STATUS_SUCCESS { 4 } else { 0 });
        return status;
    }
    if class != 5 {
        write_io_status(io_status, STATUS_NOT_IMPLEMENTED, 0);
        return STATUS_NOT_IMPLEMENTED;
    }
    let Some(fd) = map_fd_handle(file_handle) else {
        write_io_status(io_status, STATUS_INVALID_HANDLE, 0);
        return STATUS_INVALID_HANDLE;
    };
    if length < 24 || !crate::syscall::handlers::helpers::is_user_range_accessible(file_info, 24) {
        write_io_status(io_status, STATUS_ACCESS_VIOLATION, 0);
        return STATUS_ACCESS_VIOLATION;
    }
    let (size, is_dir) = match crate::task::scheduler::current_fd_get(fd) {
        Some(entry) => match entry.kind {
            crate::fs::fd_table::FdKind::File { global_id } => {
                match crate::fs::vfs::fstat(global_id) {
                    Ok((file_type, size, _pos, _mtime)) => (
                        size as u64,
                        file_type == crate::fs::file::FileType::Directory,
                    ),
                    Err(_) => {
                        write_io_status(io_status, STATUS_INVALID_HANDLE, 0);
                        return STATUS_INVALID_HANDLE;
                    }
                }
            }
            _ => (0, false),
        },
        None if fd <= 2 => (0, false),
        None => {
            write_io_status(io_status, STATUS_INVALID_HANDLE, 0);
            return STATUS_INVALID_HANDLE;
        }
    };

    unsafe {
        write_u64_raw(file_info, 0, size);
        write_u64_raw(file_info, 8, size);
        write_u32_raw(file_info, 16, 1);
        write_u8_raw(file_info, 20, 0);
        write_u8_raw(file_info, 21, if is_dir { 1 } else { 0 });
        write_u16_raw(file_info, 22, 0);
    }
    write_io_status(io_status, STATUS_SUCCESS, 24);
    STATUS_SUCCESS
}

const FILE_OPENED: u64 = 1;
const FILE_CREATED: u64 = 2;
const FILE_OVERWRITTEN: u64 = 3;

fn open_wxe_file_handle(
    path: &str, desired_access: u64, creation: u64, share: u32, overlapped: bool,
) -> Result<(u64, u64), u32> {
    if is_console_input_name(path) {
        return crt::open_console(true).map(|h| (h, FILE_OPENED)).ok_or(STATUS_NO_MEMORY);
    }
    if is_console_output_name(path) {
        return crt::open_console(false).map(|h| (h, FILE_OPENED)).ok_or(STATUS_NO_MEMORY);
    }
    if is_null_device(path) {
        use crate::fs::{fd_table::FdKind, file::FileFlags, vfs};
        // Every disposition opens the device and any sharing mode is fine.
        let flags = FileFlags { read: true, write: true, append: false, create: false, truncate: false, sync: false };
        let global_id = vfs::open_posix("/dev/null", flags, None).map_err(|_| STATUS_OBJECT_NAME_NOT_FOUND)?;
        return match crate::task::scheduler::current_fd_alloc_windows(FdKind::File { global_id }) {
            Some(fd) => Ok((fd as u64, FILE_OPENED)),
            None => {
                vfs::decref(global_id);
                Err(STATUS_NO_MEMORY)
            }
        };
    }
    if files::forbidden_name(path) {
        return Err(STATUS_OBJECT_NAME_INVALID);
    }
    let native = dos_path_to_native(path).ok_or(STATUS_OBJECT_NAME_NOT_FOUND)?;
    refuse_closed(&native, desired_access, creation)?;
    let reservation = sharing::Reservation::acquire(&native, desired_access, share)?;
    let wants_write = (desired_access & (GENERIC_WRITE | GENERIC_ALL | FILE_WRITE_DATA)) != 0;
    let append_only = !wants_write && (desired_access & FILE_APPEND_DATA) != 0;
    let create = matches!(creation, CREATE_NEW | CREATE_ALWAYS | OPEN_ALWAYS);
    let truncate = matches!(creation, CREATE_ALWAYS | TRUNCATE_EXISTING);
    if truncate && !wants_write {
        return Err(STATUS_ACCESS_DENIED);
    }
    if truncate && crate::fs::vfs::mapped::viewed(&native) {
        return Err(STATUS_USER_MAPPED_FILE);
    }
    if creation == CREATE_NEW {
        match crate::fs::vfs::stat(&native) {
            Ok(_) => return Err(STATUS_OBJECT_NAME_COLLISION),
            Err(crate::fs::vfs::FsError::NotFound) => {}
            Err(_) => return Err(STATUS_ACCESS_DENIED),
        }
    }
    let flags = crate::fs::file::FileFlags {
        read: true,
        write: wants_write || append_only,
        append: append_only,
        create,
        truncate,
        sync: false,
    };

    // Try the existing-file operation directly, avoiding a separate stat
    // and a second path walk for the common case of opening an existing file.
    use crate::fs::vfs::{self, FsError};
    let mut info = match creation {
        CREATE_NEW => FILE_CREATED,
        CREATE_ALWAYS | TRUNCATE_EXISTING => FILE_OVERWRITTEN,
        _ => FILE_OPENED,
    };
    let create_file = || {
        let mode = files::inherited_directory_mode(&native)?;
        vfs::open_posix(&native, flags, mode)
    };
    let global_id = if matches!(creation, OPEN_ALWAYS | CREATE_ALWAYS) {
        let existing = crate::fs::file::FileFlags { create: false, ..flags };
        match vfs::open_posix(&native, existing, None) {
            Err(FsError::NotFound) => {
                info = FILE_CREATED;
                create_file()
            }
            result => result,
        }
    } else if create {
        create_file()
    } else {
        vfs::open_posix(&native, flags, None)
    }.map_err(|e| match e {
        // Programs create the folder when the error names the path.
        FsError::NotFound if files::folder_missing(&native) => STATUS_OBJECT_PATH_NOT_FOUND,
        FsError::NotFound => STATUS_OBJECT_NAME_NOT_FOUND,
        _ => STATUS_ACCESS_DENIED,
    })?;
    match crate::task::scheduler::current_fd_alloc_windows(crate::fs::fd_table::FdKind::File { global_id })
    {
        Some(fd) => reservation.attach(fd, overlapped).inspect_err(|_| {
            crate::syscall::handlers::sys_close(fd);
        }),
        None => {
            crate::fs::vfs::decref(global_id);
            Err(STATUS_NO_MEMORY)
        }
    }.map(|handle| (handle, info))
}

fn read_unicode_string(ptr: u64) -> Option<String> {
    if ptr == 0 {
        return None;
    }
    let len_bytes = read_user_u16(ptr)? as usize;
    let buffer = read_user_u64(ptr.checked_add(8)?)?;
    if len_bytes == 0 || len_bytes > MAX_WXE_STRING * 2 || (len_bytes & 1) != 0 {
        return None;
    }
    let bytes = crate::syscall::handlers::helpers::copy_user_bytes(
        buffer, len_bytes, MAX_WXE_STRING * 2,
    )?;
    let units = bytes.chunks_exact(2).map(|p| u16::from_le_bytes([p[0], p[1]]));
    core::char::decode_utf16(units).collect::<Result<String, _>>().ok()
}

fn service_name(nr: u32) -> &'static str {
    match nr {
        WXE_NT_TERMINATE_PROCESS => "NtTerminateProcess",
        WXE_NT_TERMINATE_THREAD => "NtTerminateThread",
        WXE_NT_CLOSE => "NtClose",
        WXE_NT_READ_FILE => "NtReadFile",
        WXE_NT_WRITE_FILE => "NtWriteFile",
        WXE_NT_DELAY_EXECUTION => "NtDelayExecution",
        WXE_NT_QUERY_SECTION => "NtQuerySection",
        WXE_NT_QUERY_SYSTEM_INFORMATION => "NtQuerySystemInformation",
        WXE_NT_QUERY_SYSTEM_TIME => "NtQuerySystemTime",
        WXE_NT_QUERY_PERFORMANCE_COUNTER => "NtQueryPerformanceCounter",
        WXE_NT_ALLOCATE_VIRTUAL_MEMORY => "NtAllocateVirtualMemory",
        WXE_NT_FREE_VIRTUAL_MEMORY => "NtFreeVirtualMemory",
        WXE_NT_PROTECT_VIRTUAL_MEMORY => "NtProtectVirtualMemory",
        WXE_NT_QUERY_INFORMATION_PROCESS => "NtQueryInformationProcess",
        WXE_NT_QUERY_INFORMATION_THREAD => "NtQueryInformationThread",
        WXE_NT_CREATE_FILE => "NtCreateFile",
        WXE_NT_OPEN_FILE => "NtOpenFile",
        WXE_NT_QUERY_INFORMATION_FILE => "NtQueryInformationFile",
        WXE_PRIV_GET_MODULE_HANDLE_A => "WxeGetModuleHandleA",
        WXE_PRIV_GET_MODULE_HANDLE_W => "WxeGetModuleHandleW",
        WXE_PRIV_GET_PROC_ADDRESS => "WxeGetProcAddress",
        WXE_PRIV_LOAD_LIBRARY_A => "WxeLoadLibraryA",
        WXE_PRIV_LOAD_LIBRARY_W => "WxeLoadLibraryW",
        WXE_PRIV_CREATE_FILE_A => "WxeCreateFileA",
        WXE_PRIV_CREATE_FILE_W => "WxeCreateFileW",
        WXE_PRIV_GET_FILE_ATTRIBUTES_A => "WxeGetFileAttributesA",
        WXE_PRIV_GET_FILE_ATTRIBUTES_W => "WxeGetFileAttributesW",
        WXE_PRIV_GET_FILE_SIZE_EX => "WxeGetFileSizeEx",
        WXE_PRIV_SET_FILE_POINTER_EX => "WxeSetFilePointerEx",
        WXE_PRIV_MESSAGE_BOX_A => "MessageBoxA",
        WXE_PRIV_MESSAGE_BOX_W => "MessageBoxW",
        _ => "unknown",
    }
}

fn nt_query_information_process(
    process_handle: u64,
    class: u64,
    info_ptr: u64,
    info_len: u64,
) -> u32 {
    if process_handle != 0 && process_handle != NT_CURRENT_PROCESS {
        return match handles::process_basics(process_handle) {
            Ok(of) if class == 0 => write_foreign_basic_info(info_ptr, info_len, of),
            Ok(_) => STATUS_NOT_IMPLEMENTED,
            Err(status) => status,
        };
    }
    match class {
        0 => write_process_basic_info(info_ptr, info_len),
        _ => STATUS_NOT_IMPLEMENTED,
    }
}

/// ProcessHandleTable: the handle values of the caller as 32-bit numbers.
/// Returns the status and the bytes that the whole list takes.
#[cfg(target_arch = "x86_64")]
fn write_handle_table(ptr: u64, len: u64) -> (u32, u32) {
    let bytes: Vec<u8> = handles::own_handles().into_iter().flat_map(u32::to_le_bytes).collect();
    let status = if len < bytes.len() as u64 {
        0xc000_0004 // STATUS_INFO_LENGTH_MISMATCH
    } else if !crate::syscall::handlers::helpers::copy_to_user_bytes(ptr, &bytes, bytes.len()) {
        STATUS_ACCESS_VIOLATION
    } else {
        STATUS_SUCCESS
    };
    (status, bytes.len() as u32)
}

fn nt_query_information_thread(
    thread_handle: u64,
    class: u64,
    info_ptr: u64,
    info_len: u64,
) -> u32 {
    if thread_handle != 0 && thread_handle != NT_CURRENT_THREAD {
        return STATUS_INVALID_HANDLE;
    }
    match class {
        0 => write_thread_basic_info(info_ptr, info_len),
        _ => STATUS_NOT_IMPLEMENTED,
    }
}

/// Distance of a process from the normal priority.
fn priority_boost(pd: Option<u64>) -> i8 {
    WXE_PROCESSES.lock().iter().find(|p| Some(p.pd) == pd).map_or(0, |p| p.boost)
}

/// PROCESS_BASIC_INFORMATION of the process behind a handle.
fn write_foreign_basic_info(ptr: u64, len: u64, of: (u32, u32, u64, i8)) -> u32 {
    let (pid, code, peb, boost) = of;
    if len < 48 {
        return 0xc000_0004; // STATUS_INFO_LENGTH_MISMATCH
    }
    let cpus = crate::arch::hal::cpu_count().clamp(1, 64) as u32;
    let parent = if peb == 0 { 0 } else { crate::task::scheduler::get_thread_parent_tid(pid) };
    let fields = [
        u64::from(code),
        peb,
        u64::MAX >> (64 - cpus),
        (8 + i64::from(boost)) as u64,
        u64::from(pid),
        u64::from(parent),
    ];
    for (i, value) in fields.into_iter().enumerate() {
        if !write_user_u64(ptr + 8 * i as u64, value) {
            return STATUS_ACCESS_VIOLATION;
        }
    }
    STATUS_SUCCESS
}

fn write_process_basic_info(ptr: u64, len: u64) -> u32 {
    if len < 48 || !crate::syscall::handlers::helpers::is_user_range_accessible(ptr, 48) {
        return STATUS_ACCESS_VIOLATION;
    }
    let tid = crate::task::scheduler::current_tid() as u64;
    let parent = crate::task::scheduler::current_parent_tid() as u64;
    use crate::task::scheduler::affinity::{access, Target};
    let mask = access(Target::Process, None).unwrap_or(0);
    let priority = 8 + priority_boost(current_process_pd()) as i32;
    unsafe {
        write_u32_raw(ptr, 0, STATUS_SUCCESS);
        write_u32_raw(ptr, 4, 0);
        write_u64_raw(ptr, 8, current_process_peb_base());
        write_u64_raw(ptr, 16, mask);
        write_i32_raw(ptr, 24, priority);
        write_u32_raw(ptr, 28, 0);
        write_u64_raw(ptr, 32, tid);
        write_u64_raw(ptr, 40, parent);
    }
    STATUS_SUCCESS
}

fn write_thread_basic_info(ptr: u64, len: u64) -> u32 {
    if len < 48 || !crate::syscall::handlers::helpers::is_user_range_accessible(ptr, 48) {
        return STATUS_ACCESS_VIOLATION;
    }
    let tid = crate::task::scheduler::current_tid() as u64;
    use crate::task::scheduler::affinity::{access, Target};
    let mask = access(Target::Thread, None).unwrap_or(0);
    let priority = 8 + priority_boost(current_process_pd()) as i32;
    unsafe {
        write_u32_raw(ptr, 0, STATUS_SUCCESS);
        write_u32_raw(ptr, 4, 0);
        write_u64_raw(ptr, 8, current_process_teb_base());
        write_u64_raw(ptr, 16, tid);
        write_u64_raw(ptr, 24, tid);
        write_u64_raw(ptr, 32, mask);
        write_i32_raw(ptr, 40, priority);
        write_i32_raw(ptr, 44, priority);
    }
    STATUS_SUCCESS
}

fn current_process_pd() -> Option<u64> {
    crate::task::scheduler::current_thread_page_directory().map(|pd| pd.as_u64())
}

/// Only the native launcher selects the compatibility view. Children inherit
/// the kernel-owned value even when CreateProcess replaces their environment.
pub(crate) fn child_nt_build() -> u32 {
    // Windows 10 22H2. It has the system files and calls of 19041.
    const DEFAULT: u32 = shared_data::DEFAULT_BUILD;
    let Some(pd) = current_process_pd() else { return DEFAULT };
    if let Some(parent) = WXE_PROCESSES.lock().iter().find(|p| p.pd == pd) {
        return parent.nt_build;
    }
    match crate::task::env::get(pd, "WXE_COMPAT_BUILD").as_deref() {
        Some("17763") => 17763,
        Some("19041") => 19041,
        _ => DEFAULT,
    }
}

/// The desktop hands its language to every program in LANG. Windows programs
/// get their own environment, so the launcher's value is kept beside it.
pub(crate) fn child_language() -> u16 {
    let Some(pd) = current_process_pd() else { return 0x409 };
    if let Some(parent) = WXE_PROCESSES.lock().iter().find(|p| p.pd == pd) {
        return parent.language;
    }
    language_id(crate::task::env::get(pd, "LANG").as_deref().unwrap_or(""))
}

/// The languages of the desktop, see `apply_language` in the compositor.
fn language_id(name: &str) -> u16 {
    match name.split(['_', '-', '.']).next().unwrap_or("") {
        "de" | "gsw" => 0x407, // programs have no texts in Swiss German
        "fr" => 0x40c,
        "it" => 0x410,
        "es" => 0xc0a,
        "pl" => 0x415,
        _ => 0x409,
    }
}

fn current_process_peb_base() -> u64 {
    let Some(pd) = current_process_pd() else {
        return WXE_PEB_BASE;
    };
    let table = WXE_PROCESSES.lock();
    table
        .iter()
        .find(|proc| proc.pd == pd)
        .map(|proc| proc.peb_base)
        .unwrap_or(WXE_PEB_BASE)
}

fn last_error_address() -> u64 {
    let i386 = crate::task::scheduler::current_thread_abi()
        == crate::task::abi::AbiPersonality::WindowsI386;
    current_process_teb_base() + if i386 { 0x34 } else { 0x68 }
}

fn current_process_teb_base() -> u64 {
    #[cfg(target_arch = "x86_64")]
    {
        let teb = if crate::task::scheduler::current_thread_abi()
            == crate::task::abi::AbiPersonality::WindowsI386
        {
            crate::task::scheduler::current_thread_linux_fs_base()
        } else {
            crate::task::scheduler::current_thread_windows_gs_base()
        };
        if teb != 0 {
            return teb;
        }
    }
    let Some(pd) = current_process_pd() else {
        return WXE_TEB_BASE;
    };
    let table = WXE_PROCESSES.lock();
    table
        .iter()
        .find(|proc| proc.pd == pd)
        .map(|proc| proc.teb_base)
        .unwrap_or(WXE_TEB_BASE)
}

// An owned dialog belongs to the existing host so the compositor blocks
// input to its window. Standalone message boxes get their own native child.
fn message_box(owner: u64, text: u64, caption: u64, flags: u32, wide: bool) -> u64 {
    let read = |ptr, default: &str| {
        if ptr == 0 { Some(default.to_string()) } else { read_wxe_string(ptr, wide) }
    };
    let (Some(text), Some(caption)) = (read(text, ""), read(caption, "Error")) else {
        return 0;
    };
    show_message_box(owner, &text, &caption, flags)
}

/// ARGS_MAX of the window host, with the terminator.
const MAX_BOX_ARGUMENTS: usize = 4095;

fn show_message_box(owner: u64, text: &str, caption: &str, flags: u32) -> u64 {
    if background::refuses_question() {
        // logd takes this over to the system log.
        crate::serial_println!("wxe: a service has a message: {}: {}", background::Line(caption, 60), background::Line(text, 300));
        return 0;
    }
    if owner != 0 {
        match ui::dialog_owner(owner) {
            None => return 0,
            Some((window, true)) => return ui::dialog(window, flags, caption, text).unwrap_or(0),
            // The window of another thread keeps its own requests. The box
            // appears beside it, and only the calling thread waits.
            Some((_, false)) => {}
        }
    }
    let mut args = alloc::format!("wxeui {} {} {}{}", flags, caption.len(), caption, text);
    // Show the beginning of a text beyond the limit of program arguments.
    let mut end = args.len().min(MAX_BOX_ARGUMENTS);
    while !args.is_char_boundary(end) {
        end -= 1;
    }
    args.truncate(end);
    let Ok(tid) = crate::task::loader::load_and_run_with_args(
        "/System/bin/wxeui", "wxeui", &args,
    ) else {
        return 0;
    };
    match crate::task::scheduler::waitpid(tid) {
        id @ (1..=7 | 10 | 11) => id as u64,
        _ => 0,
    }
}

fn read_wxe_string(ptr: u64, wide: bool) -> Option<String> {
    if wide {
        read_user_utf16_z(ptr, MAX_WXE_STRING)
    } else {
        read_user_cstr_owned(ptr, MAX_WXE_STRING)
    }
}

/// CreateProcess accepts 32767 characters and the terminator.
const MAX_COMMAND_LINE: usize = 32768;
fn read_command_line(ptr: u64, wide: bool) -> Option<String> {
    if wide {
        read_user_utf16_z(ptr, MAX_COMMAND_LINE)
    } else {
        read_user_cstr_owned(ptr, MAX_COMMAND_LINE)
    }
}

fn read_user_cstr_owned(ptr: u64, max_len: usize) -> Option<String> {
    let mut data = files::terminated(ptr, max_len, false)?;
    data.pop();
    codepage::ansi_decode(data, ansi_only())
}

/// Whether narrow text of the caller always uses page 1252.
fn ansi_only() -> bool {
    crate::task::scheduler::current_thread_abi() == crate::task::abi::AbiPersonality::WindowsI386
}

fn read_user_utf16_z(ptr: u64, max_units: usize) -> Option<String> {
    let data = files::terminated(ptr, max_units.checked_mul(2)?, true)?;
    let units = data[..data.len() - 2].chunks_exact(2)
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]));
    Some(core::char::decode_utf16(units).map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER)).collect())
}

pub(crate) fn normalize_module_name(name: &str) -> String {
    let trimmed = name
        .rsplit(|c| c == '\\' || c == '/')
        .next()
        .unwrap_or(name)
        .trim();
    let mut out = String::new();
    for byte in trimmed.bytes() {
        out.push(byte.to_ascii_lowercase() as char);
    }
    if !out.is_empty() && !out.ends_with(".dll") && !out.ends_with(".exe") && !out.ends_with(".drv") {
        out.push_str(".dll");
    }
    // The CRT API set contracts share the same state and exports. Keep
    // private command-interpreter routes on their own compatibility DLL.
    match out.as_str() {
        "api-ms-win-crt-runtime-l1-1-0.dll"
        | "api-ms-win-crt-heap-l1-1-0.dll"
        | "api-ms-win-crt-conio-l1-1-0.dll"
        | "api-ms-win-crt-process-l1-1-0.dll"
        | "api-ms-win-crt-math-l1-1-0.dll"
        | "api-ms-win-crt-convert-l1-1-0.dll"
        | "api-ms-win-crt-environment-l1-1-0.dll"
        | "api-ms-win-crt-utility-l1-1-0.dll"
        | "api-ms-win-crt-filesystem-l1-1-0.dll"
        | "api-ms-win-crt-stdio-l1-1-0.dll" => String::from("ucrtbase.dll"),
        _ => out,
    }
}

/// `aos`, see `handlers::commands`
const AOS: u32 = 0x0340;

#[cfg(target_arch = "x86_64")]
// Windows limits single variables to 32767 characters, not the block.
fn child_environment(mut ptr: u64) -> Option<Vec<String>> {
    let mut entries = Vec::new();
    let mut left = MAX_ENVIRONMENT;
    loop {
        let data = files::terminated(ptr, left, true)?;
        if data.len() == 2 {
            if entries.is_empty() && read_user_u16(ptr.checked_add(2)?)? != 0 {
                return None;
            }
            return Some(entries);
        }
        let units = data[..data.len() - 2].chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]));
        let entry: String = core::char::decode_utf16(units).collect::<Result<_, _>>().ok()?;
        // A per-drive current directory starts with an additional '='.
        if !entry.trim_start_matches('=').contains('=') {
            return None;
        }
        entries.push(entry);
        left -= data.len();
        ptr = ptr.checked_add(data.len() as u64)?;
    }
}

/// A null lpEnvironment copies the caller's current Windows variables,
/// including SetEnvironmentVariable updates since the PEB was created.
#[cfg(target_arch = "x86_64")]
fn inherited_environment() -> Option<Vec<String>> {
    let entries: Vec<String> = core::str::from_utf8(&variables_of(current_process_pd()?)).ok()?
        .split_terminator('\0').map(String::from).collect();
    entries.iter().all(|entry| entry.trim_start_matches('=').contains('=')).then_some(entries)
}

/// All variables of a process as "NAME=value", each with a terminator.
fn variables_of(pd: u64) -> Vec<u8> {
    let mut data = alloc::vec![0u8; 4096];
    loop {
        let len = crate::task::env::list(pd, &mut data);
        if len <= data.len() {
            data.truncate(len);
            return data;
        }
        data = alloc::vec![0u8; len];
    }
}

/// Create a new WXE address space. The regular Windows loader enforces
/// file access, PE validation, identity and capabilities for the child.
#[cfg(target_arch = "x86_64")]
fn spawn_child(image: u64, tail: u64, mode: u32, options: u64, service: Option<(u16, u16)>) -> u64 {
    use crate::task::{loader, scheduler};
    // Bit 0 selects wide arguments. Bits 1 and 2 select a directory
    // and a Unicode environment. Bit 3 requests the above-normal class.
    // Bit 4 adds a bounded Win64 PROC_THREAD_ATTRIBUTE_HANDLE_LIST.
    // Bit 5 requires a child without user shadow stacks. This is a
    // precondition, never a request to change a CPU or loader setting.
    // Bit 6 adds a handle with all rights in the upper half of the result.
    // Bit 7 leaves the first thread suspended.
    // Bit 8 starts the process with the limits of a restricted token.
    // Bit 9 marks a requested window state in bits 10 to 13.
    // Bit 14 gives a console program a window of its own. Bit 15 leaves its
    // redirected standard streams as they are. Bit 15 alone selects the
    // pseudo console in the eighth slot of the spawn options.
    // Bits 16 and 17 request the idle (1), below-normal (2) or normal (3) class.
    // Bit 18 begins a new process group.
    // Bit 19 adds the whole command line, which the program sees unchanged.
    if mode & !0xfffff != 0 || !super::syscall_capability_allowed(super::SYS_SPAWN)
        || restrict::spawn_forbidden()
    {
        return 0;
    }
    let limits = if mode & 256 != 0 {
        let Some(limits) = options.checked_add(40).and_then(read_user_u64).and_then(restrict::child_limits)
            else { return 0 };
        Some(limits)
    } else {
        None
    };
    if mode & 32 != 0 {
        #[cfg(target_arch = "x86_64")]
        {
            const CR4_CET: u64 = 1 << 23;
            // WXE has no per-image CET opt-out. Refuse even a potentially
            // enabled supervisor-only CET configuration conservatively.
            if unsafe { crate::arch::x86::virt::read_cr4() } & CR4_CET != 0 {
                return 0;
            }
        }
        #[cfg(not(target_arch = "x86_64"))]
        return 0;
    }
    let wide = mode & 1 != 0;
    let Some((console, streams)) = console::spawn_options(mode, options) else { return 0 };
    let environment = if mode & 4 != 0 {
        let Some(entries) = options.checked_add(16).and_then(read_user_u64).and_then(child_environment)
            else { return 0 };
        Some(entries)
    } else {
        let Some(mut entries) = inherited_environment() else { return 0 };
        if service.is_some() {
            // The variables of the starter are its own business.
            entries = crate::task::loader::service_environment(entries);
        }
        if service.is_some() || crt::machine_temp() {
            let scope = if service.is_some() {
                crate::task::loader::windows_temp::ExecutionTemp::default()
            } else {
                let Some(pd) = current_process_pd() else { return 0 };
                let table = WXE_PROCESSES.lock();
                let Some(process) = table.iter().find(|p| p.pd == pd) else { return 0 };
                process.execution_temp.clone()
            };
            scope.apply(&mut entries);
        }
        Some(entries)
    };
    let directory = if mode & 2 != 0 {
        let Some(dir) = options.checked_add(8).and_then(read_user_u64) else { return 0 };
        let Some(native) = read_wxe_string(dir, wide).and_then(|s| dos_path_to_native(&s)) else {
            return 0;
        };
        if native.len() >= 512 || !matches!(crate::fs::vfs::stat(&native),
            Ok(st) if st.file_type == crate::fs::file::FileType::Directory)
        {
            return 0;
        }
        Some(native)
    } else {
        None
    };
    let Some(path) = read_wxe_string(image, wide).and_then(|s| dos_path_to_native(&s)) else {
        return 0;
    };
    let args = if tail == 0 {
        String::new()
    } else if let Some(s) = read_command_line(tail, wide) {
        s
    } else {
        return 0;
    };
    let exact = if mode & 0x80000 != 0 {
        let Some(line) = options.checked_add(48).and_then(read_user_u64).and_then(|at| read_command_line(at, wide))
            else { return 0 };
        // The list of processes shows the arguments. They are the end of this
        // line, so that nobody sees anything else than the program gets.
        if !line.ends_with(args.as_str()) {
            return 0;
        }
        Some(line)
    } else {
        None
    };
    let name = path.rsplit('/').next().unwrap_or("windows");
    let stdio = if service.is_some() { loader::SpawnStdio::NONE } else { loader::SpawnStdio {
        stdout_pipe: scheduler::current_thread_stdout_pipe(),
        stdin_pipe: scheduler::current_thread_stdin_pipe(),
        pty_id: scheduler::current_thread_pty_id(),
        ..loader::SpawnStdio::NONE
    } };
    #[cfg(target_arch = "x86_64")]
    let mut handle = 0;
    #[cfg(target_arch = "x86_64")]
    let result = {
        // Copy once. The descriptors and object slots must be selected by
        // the same list even when the parent has multiple active threads.
        let mut selected = Vec::new();
        if mode & 16 != 0 {
            let Some(list) = options.checked_add(24).and_then(read_user_u64) else { return 0 };
            let Some(count) = options.checked_add(32).and_then(read_user_u64) else { return 0 };
            if streams == 0 || !(1..=4096).contains(&count)
                || selected.try_reserve_exact(count as usize).is_err() {
                return 0;
            }
            for i in 0..count {
                let Some(handle) = list.checked_add(i * 8).and_then(read_user_u64) else { return 0 };
                if handle > u32::MAX as u64 {
                    return 0;
                }
                selected.push(handle);
            }
            selected.sort_unstable();
            selected.dedup();
        }
        let inherited = if streams == 0 {
            None
        } else {
            let mut fds = [0; 3];
            for (i, dst) in fds.iter_mut().enumerate() {
                let Some(fd) = read_user_u32(streams.wrapping_add(i as u64 * 4)) else {
                    return 0;
                };
                *dst = fd;
            }
            let split = selected.partition_point(|h| *h < handles::BASE32);
            let filtered = !selected.is_empty();
            let Some(files) = scheduler::InheritedFiles::capture(fds, filtered.then_some(&selected[..split])) else {
                return 0;
            };
            Some((files, filtered.then_some(&selected[split..])))
        };
        loader::load_windows_child(&path, name, loader::CommandLine { args: &args, exact: exact.as_deref() }, stdio, inherited, directory.as_deref(), environment,
            priority::of_child(mode, priority_boost(current_process_pd())),
            (mode & 64 != 0).then_some(&mut handle), mode & 128 != 0, limits,
            (mode & 512 != 0).then_some((mode >> 10 & 15) as u8),
            console,
            service.map(|ids| loader::windows::approval::Account { ids, approved: None }),
            mode & 0x40000 != 0)
    };
    #[cfg(not(target_arch = "x86_64"))]
    let result = loader::load_and_run_windows_with_args_stdio(&path, name, &args, stdio, service);
    #[cfg(not(target_arch = "x86_64"))]
    let handle = 0u64;
    match result {
        Ok(tid) => tid as u64 | handle << 32,
        Err(e) => {
            crate::serial_verbose_println!("wxe: child image rejected ({}): {}", e, path);
            #[cfg(target_arch = "x86_64")]
            if e == loader::JOB_FULL {
                write_user_u32(last_error_address(), 1816); // ERROR_NOT_ENOUGH_QUOTA
            } else if e == loader::windows::approval::NEEDED {
                write_user_u32(last_error_address(), 740); // ERROR_ELEVATION_REQUIRED
            }
            0
        }
    }
}

/// Remember how the creator of a process wants its first window to appear.
pub(crate) fn set_startup_show(pd: u64, show: Option<u8>) {
    if let Some(process) = WXE_PROCESSES.lock().iter_mut().find(|p| p.pd == pd) {
        process.startup_show = show;
    }
}

/// The file that a path of a program means.
fn dos_path_to_native(path: &str) -> Option<String> {
    let mut native = dos_path_as_written(path)?;
    if crt::is_pe32() {
        if let Some(rest) = below_sysnative(&native) {
            native = alloc::format!("{}/Windows/System32{}", WXE_DRIVE_C_ROOT, rest);
        }
    }
    let native = places::real(native);
    #[cfg(target_arch = "x86_64")]
    let native = appv::view(native);
    Some(native)
}

/// The same without a look at the files, for calls that only change the text.
/// The alias `Sysnative` stays, since its target has another name. So do the
/// folders of the user: everything is still below the folder of drive C.
fn dos_path_as_written(path: &str) -> Option<String> {
    let mut raw = path.trim();
    if raw.is_empty() {
        return None;
    }
    if raw.starts_with('/') {
        return Some(crate::fs::path::normalize(raw));
    }
    if let Some(rest) = raw.strip_prefix("\\\\?\\") {
        raw = rest;
    }
    if let Some(rest) = raw.strip_prefix("\\??\\") {
        raw = rest;
    }
    if let Some(rest) = raw.strip_prefix("\\\\.\\") {
        raw = rest;
    }

    let mut native = String::new();
    let bytes = raw.as_bytes();
    if bytes.len() >= 2 && bytes[1] == b':' && bytes[0].is_ascii_alphabetic() {
        if bytes[0].to_ascii_uppercase() != b'C' {
            return None;
        }
        raw = &raw[2..];
        if raw.starts_with('\\') || raw.starts_with('/') {
            native.push_str(WXE_DRIVE_C_ROOT);
            raw = &raw[1..];
        } else {
            // C: and C:name use the working directory, there is no other drive.
            native.push_str(&working_directory()?);
        }
    } else if raw.starts_with('\\') {
        native.push_str(WXE_DRIVE_C_ROOT);
        raw = &raw[1..];
    } else {
        native.push_str(&working_directory()?);
    }

    if !raw.is_empty() {
        if !native.ends_with('/') {
            native.push('/');
        }
        for ch in raw.chars() {
            native.push(if ch == '\\' { '/' } else { ch });
        }
    }
    Some(crate::fs::path::normalize(&native))
}

/// The working directory as if everything was on drive C, so that `..` leads
/// where the program expects it.
fn working_directory() -> Option<String> {
    let mut buf = [0u8; 512];
    let n = crate::task::scheduler::current_thread_cwd(&mut buf);
    let dir = core::str::from_utf8(&buf[..n]).ok()?;
    Some(alloc::format!("{WXE_DRIVE_C_ROOT}{}", places::shown(dir)))
}

/// The part after `C:\Windows\Sysnative`. This alias exists only for 32-bit
/// programs and leads them to the system directory of 64-bit programs.
fn below_sysnative(native: &str) -> Option<&str> {
    const ALIAS: &str = "/windows/sysnative";
    let path = native.strip_prefix(WXE_DRIVE_C_ROOT)?;
    let rest = path.get(ALIAS.len()..)?;
    (path[..ALIAS.len()].eq_ignore_ascii_case(ALIAS) && (rest.is_empty() || rest.starts_with('/')))
        .then_some(rest)
}

fn is_console_input_name(name: &str) -> bool {
    name.eq_ignore_ascii_case("CONIN$") || name.eq_ignore_ascii_case("CON")
}

fn is_console_output_name(name: &str) -> bool {
    name.eq_ignore_ascii_case("CONOUT$")
        || name.eq_ignore_ascii_case("CON")
}

fn is_null_device(name: &str) -> bool {
    let name = ["\\\\.\\", "\\\\?\\", "\\??\\"].iter().find_map(|p| name.strip_prefix(p)).unwrap_or(name);
    name.strip_suffix(':').unwrap_or(name).eq_ignore_ascii_case("NUL")
}

struct UserExportDirectory {
    export_rva: u32,
    export_size: u32,
    ordinal_base: u32,
    number_of_functions: u32,
    number_of_names: u32,
    address_of_functions: u32,
    address_of_names: u32,
    address_of_ordinals: u32,
}

fn read_user_export_directory(module_base: u64) -> Option<UserExportDirectory> {
    if read_user_u16(module_base)? != 0x5A4D {
        return None;
    }
    let pe_off = read_user_u32(module_base + 0x3C)? as u64;
    let pe = module_base.checked_add(pe_off)?;
    if read_user_u32(pe)? != 0x0000_4550 {
        return None;
    }
    let coff = pe + 4;
    let opt = coff + 20;
    // The directory count and the directories move with the optional header.
    let dirs = match (read_user_u16(coff)?, read_user_u16(opt)?) {
        (0x8664, 0x20B) => opt + 112,
        (0x014C, 0x10B) => opt + 96,
        _ => return None,
    };
    let number_of_rva_and_sizes = read_user_u32(dirs - 4)?;
    if number_of_rva_and_sizes == 0 {
        return None;
    }
    let export_rva = read_user_u32(dirs)?;
    let export_size = read_user_u32(dirs + 4)?;
    if export_rva == 0 || export_size == 0 {
        return None;
    }
    let dir = module_base.checked_add(export_rva as u64)?;
    Some(UserExportDirectory {
        export_rva,
        export_size,
        ordinal_base: read_user_u32(dir + 16)?,
        number_of_functions: read_user_u32(dir + 20)?,
        number_of_names: read_user_u32(dir + 24)?,
        address_of_functions: read_user_u32(dir + 28)?,
        address_of_names: read_user_u32(dir + 32)?,
        address_of_ordinals: read_user_u32(dir + 36)?,
    })
}

/// Names are sorted by their bytes. A program start compares thousands of them.
fn compare_export_name(at: u64, name: &str) -> Option<core::cmp::Ordering> {
    if name.is_ascii() {
        return crate::syscall::handlers::helpers::compare_user_cstr(at, name.as_bytes(), MAX_WXE_SYMBOL_BYTES);
    }
    Some(read_user_cstr_owned(at, MAX_WXE_SYMBOL_BYTES)?.as_str().cmp(name))
}

pub(crate) fn resolve_user_export_by_name(module_base: u64, name: &str, depth: u32) -> Option<u64> {
    if depth > MAX_WXE_FORWARD_DEPTH {
        return None;
    }
    let export = read_user_export_directory(module_base)?;
    if export.number_of_names as usize > MAX_WXE_EXPORTS {
        return None;
    }
    let (mut lo, mut hi) = (0, export.number_of_names);
    while lo < hi {
        let idx = lo + (hi - lo) / 2;
        let name_rva =
            read_user_u32(module_base + export.address_of_names as u64 + idx as u64 * 4)?;
        match compare_export_name(module_base + name_rva as u64, name)? {
            core::cmp::Ordering::Less => lo = idx + 1,
            core::cmp::Ordering::Greater => hi = idx,
            core::cmp::Ordering::Equal => {
                let at = module_base + export.address_of_ordinals as u64 + idx as u64 * 2;
                let ordinal_index = read_user_u16(at)? as u32;
                return resolve_user_export_by_ordinal_index(module_base, &export, ordinal_index, depth);
            }
        }
    }
    None
}

pub(crate) fn resolve_user_export_by_ordinal(
    module_base: u64,
    ordinal: u16,
    depth: u32,
) -> Option<u64> {
    let export = read_user_export_directory(module_base)?;
    let ordinal = ordinal as u32;
    if ordinal < export.ordinal_base {
        return None;
    }
    resolve_user_export_by_ordinal_index(module_base, &export, ordinal - export.ordinal_base, depth)
}

fn resolve_user_export_by_ordinal_index(
    module_base: u64,
    export: &UserExportDirectory,
    ordinal_index: u32,
    depth: u32,
) -> Option<u64> {
    if depth > MAX_WXE_FORWARD_DEPTH
        || ordinal_index >= export.number_of_functions
        || export.number_of_functions as usize > MAX_WXE_EXPORTS
    {
        return None;
    }
    let function_rva =
        read_user_u32(module_base + export.address_of_functions as u64 + ordinal_index as u64 * 4)?;
    if function_rva == 0 {
        return None; // Hole in a sparse export table, not a pointer to the DOS header.
    }
    let export_end = export.export_rva.checked_add(export.export_size)?;
    if function_rva >= export.export_rva && function_rva < export_end {
        let forwarder = read_user_cstr_owned(module_base + function_rva as u64, 512)?;
        resolve_user_forwarder(&forwarder, depth + 1)
    } else {
        module_base.checked_add(function_rva as u64)
    }
}

fn resolve_user_forwarder(target: &str, depth: u32) -> Option<u64> {
    let dot = target.find('.')?;
    let mut module_name = String::from(&target[..dot]);
    if !module_name.ends_with(".dll") && !module_name.ends_with(".DLL") {
        module_name.push_str(".dll");
    }
    let export_name = &target[dot + 1..];
    let module_base = lookup_current_module_base(&module_name)?;
    if let Some(ordinal) = export_name.strip_prefix('#') {
        let ordinal = parse_decimal_u16(ordinal)?;
        resolve_user_export_by_ordinal(module_base, ordinal, depth)
    } else {
        resolve_user_export_by_name(module_base, export_name, depth)
    }
}

/// Register a dependency that needs neither TLS nor a DllMain call.
/// Reserve one entry for the importing plugin.
#[cfg(target_arch = "x86_64")]
pub(crate) fn register_leaf_module(module: WxeProcessModuleInit) -> Option<()> {
    let pd = current_process_pd()?;
    let name = normalize_module_name(&module.name);
    let mut processes = WXE_PROCESSES.lock();
    let process = processes.iter_mut().find(|p| p.pd == pd)?;
    if process.modules.len() + 1 >= MAX_WXE_MODULES_PER_PROCESS
        || process.modules.iter().any(|m| m.name == name)
    {
        return None;
    }
    let base = module.base;
    process.modules.push(WxeProcessModule {
        explicit_refs: 0,
        pinned: true,
        path: module.name,
        size: module.size,
        base,
        name,
    });
    drop(processes);
    debugger::library_loaded(base);
    Some(())
}

pub(crate) fn lookup_current_module_base(name: &str) -> Option<u64> {
    let pd = current_process_pd()?;
    let wanted = normalize_module_name(name);
    let table = WXE_PROCESSES.lock();
    let proc = table.iter().find(|proc| proc.pd == pd)?;
    proc.modules
        .iter()
        .find(|module| module.name.eq_ignore_ascii_case(&wanted))
        .map(|module| module.base)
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

fn map_fd_handle(handle: u64) -> Option<u32> {
    match handle {
        STD_INPUT_HANDLE => Some(0),
        STD_OUTPUT_HANDLE => Some(1),
        STD_ERROR_HANDLE => Some(2),
        h if handles::is_object_handle(h) => None,
        h if h <= u32::MAX as u64 => Some(h as u32),
        _ => None,
    }
}

fn is_syscall_error(value: u32) -> bool {
    value == u32::MAX || (value as i32) < 0
}

fn write_io_status(ptr: u64, status: u32, information: u64) {
    if ptr == 0 || !crate::syscall::handlers::helpers::is_user_range_accessible(ptr, 16) {
        return;
    }
    unsafe {
        write_u32_raw(ptr, 0, status);
        write_u32_raw(ptr, 4, 0);
        write_u64_raw(ptr, 8, information);
    }
}

fn stack_arg(regs: &SyscallRegs, one_based_arg: u32) -> Option<u64> {
    if one_based_arg <= 4 {
        return None;
    }
    let offset = 8 + 32 + (one_based_arg as u64 - 5) * 8;
    read_user_u64(regs.rsp.checked_add(offset)?)
}

fn read_user_u16(ptr: u64) -> Option<u16> {
    crate::syscall::handlers::helpers::read_user_array(ptr).map(u16::from_le_bytes)
}

fn read_user_u32(ptr: u64) -> Option<u32> {
    crate::syscall::handlers::helpers::read_user_array(ptr).map(u32::from_le_bytes)
}

fn read_user_u64(ptr: u64) -> Option<u64> {
    crate::syscall::handlers::helpers::read_user_array(ptr).map(u64::from_le_bytes)
}

fn read_user_i64(ptr: u64) -> Option<i64> {
    read_user_u64(ptr).map(|v| v as i64)
}

fn write_user_u32(ptr: u64, value: u32) -> bool {
    crate::syscall::handlers::helpers::copy_to_user_bytes(ptr, &value.to_le_bytes(), 4)
}

fn write_user_u64(ptr: u64, value: u64) -> bool {
    crate::syscall::handlers::helpers::copy_to_user_bytes(ptr, &value.to_le_bytes(), 8)
}

unsafe fn write_u32_raw(base: u64, off: u64, value: u32) {
    core::ptr::write_unaligned((base + off) as *mut u32, value);
}

unsafe fn write_u8_raw(base: u64, off: u64, value: u8) {
    core::ptr::write_unaligned((base + off) as *mut u8, value);
}

unsafe fn write_u16_raw(base: u64, off: u64, value: u16) {
    core::ptr::write_unaligned((base + off) as *mut u16, value);
}

unsafe fn write_i32_raw(base: u64, off: u64, value: i32) {
    core::ptr::write_unaligned((base + off) as *mut i32, value);
}

unsafe fn write_u64_raw(base: u64, off: u64, value: u64) {
    core::ptr::write_unaligned((base + off) as *mut u64, value);
}

fn align_up(value: u64, align: u64) -> u64 {
    value
        .checked_add(align - 1)
        .map(|v| v & !(align - 1))
        .unwrap_or(u64::MAX)
}
