//! Names that programs can import from this host.
use crate::dyld::api;
use crate::sys::*;
use std::collections::HashMap;
use std::sync::OnceLock;

/// Libraries that consist of the C level only.
pub fn is_host_library(path: &str) -> bool {
    matches!(
        path,
        "/usr/lib/libSystem.B.dylib" | "/usr/lib/libSystem.dylib" | "/usr/lib/libc.dylib"
            | "/usr/lib/libm.dylib" | "/usr/lib/libpthread.dylib" | "/usr/lib/libdl.dylib"
            | "/usr/lib/libiconv.2.dylib" | "/usr/lib/libcharset.1.dylib" | "/usr/lib/libresolv.9.dylib"
    )
}

type Table = HashMap<&'static str, usize>;

/// Same meaning, arguments and layout on both systems.
macro_rules! direct {
    ($($name:ident)*) => {
        fn direct(table: &mut Table) {
            mod raw { extern "C" { $(pub fn $name();)* } }
            $( table.insert(stringify!($name), raw::$name as *const () as usize); )*
        }
    };
}
include!("direct.in");

/// Of `libs/libraster`, only called by the program.
mod raster {
    extern "C" {
        pub fn mxe_raster_begin();
        pub fn mxe_raster_room();
        pub fn mxe_raster_rows();
        pub fn mxe_raster_end();
    }
}

macro_rules! functions {
    ($table:ident: $($name:literal => $f:expr,)*) => { $( $table.insert($name, $f as *const () as usize); )* };
}
macro_rules! variables {
    ($table:ident: $($name:literal => $v:expr,)*) => { $( $table.insert($name, &raw const $v as usize); )* };
}

mod musl {
    extern "C" {
        pub fn setjmp();
        pub fn longjmp();
        #[cfg_attr(all(target_arch = "aarch64", target_env = "gnu"), link_name = "__sigsetjmp")]
        pub fn sigsetjmp();
        pub fn posix_madvise();
        pub fn exp10();
        pub fn exp10f();
        pub fn sincos();
        pub fn sincosf();
        #[cfg_attr(all(target_arch = "aarch64", target_env = "gnu"), link_name = "res_mkquery")]
        pub fn __res_mkquery();
        #[cfg_attr(all(target_arch = "aarch64", target_env = "gnu"), link_name = "dn_expand")]
        pub fn __dn_expand();
        pub static environ: usize;
        pub static optarg: usize;
        pub static optind: usize;
        pub static opterr: usize;
        pub static optopt: usize;
        pub static signgam: usize;
        pub static timezone: usize;
        pub static daylight: usize;
        pub static tzname: usize;
    }
}

/// Returns sine and cosine in registers.
#[repr(C)]
struct Pair(f64, f64);
extern "C" fn sincos_stret(x: f64) -> Pair {
    Pair(x.sin(), x.cos())
}

fn class_of(c: std::num::FpCategory) -> i32 {
    use std::num::FpCategory::*;
    match c {
        Nan => 1,
        Infinite => 2,
        Zero => 3,
        Normal => 4,
        Subnormal => 5,
    }
}
extern "C" fn fpclassifyd(x: f64) -> i32 {
    class_of(x.classify())
}
extern "C" fn fpclassifyf(x: f32) -> i32 {
    class_of(x.classify())
}
/// The system log of macOS has no counterpart; the arguments stay unread.
extern "C" fn asl_log() -> i32 {
    0
}

