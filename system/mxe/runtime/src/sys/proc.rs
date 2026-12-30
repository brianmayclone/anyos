//! Processes.
use super::{errno, put, signal};
use std::ffi::{c_char, c_int, c_void, CStr, CString};

type Strings = *const *const c_char;
extern "C" {
    static environ: Strings;
}

/// A macOS program is started through this host again.
struct Command {
    path: CString,
    argv: Option<Vec<*const c_char>>,
    /// What `argv` points to.
    #[allow(dead_code)]
    kept: Vec<CString>,
}

enum Kind {
    Mac,
    /// The program that reads the file, and its one argument.
    Script(CString, Option<CString>),
    /// Neither a program nor a script with a first line.
    Text,
    Other,
}

unsafe fn kind(path: &CStr) -> Kind {
    let fd = libc::open(path.as_ptr(), libc::O_RDONLY | libc::O_CLOEXEC);
    if fd < 0 {
        return Kind::Other;
    }
    let mut start = [0u8; 512];
    let n = libc::read(fd, start.as_mut_ptr().cast(), start.len()).max(0) as usize;
    libc::close(fd);
    let start = &start[..n];
    if n >= 8
        && (start[..4] == [0xcf, 0xfa, 0xed, 0xfe]
            || (start[..3] == [0xca, 0xfe, 0xba] && start[3] & 0xfe == 0xbe && start[4..7] == [0; 3] && start[7] < 32))
    {
        return Kind::Mac;
    }
    if let Some(line) = start.strip_prefix(b"#!") {
        let line = line.split(|c| *c == b'\n').next().unwrap_or_default().trim_ascii();
        let (program, rest) = line.split_at(line.iter().position(u8::is_ascii_whitespace).unwrap_or(line.len()));
        let rest = rest.trim_ascii();
        return match (program.is_empty(), CString::new(program), CString::new(rest)) {
            (false, Ok(p), Ok(r)) => Kind::Script(p, (!rest.is_empty()).then_some(r)),
            _ => Kind::Text,
        };
    }
    if start.starts_with(b"\x7fELF") && path == crate::aos::PROGRAM {
        return Kind::Mac; // `aos`, which this host runs itself
    }
    if start.starts_with(b"\x7fELF") { Kind::Other } else { Kind::Text }
}

/// `/usr/bin/env NAME`: the `env` of the system cannot start programs for macOS,
/// so one that `PATH` leads to starts without it.
unsafe fn through_env(program: &CStr, args: &mut Vec<CString>, envp: Strings) -> Option<CString> {
    if program.to_bytes() != b"/usr/bin/env" {
        return None;
    }
    let name = args.get(1)?;
    if name.to_bytes().starts_with(b"-") || name.to_bytes().contains(&b'=') {
        return None;
    }
    let found = search(name.as_ptr(), envp)?;
    if !matches!(kind(&super::place::find(&found)), Kind::Mac) {
        return None;
    }
    args.remove(0);
    Some(found)
}
unsafe fn command(path: &CStr, argv: Strings, envp: Strings) -> Command {
    let path = super::place::find(path).into_owned();
    let mut args: Vec<CString> = vec![];
    let mut at = argv;
    while !at.is_null() && !(*at).is_null() {
        args.push(CStr::from_ptr(*at).to_owned());
        at = at.add(1);
    }
    let path = match through_env(&path, &mut args, envp) {
        Some(found) => super::place::find(&found).into_owned(),
        None => path,
    };
    let program = match kind(&path) {
        Kind::Mac => path,
        // A file that cannot run on its own is refused. `sh` then reads it itself.
        Kind::Text => return Command { path: CString::default(), argv: None, kept: vec![] },
        Kind::Other => return Command { path, argv: None, kept: vec![] },
        Kind::Script(program, argument) => {
            let mut list = vec![program.clone()];
            list.extend(argument);
            list.push(path.clone());
            list.extend(args.drain(..).skip(1));
            args = list;
            let file = through_env(&program, &mut args, envp).unwrap_or(program);
            let file = super::place::find(&file).into_owned();
            if !matches!(kind(&file), Kind::Mac) {
                return Command { path, argv: None, kept: vec![] };
            }
            file
        }
    };
    // Resolved now: a later chdir must not change the meaning.
    let host = CString::new(std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()).unwrap_or_default();
    let mut kept = vec![c"mxe-host".to_owned()];
    let mut args = args.into_iter();
    if let Some(name) = args.next() {
        kept.extend([c"--argv0".to_owned(), name]);
    }
    kept.push(program);
    kept.extend(args);
    let argv = kept.iter().map(|a| a.as_ptr()).chain([std::ptr::null()]).collect();
    Command { path: host, argv: Some(argv), kept }
}

