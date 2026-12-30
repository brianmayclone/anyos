//! App-manifest permission system.
//!
//! Each thread carries a `CapSet` bitmask that gates which syscalls it may invoke.
//! `.app` bundles declare capabilities in Info.conf (`capabilities=network,audio,...`).
//! CLI programs inherit a default set from their parent (capped at `CAP_DEFAULT`).
//! The kernel checks capabilities in `dispatch_inner()` before invoking any handler.

use crate::syscall;

/// Capability bitmask type — each bit represents one permission category.
pub type CapSet = u32;

// ---- Individual capability bits ----

pub const CAP_FILESYSTEM: CapSet = 1 << 0;
pub const CAP_NETWORK: CapSet = 1 << 1;
pub const CAP_AUDIO: CapSet = 1 << 2;
pub const CAP_DISPLAY: CapSet = 1 << 3;
pub const CAP_DEVICE: CapSet = 1 << 4;
pub const CAP_PROCESS: CapSet = 1 << 5;
pub const CAP_PIPE: CapSet = 1 << 6;
pub const CAP_SHM: CapSet = 1 << 7;
pub const CAP_EVENT: CapSet = 1 << 8;
pub const CAP_COMPOSITOR: CapSet = 1 << 9;
pub const CAP_SYSTEM: CapSet = 1 << 10;
pub const CAP_DLL: CapSet = 1 << 11;
pub const CAP_THREAD: CapSet = 1 << 12;
pub const CAP_MANAGE_PERMS: CapSet = 1 << 13;
pub const CAP_DEBUG: CapSet = 1 << 14;
/// Hypervisor — create and run VMs via the VT-x / AMD-V interface.
/// Must be declared explicitly in Info.conf (`capabilities=hypervisor`).
pub const CAP_HYPERVISOR: CapSet = 1 << 15;
/// Access the user's spooler and release jobs to the configured printer.
pub const CAP_PRINT: CapSet = 1 << 16;

/// Only authorizes requesting the desktop's per-use camera grant.
pub const CAP_CAMERA: CapSet = 1 << 17;

// ---- Predefined sets ----

/// All capabilities — for system apps (compositor, terminal, finder).
pub const CAP_ALL: CapSet = (1 << 18) - 1; // bits 0..17

/// Default for CLI programs spawned from terminal.
pub const CAP_DEFAULT: CapSet =
    CAP_FILESYSTEM | CAP_PROCESS | CAP_PIPE | CAP_EVENT | CAP_DLL | CAP_THREAD;

/// Infrastructure capabilities every GUI app needs — granted without user consent.
pub const CAP_AUTO_GRANTED: CapSet = CAP_DLL | CAP_THREAD | CAP_SHM | CAP_EVENT | CAP_PIPE;

/// Capabilities that require explicit user consent on first launch.
pub const CAP_SENSITIVE: CapSet = CAP_FILESYSTEM
    | CAP_NETWORK
    | CAP_AUDIO
    | CAP_DISPLAY
    | CAP_DEVICE
    | CAP_PROCESS
    | CAP_SYSTEM
    | CAP_HYPERVISOR
    | CAP_PRINT
    | CAP_COMPOSITOR;

/// Rights over the computer itself and over other programs. A sandbox and a
/// service of an approved installation have none of them.
pub const CAP_OF_THE_SYSTEM: CapSet =
    CAP_DEVICE | CAP_COMPOSITOR | CAP_SYSTEM | CAP_MANAGE_PERMS | CAP_DEBUG | CAP_HYPERVISOR;

/// What the limits of a thread leave of its capabilities. A command of a foreign
/// program may ask about the computer, as every program of an ordinary user.
pub(crate) fn of_thread(caps: CapSet, limits: &super::restriction::Limits) -> CapSet {
    let kept = if limits.command && !limits.current.is_locked() { caps & CAP_SYSTEM } else { 0 };
    within(caps, limits.current) | kept
}

/// What a sandbox leaves of the capabilities of a thread.
pub fn within(caps: CapSet, limits: super::restriction::Restriction) -> CapSet {
    if limits.is_none() {
        return caps;
    }
    let shared = CAP_NETWORK | CAP_AUDIO | CAP_DISPLAY | CAP_PROCESS | CAP_PRINT | CAP_CAMERA;
    caps & !CAP_OF_THE_SYSTEM & !if limits.is_locked() { shared } else { 0 }
}