fn own(t: &mut Table) {
    functions! { t:
        // The compiler knows the signatures of these and checks them.
        "bcmp" => misc::bcmp, "close" => kqueue::close, "free" => libc::free, "malloc" => zones::malloc, "calloc" => zones::calloc, "malloc_type_malloc" => zones::malloc, "malloc_type_calloc" => zones::calloc, "malloc_type_realloc" => zones::realloc, "malloc_type_valloc" => zones::valloc, "malloc_type_posix_memalign" => zones::posix_memalign, "malloc_type_free" => libc::free, "valloc" => zones::valloc, "posix_memalign" => zones::posix_memalign,
        "memcmp" => libc::memcmp, "memcpy" => libc::memcpy, "memmove" => libc::memmove,
        "memset" => libc::memset, "read" => libc::read,
        // For quick-arm64.c, which has these names itself.
        "mxe_memcpy" => libc::memcpy, "mxe_memmove" => libc::memmove, "mxe_memset" => libc::memset, "mxe_memcmp" => libc::memcmp,
        "mxe_strlen" => libc::strlen, "mxe_strncmp" => libc::strncmp, "mxe_mutex_lock" => pthread::pthread_mutex_lock,
        "mxe_mutex_trylock" => pthread::pthread_mutex_trylock, "mxe_mutex_unlock" => pthread::pthread_mutex_unlock,
        "mxe_mutex_wake" => pthread::mxe_mutex_wake, "mxe_once" => pthread::pthread_once, "mxe_first_zone" => zones::mxe_first_zone, "realloc" => zones::realloc, "strlen" => libc::strlen,
        "write" => libc::write,

        "__error" => errno::__error, "strerror" => errno::strerror, "strerror_r" => errno::strerror_r,
        "perror" => errno::perror,

        "open" => fs::open, "openat" => fs::openat, "fcntl" => fs::fcntl,
        "stat" => fs::stat, "stat64" => fs::stat, "lstat" => fs::lstat, "lstat64" => fs::lstat,
        "fstat" => fs::fstat, "fstat64" => fs::fstat, "fstatat" => fs::fstatat, "fstatat64" => fs::fstatat,
        "statfs" => fs::statfs, "statfs64" => fs::statfs, "fstatfs" => fs::fstatfs, "fstatfs64" => fs::fstatfs,
        "mkdir" => names::mkdir, "rmdir" => names::rmdir, "unlink" => names::unlink, "remove" => names::remove, "chmod" => names::chmod, "chown" => names::chown, "lchown" => names::lchown, "truncate" => names::truncate, "mkfifo" => names::mkfifo, "readlink" => names::readlink, "rename" => names::rename, "link" => names::link, "symlink" => names::symlink,
        "faccessat" => fs::faccessat, "access" => fs::access, "chdir" => fs::chdir, "fnmatch" => fs::fnmatch, "fchmodat" => fs::fchmodat, "fchownat" => fs::fchownat,
        "unlinkat" => fs::unlinkat, "linkat" => fs::linkat, "symlinkat" => fs::symlinkat,
        "readlinkat" => fs::readlinkat, "mkdirat" => fs::mkdirat, "renameat" => fs::renameat,
        "renameatx_np" => fs::renameatx_np, "renamex_np" => fs::renamex_np,
        "utimensat" => fs::utimensat, "futimens" => fs::futimens, "utimes" => fs::utimes, "utime" => fs::utime, "futimes" => fs::futimes,
        "realpath" => fs::realpath, "pathconf" => fs::pathconf, "fpathconf" => fs::fpathconf,
        "opendir" => fs::opendir, "fdopendir" => fs::fdopendir, "closedir" => fs::closedir, "dirfd" => fs::dirfd,
        "readdir" => fs::readdir, "readdir_r" => fs::readdir_r, "rewinddir" => fs::rewinddir,
        "telldir" => fs::telldir, "seekdir" => fs::seekdir, "sendfile" => fs::sendfile,
        "statvfs" => fs::statvfs, "fstatvfs" => fs::fstatvfs, "fcopyfile" => fs::fcopyfile,
        "copyfile_state_alloc" => fs::copyfile_state_alloc, "copyfile_state_free" => fs::copyfile_state_free, "copyfile_state_get" => fs::copyfile_state_get,
        "CC_MD5_Init" => digest::start::<digest::Md5>, "CC_MD5_Update" => digest::update::<digest::Md5>,
        "CC_MD5_Final" => digest::finish::<digest::Md5>, "CC_MD5" => digest::whole::<digest::Md5>,
        "CC_SHA1_Init" => digest::start::<digest::Sha1>, "CC_SHA1_Update" => digest::update::<digest::Sha1>,
        "CC_SHA1_Final" => digest::finish::<digest::Sha1>, "CC_SHA1" => digest::whole::<digest::Sha1>,
        "CC_SHA224_Init" => digest::start::<digest::Sha224>, "CC_SHA224_Update" => digest::update::<digest::Sha224>,
        "CC_SHA224_Final" => digest::finish::<digest::Sha224>, "CC_SHA224" => digest::whole::<digest::Sha224>,
        "CC_SHA256_Init" => digest::start::<digest::Sha256>, "CC_SHA256_Update" => digest::update::<digest::Sha256>,
        "CC_SHA256_Final" => digest::finish::<digest::Sha256>, "CC_SHA256" => digest::whole::<digest::Sha256>,
        "CC_SHA384_Init" => digest::start::<digest::Sha384>, "CC_SHA384_Update" => digest::update::<digest::Sha384>,
        "CC_SHA384_Final" => digest::finish::<digest::Sha384>, "CC_SHA384" => digest::whole::<digest::Sha384>,
        "CC_SHA512_Init" => digest::start::<digest::Sha512>, "CC_SHA512_Update" => digest::update::<digest::Sha512>,
        "CC_SHA512_Final" => digest::finish::<digest::Sha512>, "CC_SHA512" => digest::whole::<digest::Sha512>,
        "CCHmac" => digest::hmac,
        "getifaddrs" => net::getifaddrs, "freeifaddrs" => net::freeifaddrs, "getmntinfo" => fs::getmntinfo,
        "sandbox_init_with_parameters" => confine::sandbox_init_with_parameters, "sandbox_check" => confine::sandbox_check,
        "removexattr" => extra::removexattr, "lchmod" => fs::lchmod, "quotactl" => misc::unsupported,
        "clearerr" => stream::clearerr, "feof" => stream::feof, "ferror" => stream::ferror, "fflush" => stream::fflush, "fgetc" => stream::fgetc,
        "fgetpos" => stream::fgetpos, "fgets" => stream::fgets, "fgetwc" => stream::fgetwc, "fileno" => stream::fileno, "flockfile" => stream::flockfile,
        "fprintf" => stream::fprintf, "fputc" => stream::fputc, "fputs" => stream::fputs, "fputwc" => stream::fputwc, "fputws" => stream::fputws,
        "fread" => stream::fread, "fscanf" => stream::fscanf, "fseek" => stream::fseek, "fseeko" => stream::fseeko, "fsetpos" => stream::fsetpos,
        "ftell" => stream::ftell, "ftello" => stream::ftello, "ftrylockfile" => stream::ftrylockfile, "funlockfile" => stream::funlockfile, "fwide" => stream::fwide,
        "fwprintf" => stream::fwprintf, "fwrite" => stream::fwrite, "fwscanf" => stream::fwscanf, "getc" => stream::getc, "getc_unlocked" => stream::getc_unlocked,
        "getw" => stream::getw, "open_memstream" => stream::open_memstream, "putc" => stream::putc, "putc_unlocked" => stream::putc_unlocked, "rewind" => stream::rewind,
        "ungetc" => stream::ungetc, "ungetwc" => stream::ungetwc, "vfprintf" => stream::vfprintf, "vfscanf" => stream::vfscanf, "vfwprintf" => stream::vfwprintf,
        "vfwscanf" => stream::vfwscanf, "getwc" => stream::fgetwc, "putwc" => stream::fputwc,
        "__swbuf" => stream::swbuf, "__srget" => stream::srget, "fopen" => stream::fopen, "fdopen" => stream::fdopen, "fmemopen" => stream::fmemopen, "freopen" => stream::freopen,
        "popen" => stream::popen, "system" => proc::system, "pclose" => stream::pclose, "tmpfile" => stream::tmpfile, "fclose" => stream::fclose, "setvbuf" => stream::setvbuf,
        "setbuf" => stream::setbuf, "setbuffer" => stream::setbuffer, "setlinebuf" => stream::setlinebuf, "__darwin_check_fd_set_overflow" => misc::fd_set_fits,
        "getxattr" => extra::getxattr, "listxattr" => extra::listxattr,

        "mxe_watch_open" => watch::mxe_watch_open, "mxe_watch_add" => watch::mxe_watch_add, "mxe_watch_remove" => watch::mxe_watch_remove,
        "mxe_check_server" => certificates::mxe_check_server,
        "mxe_catalog_picture" => catalog::mxe_catalog_picture,
        "mxe_pdf_open" => pdf::mxe_pdf_open, "mxe_pdf_close" => pdf::mxe_pdf_close, "mxe_pdf_about" => pdf::mxe_pdf_about, "mxe_pdf_page" => pdf::mxe_pdf_page,
        "mxe_pdf_draw" => pdf::mxe_pdf_draw, "mxe_pdf_picture" => pdf::mxe_pdf_picture, "mxe_pdf_drawn" => pdf::mxe_pdf_drawn,
        "mxe_pdf_new" => pdf::mxe_pdf_new, "mxe_pdf_new_page" => pdf::mxe_pdf_new_page, "mxe_pdf_put" => pdf::mxe_pdf_put, "mxe_pdf_put_picture" => pdf::mxe_pdf_put_picture,
        "mxe_pdf_letter" => pdf::mxe_pdf_letter, "mxe_pdf_new_letter" => pdf::mxe_pdf_new_letter, "mxe_pdf_place" => pdf::mxe_pdf_place, "mxe_pdf_finish" => pdf::mxe_pdf_finish, "mxe_pdf_finished" => pdf::mxe_pdf_finished,
        "mxe_pixels_over" => pixels::mxe_pixels_over, "mxe_pixels_image" => pixels::mxe_pixels_image, "mxe_raster_begin" => raster::mxe_raster_begin, "mxe_raster_room" => raster::mxe_raster_room, "mxe_raster_rows" => raster::mxe_raster_rows, "mxe_raster_end" => raster::mxe_raster_end,
        "mxe_pixels_halve" => pixels::mxe_pixels_halve, "mxe_pixels_ramp" => pixels::mxe_pixels_ramp, "mxe_pixels_blur" => pixels::mxe_pixels_blur, "mxe_pixels_block" => pixels::mxe_pixels_block, "mxe_pixels_read" => pixels::mxe_pixels_read, "mxe_pixels_same" => pixels::mxe_pixels_same,
        "mxe_picture_size" => picture::mxe_picture_size, "mxe_picture_decode" => picture::mxe_picture_decode,
        "mxe_tiff_pages" => picture::mxe_tiff_pages, "mxe_tiff_size" => picture::mxe_tiff_size, "mxe_tiff_decode" => picture::mxe_tiff_decode,

        "clock_gettime" => time::clock_gettime, "clock_getres" => time::clock_getres,
        "clock_gettime_nsec_np" => time::clock_gettime_nsec_np, "gettimeofday" => time::gettimeofday,
        "mach_absolute_time" => time::mach_absolute_time, "mach_continuous_time" => time::mach_continuous_time,
        "mach_approximate_time" => time::mach_absolute_time,
        "mach_timebase_info" => time::mach_timebase_info, "mach_wait_until" => time::mach_wait_until,
        "setitimer" => time::setitimer, "getitimer" => time::getitimer, "tcflow" => tty::tcflow, "select" => time::select, "pselect" => time::pselect,

        "sigaction" => signal::sigaction, "signal" => signal::signal, "sigaltstack" => signal::sigaltstack,
        "pthread_sigmask" => signal::pthread_sigmask, "sigprocmask" => signal::sigprocmask,
        "sigsuspend" => signal::sigsuspend, "sigpending" => signal::sigpending, "sigwait" => signal::sigwait,
        "sigemptyset" => signal::sigemptyset, "sigfillset" => signal::sigfillset, "sigaddset" => signal::sigaddset,
        "sigdelset" => signal::sigdelset, "sigismember" => signal::sigismember,
        "kill" => signal::kill, "killpg" => signal::killpg, "raise" => signal::raise, "strsignal" => signal::strsignal,

        "pthread_create" => pthread::pthread_create, "pthread_join" => pthread::pthread_join,
        "pthread_detach" => pthread::pthread_detach, "pthread_exit" => pthread::pthread_exit,
        "pthread_self" => pthread::pthread_self, "pthread_equal" => pthread::pthread_equal,
        "pthread_main_np" => pthread::pthread_main_np, "pthread_kill" => pthread::pthread_kill,
        "pthread_threadid_np" => pthread::pthread_threadid_np,
        "pthread_get_stackaddr_np" => pthread::pthread_get_stackaddr_np,
        "pthread_get_stacksize_np" => pthread::pthread_get_stacksize_np,
        "pthread_setname_np" => pthread::pthread_setname_np, "pthread_getname_np" => pthread::pthread_getname_np,
        "pthread_set_qos_class_self_np" => pthread::success, "pthread_mutexattr_setpolicy_np" => pthread::success, "responsibility_spawnattrs_setdisclaim" => pthread::success, "pthread_attr_set_qos_class_np" => pthread::success,
        "pthread_key_create" => pthread::pthread_key_create, "pthread_key_delete" => pthread::pthread_key_delete, "pthread_key_init_np" => pthread::pthread_key_init_np,
        "pthread_getspecific" => pthread::pthread_getspecific, "pthread_setspecific" => pthread::pthread_setspecific,
        "pthread_attr_init" => pthread::pthread_attr_init, "pthread_attr_destroy" => pthread::pthread_attr_destroy,
        "pthread_attr_getstacksize" => pthread::pthread_attr_getstacksize,
        "pthread_attr_setstacksize" => pthread::pthread_attr_setstacksize,
        "pthread_attr_getguardsize" => pthread::pthread_attr_getguardsize,
        "pthread_attr_setguardsize" => pthread::pthread_attr_setguardsize,
        "pthread_attr_setdetachstate" => pthread::pthread_attr_setdetachstate, "pthread_attr_getdetachstate" => pthread::pthread_attr_getdetachstate,
        "pthread_rwlock_init" => pthread::pthread_rwlock_init, "pthread_rwlock_destroy" => pthread::pthread_rwlock_destroy,
        "pthread_rwlock_rdlock" => pthread::pthread_rwlock_rdlock, "pthread_rwlock_wrlock" => pthread::pthread_rwlock_wrlock,
        "pthread_rwlock_tryrdlock" => pthread::pthread_rwlock_tryrdlock,
        "pthread_rwlock_trywrlock" => pthread::pthread_rwlock_trywrlock,
        "pthread_rwlock_unlock" => pthread::pthread_rwlock_unlock,
        "pthread_mutexattr_init" => pthread::pthread_mutexattr_init,
        "pthread_mutexattr_destroy" => pthread::pthread_mutexattr_destroy,
        "pthread_mutexattr_settype" => pthread::pthread_mutexattr_settype,
        "pthread_mutexattr_gettype" => pthread::pthread_mutexattr_gettype,
        "pthread_mutexattr_setprotocol" => pthread::pthread_mutexattr_setprotocol,
        "pthread_mutexattr_setpshared" => pthread::pthread_mutexattr_setpshared,
        "pthread_mutex_init" => pthread::pthread_mutex_init, "pthread_mutex_destroy" => pthread::pthread_mutex_destroy,
        "pthread_mutex_lock" => pthread::pthread_mutex_lock, "pthread_mutex_trylock" => pthread::pthread_mutex_trylock,
        "pthread_mutex_unlock" => pthread::pthread_mutex_unlock,
        "pthread_cond_init" => pthread::pthread_cond_init, "pthread_cond_destroy" => pthread::pthread_cond_destroy,
        "pthread_cond_signal" => pthread::pthread_cond_signal, "pthread_cond_broadcast" => pthread::pthread_cond_broadcast,
        "pthread_cond_wait" => pthread::pthread_cond_wait, "pthread_cond_timedwait" => pthread::pthread_cond_timedwait,
        "pthread_cond_timedwait_relative_np" => pthread::pthread_cond_timedwait_relative_np,
        "pthread_condattr_init" => pthread::success, "pthread_condattr_destroy" => pthread::success,
        "pthread_once" => pthread::pthread_once,
        "_tlv_bootstrap" => tlv::mxe_tlv_get, "_tlv_atexit" => pthread::tlv_atexit,

        "os_unfair_lock_lock" => sync::os_unfair_lock_lock, "os_unfair_lock_lock_with_options" => sync::os_unfair_lock_lock, "os_unfair_lock_trylock" => sync::os_unfair_lock_trylock,
        "os_unfair_lock_unlock" => sync::os_unfair_lock_unlock,
        "os_unfair_recursive_lock_lock" => sync::os_unfair_recursive_lock_lock, "os_unfair_recursive_lock_lock_with_options" => sync::os_unfair_recursive_lock_lock,
        "os_unfair_recursive_lock_trylock" => sync::os_unfair_recursive_lock_trylock, "os_unfair_recursive_lock_unlock" => sync::os_unfair_recursive_lock_unlock,
        "os_system_version_get_current_version" => sysctl::os_system_version,
        "os_sync_wait_on_address" => sync::sync_wait, "os_sync_wait_on_address_with_timeout" => sync::sync_wait_for, "os_sync_wait_on_address_with_deadline" => sync::sync_wait_until,
        "os_sync_wake_by_address_any" => sync::sync_wake_any, "os_sync_wake_by_address_all" => sync::sync_wake_all, "sbrk" => misc::sbrk,
        "__ulock_wait" => sync::ulock_wait, "__ulock_wait2" => sync::ulock_wait2, "__ulock_wake" => sync::ulock_wake,
        "OSSpinLockLock" => sync::os_unfair_lock_lock, "OSSpinLockUnlock" => sync::os_unfair_lock_unlock,
        "dispatch_time" => sync::dispatch_time, "dispatch_walltime" => sync::dispatch_walltime,
        "dispatch_once" => sync::dispatch_once, "dispatch_once_f" => sync::dispatch_once_f,
        "kqueue" => kqueue::kqueue, "kevent" => kqueue::kevent, "kevent64" => kqueue::kevent64,

        "socket" => net::socket, "socketpair" => net::socketpair, "bind" => net::bind, "poll" => net::poll, "connect" => net::connect,
        "accept" => net::accept, "getsockname" => net::getsockname, "getpeername" => net::getpeername, "getpeereid" => net::getpeereid,
        "send" => net::send, "recv" => net::recv, "sendto" => net::sendto, "recvfrom" => net::recvfrom,
        "sendmsg" => net::sendmsg, "recvmsg" => net::recvmsg,
        "setsockopt" => net::setsockopt, "getsockopt" => net::getsockopt,
        "getaddrinfo" => net::getaddrinfo, "freeaddrinfo" => net::freeaddrinfo, "getnameinfo" => net::getnameinfo,
        "gai_strerror" => net::gai_strerror, "inet_ntop" => net::inet_ntop, "inet_pton" => net::inet_pton,

        "tcgetattr" => tty::tcgetattr, "tcsetattr" => tty::tcsetattr, "cfmakeraw" => tty::cfmakeraw,
        "cfgetospeed" => tty::cfgetspeed, "cfgetispeed" => tty::cfgetspeed, "cfsetospeed" => tty::cfsetspeed,
        "cfsetispeed" => tty::cfsetspeed, "cfsetspeed" => tty::cfsetspeed, "ioctl" => tty::ioctl,

        "sysctl" => sysctl::sysctl, "sysctlbyname" => sysctl::sysctlbyname, "sysctlnametomib" => sysctl::sysctlnametomib, "sysconf" => sysctl::sysconf,
        "regcomp" => regex::regcomp, "regexec" => regex::regexec, "regfree" => regex::regfree, "regerror" => regex::regerror,
        "uname" => sysctl::uname, "confstr" => sysctl::confstr,

        "mach_host_self" => mach::host_self, "mach_thread_self" => mach::thread_self,
        "pthread_mach_thread_np" => pthread::pthread_mach_thread_np, "pthread_create_suspended_np" => pthread::pthread_create_suspended_np,
        "vm_allocate" => mach::vm_allocate, "mach_vm_allocate" => mach::vm_allocate,
        "vm_deallocate" => mach::vm_deallocate, "mach_vm_deallocate" => mach::vm_deallocate,
        "vm_protect" => mach::vm_protect, "mach_vm_protect" => mach::vm_protect,
        "mach_port_deallocate" => port::mach_port_deallocate, "mig_put_reply_port" => mach::success, "mig_dealloc_reply_port" => mach::success,
        "mach_make_memory_entry_64" => port::mach_make_memory_entry_64, "fileport_makeport" => port::fileport_makeport, "fileport_makefd" => port::fileport_makefd,
        "pid_for_task" => port::pid_for_task, "task_name_for_pid" => port::task_name_for_pid, "vm_copy" => port::vm_copy, "mach_vm_read" => port::mach_vm_read, "vm_read" => port::mach_vm_read,
        "mach_vm_read_overwrite" => port::mach_vm_read_overwrite, "vm_read_overwrite" => port::mach_vm_read_overwrite, "mach_vm_region" => port::mach_vm_region, "vm_region_64" => port::mach_vm_region,
        "mach_vm_region_recurse" => port::mach_vm_region_recurse, "vm_region_recurse_64" => port::mach_vm_region_recurse, "host_page_size" => port::host_page_size,
        "task_get_special_port" => port::task_get_special_port,
        "mach_port_allocate" => port::mach_port_allocate, "mach_port_construct" => port::mach_port_construct,
        "mach_port_destruct" => port::mach_port_destruct, "mach_port_destroy" => port::mach_port_destroy,
        "mach_port_mod_refs" => port::mach_port_mod_refs, "mach_port_insert_right" => port::mach_port_insert_right,
        "mach_port_extract_right" => port::mach_port_extract_right, "mach_port_insert_member" => port::mach_port_insert_member,
        "mach_port_extract_member" => port::mach_port_extract_member, "mach_port_move_member" => port::mach_port_move_member,
        "mach_port_type" => port::mach_port_type, "mach_port_peek" => port::mach_port_peek, "mach_port_get_refs" => port::mach_port_get_refs,
        "mach_port_set_attributes" => port::mach_port_set_attributes, "mach_port_request_notification" => port::mach_port_request_notification,
        "mach_port_set_context" => port::mach_port_set_context, "mach_port_get_context" => port::mach_port_get_context,
        "mach_msg" => port::mach_msg, "mach_msg_overwrite" => port::mach_msg_overwrite,
        "mach_msg_send" => port::mach_msg_send, "mach_msg_receive" => port::mach_msg_receive,
        "mach_msg_destroy" => port::mach_msg_destroy, "mig_get_reply_port" => port::mig_get_reply_port,
        "mach_reply_port" => port::mach_reply_port, "mk_timer_create" => port::mk_timer_create,
        "mk_timer_arm" => port::mk_timer_arm, "mk_timer_cancel" => port::mk_timer_cancel,
        "mk_timer_destroy" => port::mk_timer_destroy, "bootstrap_check_in" => port::bootstrap_check_in,
        "bootstrap_register" => port::bootstrap_register, "bootstrap_look_up" => port::bootstrap_look_up,
        "bootstrap_strerror" => port::bootstrap_strerror, "mach_error_string" => port::mach_error_string,
        "semaphore_create" => port::semaphore_create, "semaphore_destroy" => port::semaphore_destroy,
        "semaphore_signal" => port::semaphore_signal, "semaphore_wait" => port::semaphore_wait,
        "semaphore_timedwait" => port::semaphore_timedwait,
        "task_info" => mach::task_info,
        "host_statistics" => mach::host_statistics, "host_statistics64" => mach::host_statistics, "thread_info" => mach::thread_info, "host_processor_info" => mach::unsupported,
        "thread_policy_set" => mach::success,

        "execve" => proc::execve, "execv" => proc::execv, "execvp" => proc::execvp,
        "wait4" => proc::wait4, "wait3" => proc::wait3, "vfork" => proc::vfork, "times" => libc::times, "waitpid" => proc::waitpid, "wait" => proc::wait,
        "getrusage" => proc::getrusage, "getrlimit" => proc::getrlimit, "setrlimit" => proc::setrlimit,
        "posix_spawn" => proc::posix_spawn, "posix_spawnp" => proc::posix_spawnp,
        "posix_spawn_file_actions_init" => proc::actions_init,
        "posix_spawn_file_actions_destroy" => proc::actions_destroy,
        "posix_spawn_file_actions_adddup2" => proc::actions_dup2,
        "posix_spawn_file_actions_addinherit_np" => proc::actions_inherit,
        "posix_spawn_file_actions_addclose" => proc::actions_close,
        "posix_spawn_file_actions_addopen" => proc::actions_open,
        "posix_spawn_file_actions_addchdir_np" => proc::actions_chdir,
        "posix_spawnattr_init" => proc::attr_init, "posix_spawnattr_destroy" => proc::attr_destroy,
        "posix_spawnattr_setflags" => proc::attr_setflags, "posix_spawnattr_setpgroup" => proc::attr_setpgroup,
        "posix_spawnattr_set_csm_np" => mach::success,
        "posix_spawnattr_setsigdefault" => proc::attr_setsigdefault,
        "posix_spawnattr_setsigmask" => proc::attr_setsigmask,
        "getgrgid" => group::getgrgid, "getgrnam" => group::getgrnam, "getgrgid_r" => group::getgrgid_r, "getgrnam_r" => group::getgrnam_r,
        "getpwnam" => proc::getpwnam, "getpwuid" => proc::getpwuid,
        "getpwnam_r" => proc::getpwnam_r, "getpwuid_r" => proc::getpwuid_r,

        "__maskrune" => locale::maskrune, "__maskrune_l" => locale::maskrune, "__toupper_l" => locale::to_upper, "__tolower_l" => locale::to_lower, "__istype" => locale::istype,
        "__tolower" => locale::to_lower, "__toupper" => locale::to_upper,
        "setlocale" => locale::setlocale, "newlocale" => locale::newlocale,
        "localeconv" => locale::localeconv, "localeconv_l" => locale::localeconv_l,
        "___mb_cur_max" => locale::mb_cur_max_now, "___mb_cur_max_l" => locale::mb_cur_max,
        "wctype" => locale::wctype, "wctype_l" => locale::wctype_l,
        "iswctype" => locale::iswctype, "iswctype_l" => locale::iswctype_l,
        "isdigit_l" => locale::isdigit_l,
        "btowc_l" => locale::btowc_l,
        "wctob_l" => locale::wctob_l,
        "mbrlen_l" => locale::mbrlen_l,
        "mbtowc_l" => locale::mbtowc_l,
        "mbrtowc_l" => locale::mbrtowc_l,
        "mbsrtowcs_l" => locale::mbsrtowcs_l,
        "mbsnrtowcs_l" => locale::mbsnrtowcs_l,
        "mbstowcs_l" => locale::mbstowcs_l,
        "wcstombs_l" => locale::wcstombs_l,
        "wctomb_l" => locale::wctomb_l,
        "wcrtomb_l" => locale::wcrtomb_l,
        "wcsrtombs_l" => locale::wcsrtombs_l,
        "wcsnrtombs_l" => locale::wcsnrtombs_l,
        "strtol_l" => locale::strtol_l,
        "strtoul_l" => locale::strtoul_l,
        "strtoll_l" => locale::strtoll_l,
        "strtoull_l" => locale::strtoull_l,
        "atof_l" => locale::atof_l,
        "snprintf_l" => locale::snprintf_l,
        "asprintf_l" => locale::asprintf_l,
        "sscanf_l" => locale::sscanf_l,
        "fprintf_l" => locale::fprintf_l,
        "vsnprintf_l" => locale::vsnprintf_l,
        "vasprintf_l" => locale::vasprintf_l,
        "vsscanf_l" => locale::vsscanf_l,
        "vfprintf_l" => locale::vfprintf_l,
        "printf_l" => locale::printf_l, "vprintf_l" => locale::vprintf_l, "sprintf_l" => locale::sprintf_l, "vsprintf_l" => locale::vsprintf_l,

        "exit" => misc::exit, "_exit" => libc::_exit, "_Exit" => libc::_exit,
        "__stack_chk_fail" => misc::stack_chk_fail, "__assert_rtn" => misc::assert_rtn,
        "getpagesize" => pages::for_programs, "mmap" => misc::mmap, "munmap" => misc::munmap, "_mxe_shared_memory" => misc::shared_memory, "_availability_version_check" => misc::availability,
        "_mxe_gl_create" => crate::gl::create, "_mxe_gl_destroy" => crate::gl::destroy, "_mxe_gl_current" => crate::gl::current,
        "_mxe_gl_many" => crate::gl::many, "_mxe_metal" => crate::gl::metal, "_mxe_video" => crate::gl::video, "mprotect" => misc::mprotect, "sys_icache_invalidate" => misc::code_is_new, "sys_dcache_flush" => misc::zero,
        "pthread_jit_write_protect_np" => misc::zero, "pthread_jit_write_protect_supported_np" => misc::zero, "__clear_cache" => misc::clear_cache,
        "__vsprintf_chk" => misc::vsprintf_chk, "mxe_tlv_allocate" => tlv::mxe_tlv_allocate, "madvise" => misc::madvise, "mincore" => misc::mincore, "dup" => misc::dup, "dup2" => misc::dup2, "msync" => misc::msync,
        "malloc_size" => zones::malloc_size, "malloc_good_size" => misc::good_size,
        "malloc_default_zone" => zones::malloc_default_zone, "malloc_zone_malloc" => zones::malloc_zone_malloc,
        "malloc_zone_calloc" => zones::malloc_zone_calloc, "malloc_zone_realloc" => zones::malloc_zone_realloc, "malloc_zone_valloc" => zones::malloc_zone_valloc,
        "malloc_zone_statistics" => zones::malloc_zone_statistics,
        "getiopolicy_np" => misc::getiopolicy_np, "setiopolicy_np" => misc::setiopolicy_np,
        "malloc_zone_free" => zones::malloc_zone_free, "malloc_zone_memalign" => zones::malloc_zone_memalign,
        "malloc_zone_register" => zones::malloc_zone_register, "malloc_zone_unregister" => zones::malloc_zone_unregister, "malloc_get_all_zones" => zones::malloc_get_all_zones,
        "malloc_default_purgeable_zone" => zones::malloc_default_purgeable_zone, "malloc_zone_from_ptr" => zones::malloc_zone_from_ptr,
        "strdup" => given::strdup, "strndup" => given::strndup, "wcsdup" => given::wcsdup, "getcwd" => given::getcwd, "tempnam" => given::tempnam,
        "getline" => stream::getline, "getdelim" => stream::getdelim, "asprintf" => locale::asprintf, "vasprintf" => locale::vasprintf,
        "reallocf" => zones::reallocf, "aligned_alloc" => zones::aligned_alloc,
        "memset_pattern4" => misc::memset_pattern4, "memset_pattern8" => misc::memset_pattern8,
        "memset_pattern16" => misc::memset_pattern16, "__bzero" => misc::bzero,
        "__memcpy_chk" => misc::memcpy_chk, "__memmove_chk" => misc::memmove_chk, "__memset_chk" => misc::memset_chk,
        "__strcpy_chk" => misc::strcpy_chk, "__strcat_chk" => misc::strcat_chk, "__strncpy_chk" => misc::strncpy_chk,
        "__strlcpy_chk" => misc::strlcpy_chk, "__strlcat_chk" => misc::strlcat_chk,
        "__snprintf_chk" => misc::snprintf_chk, "__sprintf_chk" => misc::sprintf_chk,
        "__vsnprintf_chk" => misc::vsnprintf_chk, "strnstr" => misc::strnstr,
        "arc4random" => misc::arc4random, "arc4random_buf" => misc::arc4random_buf,
        "arc4random_uniform" => misc::arc4random_uniform, "CCRandomGenerateBytes" => misc::cc_random,
        "issetugid" => misc::zero, "ptrace" => misc::unsupported,
        "getprogname" => misc::getprogname,
        "_NSGetArgc" => misc::get_argc, "_NSGetArgv" => misc::get_argv, "_NSGetEnviron" => misc::get_environ,

        // The Go runtime calls this once before it forks and ignores the result.
        "xpc_date_create_from_current" => misc::none,

        "setjmp" => musl::setjmp, "_setjmp" => musl::setjmp, "sigsetjmp" => musl::sigsetjmp,
        "longjmp" => musl::longjmp, "_longjmp" => musl::longjmp, "siglongjmp" => musl::longjmp,
        "posix_madvise" => musl::posix_madvise, "__exp10" => musl::exp10, "__exp10f" => musl::exp10f,
        "memset_s" => misc::memset_s, "__stpcpy_chk" => misc::stpcpy_chk, "__strncat_chk" => misc::strncat_chk,
        "acl_get_file" => misc::acl_get_file, "acl_set_file" => misc::acl_set_file, "acl_free" => misc::acl_free,
        "querylocale" => locale::querylocale, "task_policy_set" => mach::success,
        "asl_log" => asl_log, "__fpclassifyd" => fpclassifyd, "__fpclassifyf" => fpclassifyf,
        "__sincos" => musl::sincos, "__sincosf" => musl::sincosf, "__sincos_stret" => sincos_stret,
        "res_9_mkquery" => musl::__res_mkquery, "res_9_dn_expand" => musl::__dn_expand,

        "NXGetLocalArchInfo" => image::local_arch, "NXFindBestFatArch" => image::best_fat_arch,
        "_NSGetMachExecuteHeader" => image::main_header, "getsectbynamefromheader_64" => image::section_of,
        "getsectiondata" => image::section_data, "getsegmentdata" => image::segment_data,
        "getsegbyname" => image::segment_by_name, "getsectbyname" => image::section_by_name,
        "fls" => image::fls, "flsl" => image::flsl, "flsll" => image::flsl, "gethostuuid" => image::host_uuid,
        "sysdir_start_search_path_enumeration" => image::start_search_path,
        "sysdir_get_next_search_path_enumeration" => image::next_search_path,
        "strncasecmp_l" => image::strncasecmp_l, "nl_langinfo" => image::langinfo, "strcasecmp_l" => image::strcasecmp_l,
        "qos_class_main" => image::default_qos, "qos_class_self" => image::default_qos,
        "pthread_is_threaded_np" => image::one, "pthread_main_thread_np" => pthread::main_thread,
        "setxattr" => extra::setxattr, "fsetxattr" => extra::fsetxattr, "fgetxattr" => extra::fgetxattr, "flistxattr" => extra::flistxattr, "fremovexattr" => extra::fremovexattr,
        "backtrace" => extra::backtrace, "abort" => extra::abort, "backtrace_symbols" => extra::backtrace_symbols, "host_get_exception_ports" => extra::no_exception_ports, "host_set_exception_ports" => extra::no_exception_ports, "host_swap_exception_ports" => extra::no_exception_ports, "task_get_exception_ports" => exception::task_get_exception_ports, "task_set_exception_ports" => exception::task_set_exception_ports, "task_swap_exception_ports" => exception::task_swap_exception_ports, "thread_get_exception_ports" => exception::thread_get_exception_ports, "thread_set_exception_ports" => exception::thread_set_exception_ports, "thread_swap_exception_ports" => extra::no_exception_ports,
        "uuid_generate" => extra::uuid_generate, "uuid_generate_random" => extra::uuid_generate, "uuid_unparse" => extra::uuid_unparse,
        "uuid_unparse_upper" => extra::uuid_unparse, "uuid_unparse_lower" => extra::uuid_unparse_lower, "uuid_parse" => extra::uuid_parse,
        "uuid_copy" => extra::uuid_copy, "uuid_clear" => extra::uuid_clear, "uuid_compare" => extra::uuid_compare, "uuid_is_null" => extra::uuid_is_null,
        "OSAtomicAnd32" => extra::atomic_and, "OSAtomicAnd32Barrier" => extra::atomic_and, "OSAtomicOr32" => extra::atomic_or, "OSAtomicOr32Barrier" => extra::atomic_or,
        "OSMemoryBarrier" => extra::barrier, "srandomdev" => extra::srandomdev, "mxe_sound" => extra::sound, "vm_map" => port::mach_vm_map, "mach_vm_map" => port::mach_vm_map, "fsctl" => misc::unsupported,
        "wcstod_l" => extra::wcstod_l, "wcstol_l" => extra::wcstol_l, "wcstoul_l" => extra::wcstoul_l, "__mulsc3" => extra::mulsc3,
        "malloc_create_zone" => zones::malloc_create_zone, "malloc_set_zone_name" => share::nothing, "malloc_destroy_zone" => share::nothing,
        "task_threads" => share::no_task, "task_suspend" => share::no_task, "thread_suspend" => share::no_task, "thread_resume" => pthread::thread_resume, "thread_get_state" => exception::thread_get_state, "thread_set_state" => exception::thread_set_state,
        "thread_policy_get" => share::no_task, "task_resume" => share::no_task,
        "semget" => libc::semget, "semop" => libc::semop, "semctl" => share::semctl, "shmget" => libc::shmget,
        "shmat" => libc::shmat, "shmdt" => libc::shmdt, "shmctl" => share::shmctl, "shm_open" => share::shm_open,
        "ftok" => share::ftok, "waitid" => share::waitid, "proc_name" => share::proc_name,
        "openlog" => libc::openlog, "closelog" => libc::closelog, "syslog" => libc::syslog,
        "pthread_getschedparam" => share::thread_scheduling, "pthread_setschedparam" => pthread::success,
        "pthread_attr_getschedpolicy" => share::attribute_policy, "pthread_attr_setschedpolicy" => pthread::success,
        "pthread_attr_getschedparam" => share::attribute_priority, "pthread_attr_setschedparam" => pthread::success,
        "pthread_attr_setinheritsched" => pthread::success, "pthread_cancel" => share::cancel,
        "pthread_setcancelstate" => share::cancel_state, "pthread_setcanceltype" => share::cancel_state,
        "pthread_testcancel" => share::nothing, "getcontext" => share::no_context, "setcontext" => share::no_context,
        "makecontext" => share::nothing, "swapcontext" => share::no_context, "vm_remap" => share::vm_remap, "mach_vm_remap" => share::vm_remap,
        "res_9_ninit" => share::no_resolver, "res_9_nclose" => share::nothing, "res_9_nmkquery" => share::no_resolver,
        "res_9_nsend" => share::no_resolver, "res_9_nquery" => share::no_resolver, "res_9_ndestroy" => share::nothing, "res_9_setservers" => share::nothing,
        "res_9_nsearch" => share::no_resolver, "res_9_getservers" => pthread::success,
        "__sincosf_stret" => share::sincosf_stret, "pthread_attr_setscope" => pthread::success, "pthread_atfork" => libc::pthread_atfork,
        "posix_spawn_file_actions_addchdir" => proc::actions_chdir,

        "dlopen_preflight" => image::dlopen_preflight, "dlopen" => api::dlopen, "dlclose" => api::dlclose, "dlerror" => api::dlerror, "dlsym" => api::dlsym,
        "dladdr" => api::dladdr, "_dyld_image_count" => api::image_count,
        "_dyld_get_image_header" => api::image_header, "_dyld_get_image_name" => api::image_name,
        "_dyld_get_image_vmaddr_slide" => api::image_slide, "_NSGetExecutablePath" => api::executable_path,
        "_dyld_find_unwind_sections" => api::find_unwind_sections,
        "_dyld_register_func_for_add_image" => api::on_add_image,
        "_mxe_register_func_for_start_image" => api::on_start_image,
        "_dyld_register_func_for_remove_image" => misc::none,
    }
    unsafe { errno::fill_texts() };
    variables! { t:
        "__stdinp" => misc::STDIN, "__stdoutp" => misc::STDOUT, "__stderrp" => misc::STDERR,
        "__progname" => misc::PROGNAME,
        "__mb_cur_max" => locale::MB_CUR_MAX,
        "__stack_chk_guard" => misc::STACK_GUARD,
        "_c_locale" => locale::C_LOCALE, "_DefaultRuneLocale" => locale::DEFAULT, "_CurrentRuneLocale" => locale::CURRENT,
        "sys_errlist" => errno::TEXTS, "sys_nerr" => errno::COUNT,
        "in6addr_any" => net::ANY6,
        "bootstrap_port" => port::BOOTSTRAP,
        "mach_task_self_" => mach::TASK_SELF, "vm_page_size" => mach::PAGE_SIZE,
        "vm_page_mask" => mach::PAGE_MASK, "vm_page_shift" => mach::PAGE_SHIFT,
        "environ" => musl::environ, "_res" => share::RESOLVER, "NDR_record" => extra::NDR_RECORD, "optarg" => musl::optarg, "optind" => musl::optind,
        "opterr" => musl::opterr, "optopt" => musl::optopt, "signgam" => musl::signgam,
        "timezone" => musl::timezone, "daylight" => musl::daylight, "tzname" => musl::tzname,
    }
    // Large stack frames are probed by a function that must keep all
    // registers. The guard page below the stack does the same work.
    // Compilers write its name in two ways.
    for name in ["___chkstk_darwin", "__chkstk_darwin"] {
        t.insert(name, keep_registers as *const () as usize);
    }
}