unsafe fn run(c: &Command, argv: Strings, envp: Strings) -> c_int {
    if c.path.is_empty() {
        return errno::fail(libc::ENOEXEC);
    }
    crate::profile::tick(false);
    let failed = libc::execve(c.path.as_ptr(), c.argv.as_ref().map_or(argv, |a| a.as_ptr()), envp);
    crate::profile::tick(true);
    failed
}

pub unsafe extern "C" fn execve(path: *const c_char, argv: Strings, envp: Strings) -> c_int {
    let c = command(CStr::from_ptr(path), argv, envp);
    run(&c, argv, envp)
}
/// A child of its own: it returns through functions that a shared stack would lose.
pub unsafe extern "C" fn vfork() -> c_int {
    libc::fork()
}
pub unsafe extern "C" fn wait3(status: *mut c_int, options: c_int, usage: *mut u8) -> c_int {
    wait4(-1, status, options, usage)
}
pub unsafe extern "C" fn execv(path: *const c_char, argv: Strings) -> c_int {
    execve(path, argv, environ)
}

/// `PATH` is that of the environment, for a program that is not started yet the one it will get.
unsafe fn search(file: *const c_char, envp: Strings) -> Option<CString> {
    let file = CStr::from_ptr(file);
    if file.to_bytes().contains(&b'/') {
        return Some(file.to_owned());
    }
    let mut at = envp;
    let mut path = "/usr/bin:/bin".to_string();
    while !at.is_null() && !(*at).is_null() {
        if let Some(value) = CStr::from_ptr(*at).to_bytes().strip_prefix(b"PATH=") {
            path = String::from_utf8_lossy(value).into_owned();
            break;
        }
        at = at.add(1);
    }
    path.split(':').find_map(|dir| {
        let dir = if dir.is_empty() { "." } else { dir };
        let full = CString::new([dir.as_bytes(), b"/", file.to_bytes()].concat()).ok()?;
        (libc::access(super::place::find(&full).as_ptr(), libc::X_OK) == 0).then_some(full)
    })
}
pub unsafe extern "C" fn execvp(file: *const c_char, argv: Strings) -> c_int {
    match search(file, environ) {
        Some(path) => execve(path.as_ptr(), argv, environ),
        None => errno::fail(libc::ENOENT),
    }
}

fn status_to_mac(status: c_int) -> c_int {
    if libc::WIFSIGNALED(status) {
        status & !0x7f | signal::to_mac(libc::WTERMSIG(status))
    } else if libc::WIFSTOPPED(status) {
        0x7f | signal::to_mac(libc::WSTOPSIG(status)) << 8
    } else {
        status
    }
}

