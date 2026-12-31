//! `aos COMMAND ARGUMENTS...` of macOS programs, see `docs/aos.md`.
//!
//! A macOS process can only become this host, so the host does what
//! `bin/lxe/linux/aos.c` does for Linux: the kernel starts the command and asks
//! the user, this process passes signals on and waits.
use std::ffi::CString;
use std::sync::atomic::{AtomicI64, Ordering::Relaxed};

/// Where `aos` is found: the program that this host would load is itself.
pub const PROGRAM: &std::ffi::CStr = c"/System/mxe/bin/mxe-host";

const CALL: libc::c_long = 0x4159434d;
const START: usize = 0;
const SIGNAL: usize = 1;
const GO_ON: usize = 2;

static COMMAND: AtomicI64 = AtomicI64::new(0);

fn call(op: usize, a: usize, b: usize) -> Result<i64, i32> {
    match unsafe { libc::syscall(CALL, op, a, b) } {
        -1 => Err(unsafe { *libc::__errno_location() }),
        value => Ok(value),
    }
}

extern "C" fn forward(signal: libc::c_int) {
    let command = COMMAND.load(Relaxed);
    let errno = unsafe { *libc::__errno_location() };
    if command > 0 {
        let _ = call(SIGNAL, command as usize, signal as usize);
    }
    unsafe { *libc::__errno_location() = errno };
}

fn refused(errno: i32, sudo: bool) -> (&'static str, i32) {
    match errno {
        libc::EPERM if sudo => ("sudo runs only programs of the system that nobody else can change", 126),
        libc::EACCES | libc::EPERM => ("not allowed. The answer on the desktop was no, or this program may not use anyOS commands.", 126),
        libc::EBUSY => ("too many wrong passwords, try again later", 126),
        libc::ENOENT => ("command not found", 127),
        libc::EINVAL => ("the arguments are too long or not UTF-8", 126),
        libc::ENOSYS => ("this version of anyOS does not have it", 126),
        _ => ("the command could not be started", 126),
    }
}

/// Runs the command in `words` and ends with its exit code.
pub fn run(words: &[CString]) -> ! {
    if matches!(words, [only] if only.as_bytes() == b"--help") {
        print!("{}", include!("../../../../libs/aos/help.inc"));
        std::process::exit(0);
    }
    let bytes: Vec<u8> = words.iter().flat_map(|word| word.as_bytes_with_nul()).copied().collect();
    // Before the start, so that no key is lost.
    let mut op = START;
    let command = loop {
        match call(op, bytes.as_ptr() as usize, bytes.len()) {
            Ok(command) => break command,
            Err(libc::EAGAIN) => {
                if op == START {
                    eprintln!("aos: waiting for your answer on the desktop");
                    op = GO_ON;
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            Err(errno) => {
                let sudo = words.first().is_some_and(|word| word.as_bytes() == b"sudo");
                let (text, code) = refused(errno, sudo);
                eprintln!("aos: {text}");
                std::process::exit(code);
            }
        }
    };
    COMMAND.store(command, Relaxed);
    for signal in [libc::SIGHUP, libc::SIGINT, libc::SIGQUIT, libc::SIGUSR1, libc::SIGUSR2, libc::SIGTERM] {
        unsafe { libc::signal(signal, forward as *const () as libc::sighandler_t) };
    }
    let mut status = 0;
    while unsafe { libc::waitpid(command as i32, &mut status, 0) } != command as i32 {
        if unsafe { *libc::__errno_location() } != libc::EINTR {
            eprintln!("aos: the command is gone");
            std::process::exit(126);
        }
    }
    std::process::exit(if libc::WIFSIGNALED(status) { 128 + libc::WTERMSIG(status) } else { libc::WEXITSTATUS(status) })
}