std::arch::global_asm!(".globl mxe_nothing", "mxe_nothing: ret");
extern "C" {
    #[link_name = "mxe_nothing"]
    fn keep_registers();
}

/// Functions that are on the program's side although the host could have them:
/// they call the program back often, or are done before the way to the host is.
const QUICK: &str = "/usr/lib/system/libmxe_quick.dylib";
const SORTING: [&str; 5] = ["_qsort", "_qsort_r", "_heapsort", "_mergesort", "_bsearch"];
const SHORT_ON_ARM64: [&str; 18] = ["_memcpy", "_memmove", "_memset", "_bzero", "_memcmp", "_bcmp", "_strlen", "_strcmp", "_strncmp",
    "_pthread_mutex_lock", "_pthread_mutex_trylock", "_pthread_mutex_unlock",
    "_pthread_self", "_pthread_getspecific", "_pthread_setspecific", "_pthread_once", "_malloc_default_zone", "_malloc_good_size"];
pub fn is_quick(name: &str) -> bool {
    SORTING.contains(&name) || crate::arm64::active() && SHORT_ON_ARM64.contains(&name)
}

/// Parts of libSystem that are libraries of their own in MXE.
pub fn part_of_system(name: &str) -> Option<&'static str> {
    const PARTS: [(&str, &[&str]); 4] = [
        ("/System/Library/Frameworks/Foundation.framework/Foundation", &["_xpc_", "__xpc_", "_os_workgroup_"]),
        ("/usr/lib/system/libunwind.dylib", &["__Unwind_", "_unw_", "___register_frame", "___deregister_frame"]),
        ("/usr/lib/system/libsystem_blocks.dylib", &["__Block_", "__NSConcrete", "_Block_size", "_atexit_b"]),
        ("/usr/lib/system/libdispatch.dylib", &["_dispatch_", "__dispatch_", "_os_retain", "_os_release", "_os_log", "__os_log",
            "_os_activity", "__os_activity", "_os_signpost", "__os_signpost", "_OBJC_CLASS_$_OS_", "_OBJC_METACLASS_$_OS_"]),
    ];
    if (cfg!(target_arch = "aarch64") || crate::arm64::active()) && crate::arm64::JUMP_NAMES.contains(&name) {
        return Some(crate::arm64::JUMP);
    }
    if is_quick(name) {
        return Some(QUICK);
    }
    PARTS.iter().find(|(_, names)| names.iter().any(|n| name.starts_with(n))).map(|(path, _)| *path)
}

/// Looks up a name as it appears in the symbol table, with its underscore.
pub fn find(name: &str) -> Option<usize> {
    static TABLE: OnceLock<Table> = OnceLock::new();
    let table = TABLE.get_or_init(|| {
        let mut table = Table::new();
        direct(&mut table);
        own(&mut table);
        table
    });
    if name == "dyld_stub_binder" {
        // For lazy binding. All names are bound at the start, so nobody calls it.
        return Some(keep_registers as *const () as usize);
    }
    let arm64 = cfg!(target_arch = "aarch64") || crate::arm64::active();
    if arm64 && crate::arm64::JUMP_NAMES.contains(&name) || is_quick(name) {
        return None;
    }
    let name = name.strip_prefix('_')?;
    // Variants such as `stat$INODE64` select what is the only behaviour here.
    let plain = name.split_once('$').map_or(name, |(plain, _)| plain);
    #[cfg(target_arch = "aarch64")]
    if let Some(address) = crate::arm64::formatted(plain) { return Some(address); }
    table.get(if arm64 { crate::arm64::alias(plain) } else { plain }).copied().or_else(|| crate::gl::find(plain))
}