/// What the user decided about an app.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Decision {
    pub granted: CapSet,
    /// What the user was asked about. Files of earlier versions do not say it,
    /// then what is not granted may be refused or new.
    pub asked: Option<CapSet>,
}

impl Decision {
    /// Whether an app with these capabilities has to ask (again).
    pub fn leaves_open(&self, declared: CapSet) -> bool {
        declared & CAP_SENSITIVE & !(self.granted | self.asked.unwrap_or(0)) != 0
    }
}

/// What a bundle that is no part of the system can ask for. Managing the rights
/// of apps would make every question pointless.
pub fn of_user(declared: CapSet) -> CapSet {
    declared & !(CAP_MANAGE_PERMS | CAP_DEBUG)
}

/// The capabilities of an app bundle. `privileged`: its launcher has all of
/// them, such as the desktop session, and starts apps nobody was asked about.
/// A refusal holds for every launcher.
pub fn of_bundle(declared: CapSet, decision: Option<Decision>, privileged: bool) -> CapSet {
    match decision {
        Some(d) if privileged => declared & (d.granted | !CAP_SENSITIVE),
        None if privileged && declared & (CAP_HYPERVISOR | CAP_PRINT) == 0 => declared,
        // Camera access is always authorized for a single request
        // by the desktop broker, never by a persisted permission.
        d => CAP_AUTO_GRANTED | declared & (d.map_or(0, |d| d.granted) | CAP_CAMERA),
    }
}

/// Parse a comma-separated capability string into a bitmask.
///
/// Recognized names: `all`, `filesystem`, `network`, `audio`, `display`, `device`,
/// `process`, `pipe`, `shm`, `event`, `compositor`, `system`, `dll`, `thread`,
/// `manage_perms`, `debug`, `hypervisor`, `print`, `camera`.
/// Unknown names are silently ignored.
pub fn parse_capabilities(s: &str) -> CapSet {
    let mut caps: CapSet = 0;
    for part in s.split(',') {
        let name = part.trim();
        caps |= match name {
            "all" => CAP_ALL,
            "filesystem" => CAP_FILESYSTEM,
            "network" => CAP_NETWORK,
            "audio" => CAP_AUDIO,
            "display" => CAP_DISPLAY,
            "device" => CAP_DEVICE,
            "process" => CAP_PROCESS,
            "pipe" => CAP_PIPE,
            "shm" => CAP_SHM,
            "event" => CAP_EVENT,
            "compositor" => CAP_COMPOSITOR,
            "system" => CAP_SYSTEM,
            "dll" => CAP_DLL,
            "thread" => CAP_THREAD,
            "manage_perms" => CAP_MANAGE_PERMS,
            "debug" => CAP_DEBUG,
            "hypervisor" => CAP_HYPERVISOR,
            "print" => CAP_PRINT,
            "camera" => CAP_CAMERA,
            _ => 0,
        };
    }
    caps
}

