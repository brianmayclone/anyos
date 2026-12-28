//! Tells the end of a process. anyOS has no descriptors for processes, so a
//! thread waits for each one. A child is left for the program to collect.
use std::ffi::c_int;
use std::time::Duration;

/// An event descriptor that can be read once this process has ended, or -1.
pub unsafe fn watch(pid: c_int) -> c_int {
    if pid <= 0 || libc::kill(pid, 0) != 0 && *libc::__errno_location() == libc::ESRCH {
        *libc::__errno_location() = libc::ESRCH;
        return -1;
    }
    let event = libc::eventfd(0, libc::EFD_NONBLOCK | libc::EFD_CLOEXEC);
    // The watch can go first, and its number belong to another file then.
    let own = libc::fcntl(event, libc::F_DUPFD_CLOEXEC, 0);
    let tell = move || {
        // Signals of the program are for its own threads.
        let mut all: libc::sigset_t = std::mem::zeroed();
        libc::sigfillset(&mut all);
        libc::pthread_sigmask(libc::SIG_BLOCK, &all, std::ptr::null_mut());
        wait(pid);
        libc::eventfd_write(own, 1);
        libc::close(own);
    };
    if event < 0 || own < 0 || std::thread::Builder::new().stack_size(64 << 10).spawn(move || tell()).is_err() {
        let reason = *libc::__errno_location();
        libc::close(event);
        libc::close(own);
        *libc::__errno_location() = reason;
        return -1;
    }
    event
}

unsafe fn wait(pid: c_int) {
    loop {
        let mut end: libc::siginfo_t = std::mem::zeroed();
        if libc::waitid(libc::P_PID, pid as u32, &mut end, libc::WEXITED | libc::WNOWAIT) == 0 {
            return;
        }
        match *libc::__errno_location() {
            libc::EINTR => {}
            // Not a child, or collected already: nothing to wait on, only to look.
            _ if libc::kill(pid, 0) != 0 && *libc::__errno_location() == libc::ESRCH => return,
            _ => std::thread::sleep(Duration::from_millis(100)),
        }
    }
}
