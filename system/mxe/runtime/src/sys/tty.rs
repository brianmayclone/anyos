//! Terminals and `ioctl`.
use super::{bits, bits_back, errno, get, put};
use std::ffi::{c_char, c_int, c_void};

const INPUT: &[(u32, u32)] = &[
    (0x1, libc::IGNBRK), (0x2, libc::BRKINT), (0x4, libc::IGNPAR), (0x8, libc::PARMRK),
    (0x10, libc::INPCK), (0x20, libc::ISTRIP), (0x40, libc::INLCR), (0x80, libc::IGNCR),
    (0x100, libc::ICRNL), (0x200, libc::IXON), (0x400, libc::IXOFF), (0x800, libc::IXANY),
    (0x2000, libc::IMAXBEL), (0x4000, libc::IUTF8),
];
const OUTPUT: &[(u32, u32)] = &[(0x1, libc::OPOST), (0x2, libc::ONLCR), (0x10, libc::OCRNL), (0x20, libc::ONOCR), (0x40, libc::ONLRET)];
const CONTROL: &[(u32, u32)] = &[
    (0x100, libc::CS6), (0x200, libc::CS7), (0x400, libc::CSTOPB), (0x800, libc::CREAD),
    (0x1000, libc::PARENB), (0x2000, libc::PARODD), (0x4000, libc::HUPCL), (0x8000, libc::CLOCAL),
];
const LOCAL: &[(u32, u32)] = &[
    (0x1, libc::ECHOKE), (0x2, libc::ECHOE), (0x4, libc::ECHOK), (0x8, libc::ECHO), (0x10, libc::ECHONL),
    (0x20, libc::ECHOPRT), (0x40, libc::ECHOCTL), (0x80, libc::ISIG), (0x100, libc::ICANON),
    (0x400, libc::IEXTEN), (0x400000, libc::TOSTOP), (0x800000, libc::FLUSHO), (0x80000000, libc::NOFLSH),
];
/// Linux index of each macOS control character.
const CHARACTERS: [Option<usize>; 20] = [
    Some(4), Some(11), Some(16), Some(2), Some(14), Some(3), Some(12), None, Some(0), Some(1), Some(10),
    None, Some(8), Some(9), Some(15), Some(13), Some(6), Some(5), None, None,
];

unsafe fn to_mac(t: &libc::termios, out: *mut u8) {
    std::ptr::write_bytes(out, 0, 72);
    put(out, 0, bits_back(t.c_iflag, INPUT) as u64);
    put(out, 8, bits_back(t.c_oflag, OUTPUT) as u64);
    put(out, 16, bits_back(t.c_cflag, CONTROL) as u64);
    put(out, 24, bits_back(t.c_lflag, LOCAL) as u64);
    for (m, l) in CHARACTERS.iter().enumerate() {
        *out.add(32 + m) = l.map_or(0xff, |l| t.c_cc[l]);
    }
    put(out, 56, 38400u64);
    put(out, 64, 38400u64);
}
unsafe fn from_mac(p: *const u8, t: &mut libc::termios) {
    let merge = |old: u32, new: u64, table: &[(u32, u32)]| {
        old & !table.iter().fold(0, |a, (_, l)| a | l) | bits(new as u32, table)
    };
    t.c_iflag = merge(t.c_iflag, get(p, 0), INPUT);
    t.c_oflag = merge(t.c_oflag, get(p, 8), OUTPUT);
    t.c_cflag = merge(t.c_cflag, get(p, 16), CONTROL);
    t.c_lflag = merge(t.c_lflag, get(p, 24), LOCAL);
    for (m, l) in CHARACTERS.iter().enumerate() {
        if let Some(l) = l {
            t.c_cc[*l] = *p.add(32 + m);
        }
    }
}

pub unsafe extern "C" fn tcgetattr(fd: c_int, out: *mut u8) -> c_int {
    let mut t = std::mem::zeroed();
    let r = libc::tcgetattr(fd, &mut t);
    if r == 0 {
        to_mac(&t, out);
    }
    r
}
pub unsafe extern "C" fn tcsetattr(fd: c_int, action: c_int, p: *const u8) -> c_int {
    let mut t = std::mem::zeroed();
    if libc::tcgetattr(fd, &mut t) != 0 {
        return -1;
    }
    from_mac(p, &mut t);
    // Bit 0x10 asks to leave speed and size alone, which always happens.
    libc::tcsetattr(fd, action & 3, &t)
}
pub unsafe extern "C" fn tcflow(fd: c_int, action: c_int) -> c_int {
    libc::tcflow(fd, action - 1)
}
pub unsafe extern "C" fn cfmakeraw(p: *mut u8) {
    let mut t = std::mem::zeroed::<libc::termios>();
    from_mac(p, &mut t);
    libc::cfmakeraw(&mut t);
    to_mac(&t, p);
}
pub unsafe extern "C" fn cfgetspeed(p: *const u8) -> u64 {
    get(p, 64)
}
pub unsafe extern "C" fn cfsetspeed(p: *mut u8, speed: u64) -> c_int {
    put(p, 56, speed);
    put(p, 64, speed);
    0
}

/// Once the last program on the other side is gone, macOS reports the end of the
/// input to the owner of a terminal. Linux reports an input error instead.
unsafe fn ended(fd: c_int, result: isize) -> isize {
    if result != -1 || *libc::__errno_location() != libc::EIO {
        return result;
    }
    let mut number: c_int = 0;
    // Only the owner's side has a number.
    let owner = libc::ioctl(fd, libc::TIOCGPTN as _, &mut number) == 0;
    if owner { 0 } else { errno::fail(libc::EIO) as isize }
}
pub unsafe extern "C" fn read(fd: c_int, to: *mut c_void, size: usize) -> isize {
    ended(fd, libc::read(fd, to, size))
}
pub unsafe extern "C" fn readv(fd: c_int, parts: *const libc::iovec, count: c_int) -> isize {
    ended(fd, libc::readv(fd, parts, count))
}

pub unsafe extern "C" fn ioctl(fd: c_int, request: u64, arg: usize) -> c_int {
    let native: u64 = match request as u32 {
        0x4008_7468 => libc::TIOCGWINSZ as _,
        0x8008_7467 => libc::TIOCSWINSZ as _,
        0x8004_667e => libc::FIONBIO as _,
        0x4004_667f => libc::FIONREAD as _,
        0x2000_6601 => return libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC),
        0x2000_6602 => return libc::fcntl(fd, libc::F_SETFD, 0),
        // The three steps of a new terminal: rights, lock, name of its other side.
        0x2000_7454 => return libc::grantpt(fd),
        0x2000_7452 => return libc::unlockpt(fd),
        0x4080_7453 => {
            let failed = libc::ptsname_r(fd, arg as *mut c_char, 128);
            return if failed == 0 { 0 } else { errno::fail(failed) };
        }
        0x2000_7461 => libc::TIOCSCTTY as _,
        0x2000_7471 => libc::TIOCNOTTY as _,
        0x4004_7477 => libc::TIOCGPGRP as _,
        0x8004_7476 => libc::TIOCSPGRP as _,
        0x4004_7473 => libc::TIOCOUTQ as _,
        0x4048_7413 => return tcgetattr(fd, arg as *mut u8),
        r @ 0x8048_7414..=0x8048_7416 => return tcsetattr(fd, (r - 0x8048_7414) as c_int, arg as *const u8),
        other => {
            crate::debug!("ioctl {other:#x} is not known");
            return errno::fail(libc::ENOTTY);
        }
    };
    libc::ioctl(fd, native as _, arg)
}