pub unsafe fn put_rusage(out: *mut u8, u: &libc::rusage) {
    super::time::put_timeval(out, &u.ru_utime);
    super::time::put_timeval(out.add(16), &u.ru_stime);
    let rest = [
        u.ru_maxrss * 1024, u.ru_ixrss, u.ru_idrss, u.ru_isrss, u.ru_minflt, u.ru_majflt, u.ru_nswap,
        u.ru_inblock, u.ru_oublock, u.ru_msgsnd, u.ru_msgrcv, u.ru_nsignals, u.ru_nvcsw, u.ru_nivcsw,
    ];
    for (i, v) in rest.into_iter().enumerate() {
        put(out, 32 + i * 8, v);
    }
}
pub unsafe extern "C" fn wait4(pid: c_int, status: *mut c_int, options: c_int, usage: *mut u8) -> c_int {
    let mut s = 0;
    let mut u = std::mem::zeroed();
    let options = super::bits(options as u32, &[(1, 1), (2, 2), (0x10, libc::WCONTINUED as u32)]);
    let r = libc::wait4(pid, &mut s, options as c_int, &mut u);
    if r > 0 {
        if !status.is_null() {
            *status = status_to_mac(s);
        }
        if !usage.is_null() {
            put_rusage(usage, &u);
        }
    }
    r
}
pub unsafe extern "C" fn waitpid(pid: c_int, status: *mut c_int, options: c_int) -> c_int {
    wait4(pid, status, options, std::ptr::null_mut())
}
pub unsafe extern "C" fn wait(status: *mut c_int) -> c_int {
    wait4(-1, status, 0, std::ptr::null_mut())
}
pub unsafe extern "C" fn getrusage(who: c_int, out: *mut u8) -> c_int {
    let mut u = std::mem::zeroed();
    let r = libc::getrusage(who, &mut u);
    if r == 0 {
        put_rusage(out, &u);
    }
    r
}

const NO_LIMIT: u64 = i64::MAX as u64;
fn resource(mac: c_int) -> Option<libc::c_int> {
    Some(match mac & 0xff {
        0 => libc::RLIMIT_CPU,
        1 => libc::RLIMIT_FSIZE,
        2 => libc::RLIMIT_DATA,
        3 => libc::RLIMIT_STACK,
        4 => libc::RLIMIT_CORE,
        5 => libc::RLIMIT_AS,
        6 => libc::RLIMIT_MEMLOCK,
        7 => libc::RLIMIT_NPROC,
        8 => libc::RLIMIT_NOFILE,
        _ => return None,
    } as libc::c_int)
}
pub unsafe extern "C" fn getrlimit(which: c_int, out: *mut u64) -> c_int {
    let Some(which) = resource(which) else { return errno::fail(libc::EINVAL) };
    let mut limit = std::mem::zeroed::<libc::rlimit>();
    let r = libc::getrlimit(which as _, &mut limit);
    if r == 0 {
        *out = limit.rlim_cur.min(NO_LIMIT);
        *out.add(1) = limit.rlim_max.min(NO_LIMIT);
    }
    r
}
pub unsafe extern "C" fn setrlimit(which: c_int, new: *const u64) -> c_int {
    let Some(which) = resource(which) else { return errno::fail(libc::EINVAL) };
    let native = |v: u64| if v >= NO_LIMIT { libc::RLIM_INFINITY } else { v };
    let limit = libc::rlimit { rlim_cur: native(*new), rlim_max: native(*new.add(1)) };
    libc::setrlimit(which as _, &limit)
}

// posix_spawn. The program holds one pointer per object.
enum FileAction {
    Dup(c_int, c_int),
    Close(c_int),
    Open(c_int, CString, c_int, u32),
    Chdir(CString),
}
#[derive(Default)]
pub struct Actions(Vec<FileAction>);
#[derive(Default)]
pub struct Attributes {
    flags: i16,
    group: c_int,
    defaults: u32,
    mask: u32,
}