/// Return the capability bit(s) required to invoke a given syscall.
///
/// Returns `0` for always-allowed syscalls (EXIT, GETPID, YIELD, SLEEP, etc.).
/// The caller checks `(thread_caps & required) == required`.
pub fn required_cap(syscall_num: u32) -> CapSet {
    match syscall_num {
        // Always allowed — basic process lifecycle + info
        syscall::SYS_EXIT
        | syscall::SYS_GETPID
        | syscall::SYS_YIELD
        | syscall::SYS_SLEEP
        | syscall::SYS_SBRK
        | syscall::SYS_GETARGS
        | syscall::SYS_TIME
        | syscall::SYS_UPTIME
        | syscall::SYS_TICK_HZ
        | syscall::SYS_GETENV
        | syscall::SYS_KBD_GET_LAYOUT
        | syscall::SYS_KBD_LIST_LAYOUTS
        | syscall::SYS_RANDOM
        | syscall::SYS_ISATTY
        | syscall::SYS_MMAP
        | syscall::SYS_MUNMAP
        | syscall::SYS_GETUID
        | syscall::SYS_GETGID
        | syscall::SYS_AUTHENTICATE
        | syscall::SYS_LISTUSERS
        | syscall::SYS_LISTGROUPS
        | syscall::SYS_DIRECTORY_PROFILE
        | syscall::SYS_GETUSERNAME
        | syscall::SYS_SET_IDENTITY
        | syscall::SYS_TASK_LIMIT
        | syscall::SYS_GET_CAPABILITIES
        // Shared memory — always allowed (GUI apps need SHM for window surfaces,
        // per-process size limits enforced in the SHM subsystem)
        | syscall::SYS_SHM_CREATE
        | syscall::SYS_SHM_MAP
        | syscall::SYS_SHM_MAP_TRANSFER
        | syscall::SYS_SHM_UNMAP
        | syscall::SYS_SHM_DESTROY
        // Crash info — always allowed
        | syscall::SYS_GET_CRASH_INFO
        // Uptime (TSC-based ms) — always allowed
        | syscall::SYS_UPTIME_MS
        // A program may always give up something
        | syscall::SYS_LOCAL_ONLY
        // Waiting for memory that the program can read anyway
        | syscall::SYS_WORD
        // Display queries (read-only) — always allowed
        | syscall::SYS_SCREEN_SIZE
        | syscall::SYS_GPU_INFO
        | syscall::SYS_GPU_HAS_ACCEL
        | syscall::SYS_GPU_HAS_HW_CURSOR
        // GPU 3D acceleration — always allowed (contexts/surfaces are GPU-isolated)
        | syscall::SYS_GPU_3D_SUBMIT
        | syscall::SYS_GPU_COMPUTE
        | syscall::SYS_GPU_VENUS
        | syscall::SYS_GPU_VULKAN // asks for CAP_DISPLAY itself
        | syscall::SYS_GPU_3D_QUERY
        | syscall::SYS_GPU_3D_SYNC
        | syscall::SYS_GPU_3D_SURFACE_DMA
        | syscall::SYS_GPU_3D_SURFACE_WRITE
        | syscall::SYS_GPU_3D_SURFACE_DMA_READ => 0,

        // Filesystem — requires CAP_FILESYSTEM (included in CAP_DEFAULT for CLI programs)
        syscall::SYS_OPEN
        | syscall::SYS_READ
        | syscall::SYS_WRITE
        | syscall::SYS_CLOSE
        | syscall::SYS_READDIR
        | syscall::SYS_READDIR_LONG
        | syscall::SYS_STAT
        | syscall::SYS_LSTAT
        | syscall::SYS_MKDIR
        | syscall::SYS_UNLINK
        | syscall::SYS_TRUNCATE
        | syscall::SYS_SYMLINK
        | syscall::SYS_READLINK
        | syscall::SYS_MOUNT
        | syscall::SYS_UMOUNT
        | syscall::SYS_LIST_MOUNTS
        | syscall::SYS_STATFS
        | syscall::SYS_LSEEK
        | syscall::SYS_FSTAT
        | syscall::SYS_CHDIR
        | syscall::SYS_GETCWD
        | syscall::SYS_CHMOD
        | syscall::SYS_CHOWN
        | syscall::SYS_WXE_ADOPT
        | syscall::SYS_WXE_REGISTRY
        | syscall::SYS_SET_FILE_TIME
        | syscall::SYS_FILE_SIZE
        | syscall::SYS_RENAME
        | syscall::SYS_FTRUNCATE => CAP_FILESYSTEM,
        syscall::SYS_SMB_MOUNT_PRIVATE => CAP_FILESYSTEM | CAP_NETWORK,

        // Networking
        syscall::SYS_NET_CONFIG
        | syscall::SYS_NET_PING
        | syscall::SYS_NET_PING6
        | syscall::SYS_NET_DHCP
        | syscall::SYS_NET_DNS
        | syscall::SYS_SMB_DFS
        | syscall::SYS_NET_DNS6
        | syscall::SYS_NET_ARP
        | syscall::SYS_WIFI
        | syscall::SYS_NET_POLL => CAP_NETWORK,

        // TCP
        syscall::SYS_TCP_CONNECT
        | syscall::SYS_TCP_CONNECT_V6
        | syscall::SYS_TCP_LISTEN
        | syscall::SYS_TCP_LISTEN_LOCAL
        | syscall::SYS_TCP_ACCEPT
        | syscall::SYS_TCP_ACCEPT_NOWAIT
        | syscall::SYS_TCP_ACCEPT_V6
        | syscall::SYS_TCP_SEND
        | syscall::SYS_TCP_RECV
        | syscall::SYS_TCP_CLOSE
        | syscall::SYS_TCP_STATUS
        | syscall::SYS_TCP_RECV_AVAILABLE
        | syscall::SYS_TCP_SHUTDOWN_WR => CAP_NETWORK,

        // UDP
        syscall::SYS_UDP_BIND
        | syscall::SYS_UDP_UNBIND
        | syscall::SYS_UDP_SENDTO
        | syscall::SYS_UDP_SENDTO_V6
        | syscall::SYS_UDP_RECVFROM
        | syscall::SYS_UDP_RECVFROM_V6
        | syscall::SYS_UDP_SET_OPT => CAP_NETWORK,

        // Audio
        syscall::SYS_AUDIO_WRITE
        | syscall::SYS_AUDIO_CTL => CAP_AUDIO,

        // Display / GPU (privileged — modify resolution, capture screen)
        syscall::SYS_SET_RESOLUTION
        | syscall::SYS_LIST_RESOLUTIONS
        | syscall::SYS_GPU_VIDEO
        | syscall::SYS_SCREEN_RECORD
        | syscall::SYS_CAPTURE_SCREEN => CAP_DISPLAY,

        // Raw devices
        syscall::SYS_DEVLIST
        | syscall::SYS_DEVOPEN
        | syscall::SYS_DEVCLOSE
        | syscall::SYS_DEVREAD
        | syscall::SYS_DEVWRITE
        | syscall::SYS_DEVIOCTL
        | syscall::SYS_IRQWAIT => CAP_DEVICE,

        // Process management
        syscall::SYS_SPAWN_STREAMS | syscall::SYS_SPAWN_REDIRECTED | syscall::SYS_SPAWN_FILES => CAP_PROCESS | CAP_PIPE,
        syscall::SYS_SPAWN
        | syscall::SYS_LXE_SPAWN
        | syscall::SYS_WXE_SPAWN
        | syscall::SYS_MXE_SPAWN
        | syscall::SYS_KILL
        | syscall::SYS_WAITPID
        | syscall::SYS_TRY_WAITPID
        | syscall::SYS_SET_PRIORITY => CAP_PROCESS,

        syscall::SYS_PRINT_RPC => CAP_PRINT,
        syscall::SYS_CAMERA => CAP_CAMERA,

        // Pipes
        syscall::SYS_PIPE_CREATE
        | syscall::SYS_PIPE_WAIT_READABLE
        | syscall::SYS_PIPE_READ
        | syscall::SYS_PIPE_WRITE
        | syscall::SYS_PIPE_CLOSE
        | syscall::SYS_PIPE_OPEN
        | syscall::SYS_PTY_HANG_UP // checks the owner of the terminal itself
        | syscall::SYS_PIPE_LIST => CAP_PIPE,

        // Event bus
        syscall::SYS_EVT_SYS_SUBSCRIBE
        | syscall::SYS_EVT_SYS_POLL
        | syscall::SYS_EVT_SYS_UNSUBSCRIBE
        | syscall::SYS_EVT_CHAN_CREATE
        | syscall::SYS_EVT_CHAN_SUBSCRIBE
        | syscall::SYS_EVT_CHAN_EMIT
        | syscall::SYS_EVT_CHAN_POLL
        | syscall::SYS_EVT_CHAN_UNSUBSCRIBE
        | syscall::SYS_EVT_CHAN_DESTROY
        | syscall::SYS_EVT_CHAN_EMIT_TO => CAP_EVENT,

        // Compositor-privileged
        syscall::SYS_MAP_FRAMEBUFFER
        | syscall::SYS_GPU_COMMAND
        | syscall::SYS_INPUT_POLL
        | syscall::SYS_REGISTER_COMPOSITOR
        | syscall::SYS_CURSOR_TAKEOVER
        | syscall::SYS_BOOT_READY
        | syscall::SYS_GPU_VRAM_SIZE
        | syscall::SYS_VRAM_MAP
        | syscall::SYS_GPU_REGISTER_BACKBUFFER => CAP_COMPOSITOR,

        // System admin
        syscall::SYS_SYSINFO
        | syscall::SYS_DMESG
        | syscall::SYS_SETENV
        | syscall::SYS_LISTENV
        | syscall::SYS_KBD_SET_LAYOUT
        | syscall::SYS_SET_CRITICAL
        | syscall::SYS_SET_DLL_U32
        | syscall::SYS_SWAPON
        | syscall::SYS_SWAPOFF
        | syscall::SYS_ADDUSER
        | syscall::SYS_CONFIGURE_DIRECTORY
        | syscall::SYS_DELUSER
        | syscall::SYS_ADDGROUP
        | syscall::SYS_DELGROUP
        | syscall::SYS_SHUTDOWN => CAP_SYSTEM,

        // DLL loading
        syscall::SYS_DLL_LOAD => CAP_DLL,

        // Thread creation
        syscall::SYS_THREAD_CREATE => CAP_THREAD,

        // App permissions — check and pending info are always allowed;
        // store, list, and delete require CAP_MANAGE_PERMS.
        syscall::SYS_PERM_CHECK
        | syscall::SYS_AUTHORIZE
        | syscall::SYS_RUN_AS_ADMIN
        | syscall::SYS_PERM_PENDING_INFO => 0,

        syscall::SYS_PERM_STORE
        | syscall::SYS_PERM_LIST
        | syscall::SYS_PERM_DELETE => CAP_MANAGE_PERMS,

        // Debug / trace (anyTrace)
        syscall::SYS_DEBUG_ATTACH
        | syscall::SYS_DEBUG_DETACH
        | syscall::SYS_DEBUG_SUSPEND
        | syscall::SYS_DEBUG_RESUME
        | syscall::SYS_DEBUG_GET_REGS
        | syscall::SYS_DEBUG_SET_REGS
        | syscall::SYS_DEBUG_READ_MEM
        | syscall::SYS_DEBUG_WRITE_MEM
        | syscall::SYS_DEBUG_SET_BREAKPOINT
        | syscall::SYS_DEBUG_CLR_BREAKPOINT
        | syscall::SYS_DEBUG_SINGLE_STEP
        | syscall::SYS_DEBUG_GET_MEM_MAP
        | syscall::SYS_DEBUG_WAIT_EVENT
        | syscall::SYS_DEBUG_THREADS
        | syscall::SYS_DEBUG_GET_FPU
        | syscall::SYS_DEBUG_AWAIT
        | syscall::SYS_DEBUG_SET_FPU
        | syscall::SYS_DEBUG_RECORD
        | syscall::SYS_DEBUG_WATCH
        | syscall::SYS_THREAD_INFO_EX => CAP_DEBUG,

        // Hardware virtualization — all VM/vCPU syscalls require CAP_HYPERVISOR.
        syscall::SYS_VM_CREATE
        | syscall::SYS_VM_DESTROY
        | syscall::SYS_VM_SET_MEMORY
        | syscall::SYS_VM_SET_CPUID
        | syscall::SYS_VM_HW_INFO
        | syscall::SYS_VM_GET_DIRTY_LOG
        | syscall::SYS_VCPU_CREATE
        | syscall::SYS_VCPU_RUN
        | syscall::SYS_VCPU_GET_REGS
        | syscall::SYS_VCPU_SET_REGS
        | syscall::SYS_VCPU_GET_SREGS
        | syscall::SYS_VCPU_SET_SREGS
        | syscall::SYS_VCPU_GET_FPU
        | syscall::SYS_VCPU_SET_FPU
        | syscall::SYS_VCPU_INJECT_IRQ
        | syscall::SYS_VCPU_INJECT_EXCEPTION
        | syscall::SYS_VCPU_INJECT_NMI
        | syscall::SYS_VCPU_PAUSE
        | syscall::SYS_VCPU_RESUME
        | syscall::SYS_VCPU_GET_MP_STATE
        | syscall::SYS_VCPU_SET_MP_STATE
        | syscall::SYS_VCPU_TRANSLATE
        | syscall::SYS_AVM_GAMEPAD
        | syscall::SYS_AVM_USB
        | syscall::SYS_AVM_IOCTL => CAP_HYPERVISOR,
        syscall::SYS_AVM_LAN => CAP_HYPERVISOR | CAP_NETWORK,

        // Unknown syscalls — let the dispatch handle it (returns u32::MAX)
        _ => 0,
    }
}
