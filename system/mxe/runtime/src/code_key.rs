//! Asks `mxe` for the key of the kept translation, see `bin/mxe/src/code_key.rs`.
use std::mem::{offset_of, size_of_val, zeroed};

pub const SIZE: usize = 32;
/// `mxe` looks every few milliseconds. Without it a start must not take long.
const PATIENCE_MS: u32 = 400;

/// None if nothing may be kept for this program.
pub fn ask() -> Option<[u8; SIZE]> {
    let name = std::env::var("MXE_CODE").ok()?;
    let name = name.strip_prefix('@')?.as_bytes();
    let mut address: libc::sockaddr_un = unsafe { zeroed() };
    if name.len() + 1 > address.sun_path.len() {
        return None;
    }
    address.sun_family = libc::AF_UNIX as _;
    for (to, from) in address.sun_path[1..].iter_mut().zip(name) {
        *to = *from as _;
    }
    let length = offset_of!(libc::sockaddr_un, sun_path) + 1 + name.len();
    let fd = unsafe { libc::socket(libc::AF_UNIX, libc::SOCK_STREAM | libc::SOCK_CLOEXEC | libc::SOCK_NONBLOCK, 0) };
    if fd < 0 {
        return None;
    }
    let mut key = [0u8; SIZE];
    let good = unsafe { connect(fd, &address, length) && receive(fd, &mut key) };
    unsafe { libc::close(fd) };
    good.then_some(key)
}

/// Only a few can wait for an answer at the same time.
unsafe fn connect(fd: i32, address: &libc::sockaddr_un, length: usize) -> bool {
    for _ in 0..PATIENCE_MS / 2 {
        if libc::connect(fd, std::ptr::from_ref(address).cast(), length as _) == 0 {
            return true;
        }
        if !matches!(std::io::Error::last_os_error().raw_os_error(), Some(libc::EAGAIN | libc::EINTR | libc::EINPROGRESS)) {
            return false;
        }
        libc::usleep(2000);
    }
    false
}

unsafe fn receive(fd: i32, key: &mut [u8; SIZE]) -> bool {
    let mut have = 0;
    while have < key.len() {
        let mut one = libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
        if libc::poll(&mut one, 1, PATIENCE_MS as _) <= 0 {
            return false;
        }
        let n = libc::recv(fd, key[have..].as_mut_ptr().cast(), size_of_val(&key[have..]), 0);
        if n <= 0 {
            return false;
        }
        have += n as usize;
    }
    true
}