pub unsafe extern "C" fn actions_init(out: *mut *mut Actions) -> c_int {
    *out = Box::into_raw(Box::default());
    0
}
pub unsafe extern "C" fn actions_destroy(object: *mut *mut Actions) -> c_int {
    drop(Box::from_raw(*object));
    0
}
pub unsafe extern "C" fn actions_dup2(object: *mut *mut Actions, from: c_int, to: c_int) -> c_int {
    (**object).0.push(FileAction::Dup(from, to));
    0
}
pub unsafe extern "C" fn actions_inherit(object: *mut *mut Actions, fd: c_int) -> c_int {
    actions_dup2(object, fd, fd)
}
pub unsafe extern "C" fn actions_close(object: *mut *mut Actions, fd: c_int) -> c_int {
    (**object).0.push(FileAction::Close(fd));
    0
}
pub unsafe extern "C" fn actions_open(object: *mut *mut Actions, fd: c_int, path: *const c_char, flags: c_int, mode: u16) -> c_int {
    (**object).0.push(FileAction::Open(fd, CStr::from_ptr(path).to_owned(), flags, mode as u32));
    0
}
pub unsafe extern "C" fn actions_chdir(object: *mut *mut Actions, path: *const c_char) -> c_int {
    (**object).0.push(FileAction::Chdir(CStr::from_ptr(path).to_owned()));
    0
}
pub unsafe extern "C" fn attr_init(out: *mut *mut Attributes) -> c_int {
    *out = Box::into_raw(Box::default());
    0
}
pub unsafe extern "C" fn attr_destroy(object: *mut *mut Attributes) -> c_int {
    drop(Box::from_raw(*object));
    0
}
pub unsafe extern "C" fn attr_setflags(object: *mut *mut Attributes, flags: i16) -> c_int {
    (**object).flags = flags;
    0
}
pub unsafe extern "C" fn attr_setpgroup(object: *mut *mut Attributes, group: c_int) -> c_int {
    (**object).group = group;
    0
}
pub unsafe extern "C" fn attr_setsigdefault(object: *mut *mut Attributes, set: *const u32) -> c_int {
    (**object).defaults = *set;
    0
}
pub unsafe extern "C" fn attr_setsigmask(object: *mut *mut Attributes, set: *const u32) -> c_int {
    (**object).mask = *set;
    0
}

/// Runs in the child. Returns only on failure, with a Linux error number.
unsafe fn child(c: &Command, argv: Strings, envp: Strings, actions: Option<&Actions>, attr: Option<&Attributes>, keep: c_int) -> c_int {
    let error = || *libc::__errno_location();
    if let Some(a) = attr {
        if a.flags & 0x400 != 0 {
            libc::setsid();
        }
        if a.flags & 0x02 != 0 && libc::setpgid(0, a.group) != 0 {
            return error();
        }
        if a.flags & 0x04 != 0 {
            for n in (1..32).filter(|n| a.defaults >> (n - 1) & 1 != 0) {
                signal::signal(n, 0);
            }
        }
        if a.flags & 0x08 != 0 {
            libc::sigprocmask(libc::SIG_SETMASK, &signal::set_to_linux(a.mask), std::ptr::null_mut());
        }
        if a.flags & 0x4000 != 0 {
            // Every descriptor closes unless an action below names it.
            if libc::syscall(libc::SYS_close_range, 3, c_int::MAX, 4) != 0 {
                // anyOS does not have this call yet.
                for fd in 3..libc::sysconf(libc::_SC_OPEN_MAX).clamp(256, 4096) as c_int {
                    libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC);
                }
            }
        }
    }
    for action in actions.map_or(&[][..], |a| &a.0) {
        let ok = match action {
            FileAction::Dup(from, to) if from == to => libc::fcntl(*from, libc::F_SETFD, 0) >= 0,
            FileAction::Dup(from, to) => libc::dup2(*from, *to) >= 0,
            FileAction::Close(fd) => {
                if *fd != keep { libc::close(*fd); }
                true
            }
            FileAction::Open(fd, path, flags, mode) => {
                let opened = super::fs::open(path.as_ptr(), *flags, *mode);
                opened >= 0 && (opened == *fd || (libc::dup2(opened, *fd) >= 0 && libc::close(opened) == 0))
            }
            FileAction::Chdir(path) => libc::chdir(path.as_ptr()) == 0,
        };
        if !ok {
            return error();
        }
    }
    run(c, argv, envp);
    error()
}

