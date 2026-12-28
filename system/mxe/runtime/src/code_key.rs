//! Asks `mxe` for the key of the kept translation, see `bin/mxe/src/code_key.rs`.
use std::mem::{offset_of, size_of, zeroed};

/// Nothing of it stays in memory after its use.
#[derive(Default)]
pub struct Key(pub [u8; 32]);
impl Drop for Key {
    fn drop(&mut self) {
        unsafe { libc::explicit_bzero(self.0.as_mut_ptr().cast(), self.0.len()) };
    }
}

/// `mxe` looks every few milliseconds. Without it a start must not take long.
const PATIENCE_MS: u32 = 400;

/// False if nothing may be kept for this program.
pub fn ask(key: &mut Key) -> bool {
    std::env::var("MXE_CODE").is_ok_and(|name| from(&name, key).is_some())
}

fn from(name: &str, key: &mut Key) -> Option<()> {
    let owner = name.strip_prefix("@mxe-")?.strip_suffix("-code")?.parse().ok()?;
    let name = name[1..].as_bytes();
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
    let good = unsafe { connect(fd, &address, length) && belongs_to(fd, owner) && receive(fd, &mut key.0) };
    unsafe { libc::close(fd) };
    good.then_some(())
}

/// When `mxe` has ended before its program, others can take the name and offer
/// a key that they know. The number of a process is not used again.
unsafe fn belongs_to(fd: i32, owner: i32) -> bool {
    let mut peer: libc::ucred = zeroed();
    let mut size = size_of::<libc::ucred>() as libc::socklen_t;
    libc::getsockopt(fd, libc::SOL_SOCKET, libc::SO_PEERCRED, (&raw mut peer).cast(), &mut size) == 0
        && peer.pid == owner
        && peer.uid == libc::getuid()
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

unsafe fn receive(fd: i32, key: &mut [u8]) -> bool {
    let mut have = 0;
    while have < key.len() {
        let mut one = libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
        if libc::poll(&mut one, 1, PATIENCE_MS as _) <= 0 {
            return false;
        }
        let n = libc::recv(fd, key[have..].as_mut_ptr().cast(), key.len() - have, 0);
        if n <= 0 {
            return false;
        }
        have += n as usize;
    }
    true
}