pub unsafe extern "C" fn posix_spawn(
    pid: *mut c_int, path: *const c_char, actions: *const *const Actions,
    attr: *const *const Attributes, argv: Strings, envp: Strings,
) -> c_int {
    let c = command(CStr::from_ptr(path), argv, envp);
    let envp = if envp.is_null() { environ } else { envp };
    let mut pipe = [0; 2];
    if libc::pipe2(pipe.as_mut_ptr(), libc::O_CLOEXEC) != 0 {
        return errno::returned(*libc::__errno_location());
    }
    // Keep the pipe out of the range that actions usually replace.
    let report = libc::fcntl(pipe[1], libc::F_DUPFD_CLOEXEC, 200);
    let report = if report < 0 { pipe[1] } else { libc::close(pipe[1]); report };
    let actions = if actions.is_null() { None } else { (*actions).as_ref() };
    let attributes = if attr.is_null() { None } else { (*attr).as_ref() };
    const SETEXEC: i16 = 0x40;
    if attributes.is_some_and(|a| a.flags & SETEXEC != 0) {
        return errno::returned(child(&c, argv, envp, actions, attributes, report));
    }
    let r = libc::fork();
    if r == 0 {
        let error = child(&c, argv, envp, actions, attributes, report);
        libc::write(report, (&raw const error).cast(), 4);
        libc::_exit(127);
    }
    let fork_error = *libc::__errno_location();
    libc::close(report);
    let mut error: c_int = 0;
    if r > 0 {
        let n = loop {
            let n = libc::read(pipe[0], (&raw mut error).cast::<c_void>(), 4);
            if n >= 0 || *libc::__errno_location() != libc::EINTR {
                break n;
            }
        };
        if n == 4 {
            libc::waitpid(r, std::ptr::null_mut(), 0);
        } else {
            error = 0;
            if !pid.is_null() {
                *pid = r;
            }
        }
    } else {
        error = fork_error;
    }
    libc::close(pipe[0]);
    errno::returned(error)
}
/// Starts the shell of MXE. `system` and `popen` of the C library take that of the host.
unsafe fn shell(line: *const c_char, actions: &mut Actions, attributes: &mut Attributes) -> Result<c_int, c_int> {
    let argv = [c"sh".as_ptr(), c"-c".as_ptr(), line, std::ptr::null()];
    let (actions, attributes) = (&raw const *actions, &raw const *attributes);
    let mut pid = 0;
    match posix_spawn(&mut pid, c"/bin/sh".as_ptr(), &actions, &attributes, argv.as_ptr().cast(), std::ptr::null()) {
        0 => Ok(pid),
        error => Err(error),
    }
}
pub unsafe extern "C" fn system(line: *const c_char) -> c_int {
    if line.is_null() {
        return 1;
    }
    let (mut quiet, mut old): (libc::sigaction, [libc::sigaction; 2]) = std::mem::zeroed();
    quiet.sa_sigaction = libc::SIG_IGN;
    let signals = [libc::SIGINT, libc::SIGQUIT];
    for (signal, old) in signals.iter().zip(&mut old) {
        libc::sigaction(*signal, &quiet, old);
    }
    let (mut block, mut mask): (libc::sigset_t, libc::sigset_t) = std::mem::zeroed();
    libc::sigaddset(&mut block, libc::SIGCHLD);
    libc::pthread_sigmask(libc::SIG_BLOCK, &block, &mut mask);
    // The shell gets the two signals and an empty mask again.
    const DEFAULTS_AND_MASK: i16 = 4 | 8;
    let mut attributes = Attributes { flags: DEFAULTS_AND_MASK, defaults: 1 << 1 | 1 << 2, ..Attributes::default() };
    let mut status = 127 << 8;
    let error = match shell(line, &mut Actions::default(), &mut attributes) {
        Ok(pid) => loop {
            let r = waitpid(pid, &mut status, 0);
            if r == pid {
                break 0;
            }
            let error = *libc::__errno_location();
            if error != libc::EINTR {
                status = -1;
                break error;
            }
        },
        Err(_) => 0,
    };
    libc::pthread_sigmask(libc::SIG_SETMASK, &mask, std::ptr::null_mut());
    for (signal, old) in signals.iter().zip(&old) {
        libc::sigaction(*signal, old, std::ptr::null_mut());
    }
    if error != 0 {
        *libc::__errno_location() = error;
    }
    status
}
/// Streams of `popen` with their processes.
static PIPES: std::sync::Mutex<Vec<(usize, c_int)>> = std::sync::Mutex::new(Vec::new());
/// The locks that a fork holds, see `fork`.
pub fn try_hold(held: &mut Vec<super::fork::Held>) -> Option<()> {
    held.push(super::fork::try_hold(&PIPES)?);
    Some(())
}
pub unsafe fn popen(line: *const c_char, mode: *const c_char) -> *mut libc::FILE {
    let reads = *mode as u8 == b'r';
    let mut ends = [0; 2];
    if libc::pipe2(ends.as_mut_ptr(), libc::O_CLOEXEC) != 0 {
        return std::ptr::null_mut();
    }
    let (mine, theirs) = if reads { (ends[0], ends[1]) } else { (ends[1], ends[0]) };
    let started = shell(line, &mut Actions(vec![FileAction::Dup(theirs, reads as c_int)]), &mut Attributes::default());
    libc::close(theirs);
    let stream = match started {
        Ok(_) => libc::fdopen(mine, if reads { c"r".as_ptr() } else { c"w".as_ptr() }),
        Err(_) => std::ptr::null_mut(),
    };
    if stream.is_null() {
        libc::close(mine);
    } else if let Ok(pid) = started {
        PIPES.lock().unwrap().push((stream as usize, pid));
    }
    stream
}
pub unsafe extern "C" fn pclose(stream: *mut libc::FILE) -> c_int {
    let found = {
        let mut pipes = PIPES.lock().unwrap();
        pipes.iter().position(|p| p.0 == stream as usize).map(|n| pipes.swap_remove(n).1)
    };
    let Some(pid) = found else { return errno::fail(libc::ECHILD) };
    libc::fclose(stream);
    let mut status = 0;
    while waitpid(pid, &mut status, 0) < 0 {
        if *libc::__errno_location() != libc::EINTR {
            return -1;
        }
    }
    status
}
pub unsafe extern "C" fn posix_spawnp(
    pid: *mut c_int, file: *const c_char, actions: *const *const Actions,
    attr: *const *const Attributes, argv: Strings, envp: Strings,
) -> c_int {
    match search(file, environ) {
        Some(path) => posix_spawn(pid, path.as_ptr(), actions, attr, argv, envp),
        None => 2,
    }
}

/// `struct passwd` has change time, class and expiry on macOS.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Passwd {
    name: *mut c_char,
    password: *mut c_char,
    uid: u32,
    gid: u32,
    change: i64,
    class: *const c_char,
    gecos: *mut c_char,
    dir: *mut c_char,
    shell: *mut c_char,
    expire: i64,
}
/// The folder that Core Foundation takes for that of the user, for tests.
fn fixed_home() -> Option<*mut c_char> {
    struct Text(Option<std::ffi::CString>);
    static HOME: std::sync::OnceLock<Text> = std::sync::OnceLock::new();
    let text = HOME.get_or_init(|| Text(std::env::var("CFFIXED_USER_HOME").ok().and_then(|v| std::ffi::CString::new(v).ok())));
    text.0.as_ref().map(|t| t.as_ptr().cast_mut())
}
fn passwd(p: &libc::passwd) -> Passwd {
    let own = p.pw_uid == unsafe { libc::getuid() };
    let dir = if own { fixed_home() } else { None }.unwrap_or(p.pw_dir);
    Passwd {
        name: p.pw_name, password: p.pw_passwd, uid: p.pw_uid, gid: p.pw_gid, change: 0,
        class: c"".as_ptr(), gecos: p.pw_gecos, dir, shell: p.pw_shell, expire: 0,
    }
}
static mut PASSWD: std::mem::MaybeUninit<Passwd> = std::mem::MaybeUninit::uninit();
unsafe fn keep(p: *mut libc::passwd) -> *mut Passwd {
    if p.is_null() {
        return std::ptr::null_mut();
    }
    let slot = (&raw mut PASSWD) as *mut Passwd;
    slot.write(passwd(&*p));
    slot
}
/// The user of this process as the environment describes it. A program that anyOS
/// starts itself finds no `/etc/passwd`. The texts are never freed.
unsafe fn myself() -> Option<&'static libc::passwd> {
    struct Entry(Option<libc::passwd>);
    unsafe impl Send for Entry {}
    unsafe impl Sync for Entry {}
    static ENTRY: std::sync::OnceLock<Entry> = std::sync::OnceLock::new();
    ENTRY.get_or_init(|| {
        let text = |name: &str| std::env::var(name).ok().and_then(|v| std::ffi::CString::new(v).ok()).map(|v| v.into_raw());
        let (Some(name), Some(dir)) = (text("USER"), text("HOME")) else { return Entry(None) };
        let mut p: libc::passwd = std::mem::zeroed();
        (p.pw_name, p.pw_gecos, p.pw_dir) = (name, name, dir);
        (p.pw_passwd, p.pw_shell) = (c"*".as_ptr().cast_mut(), c"/bin/sh".as_ptr().cast_mut());
        (p.pw_uid, p.pw_gid) = (libc::getuid(), libc::getgid());
        Entry(Some(p))
    }).0.as_ref()
}
unsafe fn is_named(p: &libc::passwd, name: *const c_char) -> bool {
    libc::strcmp(p.pw_name, name) == 0
}
pub unsafe extern "C" fn getpwnam(name: *const c_char) -> *mut Passwd {
    let p = libc::getpwnam(name);
    keep(if p.is_null() { myself().filter(|p| is_named(p, name)).map_or(p, |p| std::ptr::from_ref(p).cast_mut()) } else { p })
}
pub unsafe extern "C" fn getpwuid(uid: u32) -> *mut Passwd {
    let p = libc::getpwuid(uid);
    keep(if p.is_null() { myself().filter(|p| p.pw_uid == uid).map_or(p, |p| std::ptr::from_ref(p).cast_mut()) } else { p })
}
unsafe fn finish(r: c_int, native: &libc::passwd, found: *mut libc::passwd, own: Option<&libc::passwd>, out: *mut Passwd, result: *mut *mut Passwd) -> c_int {
    *result = std::ptr::null_mut();
    if let (true, Some(own)) = (found.is_null(), own) {
        *out = passwd(own);
        *result = out;
        return 0;
    }
    if !found.is_null() {
        *out = passwd(native);
        *result = out;
    }
    errno::returned(r)
}
pub unsafe extern "C" fn getpwnam_r(name: *const c_char, out: *mut Passwd, buffer: *mut c_char, len: usize, result: *mut *mut Passwd) -> c_int {
    let (mut native, mut found) = (std::mem::zeroed(), std::ptr::null_mut());
    let r = libc::getpwnam_r(name, &mut native, buffer, len, &mut found);
    finish(r, &native, found, myself().filter(|p| is_named(p, name)), out, result)
}
pub unsafe extern "C" fn getpwuid_r(uid: u32, out: *mut Passwd, buffer: *mut c_char, len: usize, result: *mut *mut Passwd) -> c_int {
    let (mut native, mut found) = (std::mem::zeroed(), std::ptr::null_mut());
    let r = libc::getpwuid_r(uid, &mut native, buffer, len, &mut found);
    finish(r, &native, found, myself().filter(|p| p.pw_uid == uid), out, result)
}
