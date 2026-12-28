//! Byte streams of X11 clients: TCP on loopback, or a local socket, which can
//! also carry the descriptors of graphics buffers. A handle names either.
use alloc::{boxed::Box, collections::VecDeque};
use anyos_std::{
    fs,
    net::{self, LxeBuffer, LxeSegment, LxeStream},
    process, sys,
};
use core::{mem::ManuallyDrop, sync::atomic::Ordering};

use crate::x11::{shared::{Fence, Host, Memory}, shm::Segment};

const LOCAL: u32 = 1 << 31;
const GONE: u32 = u32::MAX - 1;
/// A client that does not read its replies must not stop the others.
const PATIENCE_MS: u32 = 10_000;

fn local(handle: u32) -> Option<ManuallyDrop<LxeStream>> {
    (handle & LOCAL != 0 && handle != u32::MAX)
        .then(|| ManuallyDrop::new(LxeStream::from_raw(handle & !LOCAL)))
}

pub fn is_local(handle: u32) -> bool {
    local(handle).is_some()
}

/// Only with a graphics card do clients need more than TCP.
pub fn listen(rootfs: &str, display: u32) -> Option<u32> {
    fs::close(net::open_render_node().ok()?);
    liblxecore::prepare_display_directory(rootfs);
    let path = alloc::format!("/tmp/.X11-unix/X{}", display);
    match LxeStream::listen(&path) {
        Ok(listener) => Some(listener.into_raw() | LOCAL),
        Err(code) => {
            anyos_std::println!("lxe gui: no graphics card for programs, socket error {}", code);
            None
        }
    }
}

pub fn accept(listener: u32) -> Option<u32> {
    Some(local(listener)?.accept().ok()??.into_raw() | LOCAL)
}

pub fn close(handle: u32) {
    match local(handle) {
        Some(stream) => drop(ManuallyDrop::into_inner(stream)),
        None => {
            net::tcp_close(handle);
        }
    }
}

/// Bytes to read, or at least u32::MAX - 1 when the peer has gone.
pub fn available(handle: u32) -> u32 {
    match local(handle) {
        Some(stream) => stream.available().map_or(GONE, |n| n as u32),
        None => net::tcp_recv_available(handle),
    }
}

pub fn receive(handle: u32, out: &mut [u8], descriptors: &mut Descriptors) -> usize {
    let Some(stream) = local(handle) else {
        return net::tcp_recv(handle, out) as usize;
    };
    let mut fds = [0; net::LXE_MAX_FDS];
    let Ok((bytes, count)) = stream.receive(out, &mut fds) else { return 0 };
    for &fd in &fds[..count] {
        if descriptors.0.len() < 64 {
            descriptors.0.push_back(fd);
        } else {
            fs::close(fd);
        }
    }
    bytes
}

/// All of it with the descriptor at its start, or false.
pub fn send(handle: u32, mut data: &[u8], fd: Option<u32>) -> bool {
    let Some(stream) = local(handle) else {
        while !data.is_empty() {
            let n = net::tcp_send(handle, data) as usize;
            if n == 0 || n > data.len() {
                return false;
            }
            data = &data[n..];
        }
        return fd.is_none();
    };
    let mut fds: &[u32] = fd.as_slice();
    let mut waiting = None;
    while !data.is_empty() {
        let n = if fds.is_empty() { stream.write(data) } else { stream.send(data, fds) };
        match n {
            1.. => {
                data = &data[n as usize..];
                fds = &[];
                waiting = None;
            }
            -11 | -4 => {
                let now = sys::uptime_ms();
                if now.wrapping_sub(*waiting.get_or_insert(now)) > PATIENCE_MS {
                    return false;
                }
                process::sleep(1);
            }
            _ => return false,
        }
    }
    true
}

/// Sleep for `ms`, or until a client has sent something.
pub fn wait(handles: &[u32], ms: u32) {
    // Local sockets are only there with a graphics card.
    if handles.iter().any(|&h| is_local(h)) || !net::tcp_wait_readable(handles, ms) {
        process::sleep(ms);
    }
}

/// Whether the client belongs to the program that this server was started for.
/// Everyone on this computer can connect over TCP.
pub fn is_own_program(handle: u32) -> bool {
    net::lxe_is_own_program(handle & !LOCAL, is_local(handle))
}

/// Whether the client may see the windows and the input of this program: the
/// program itself and others of its user. Programs of root run as a user of
/// their own.
pub fn is_same_user(handle: u32) -> bool {
    let own = process::getuid();
    is_own_program(handle) || net::lxe_user(handle & !LOCAL, is_local(handle))
        .is_some_and(|user| user == own || own == 0 && user == liblxecore::homes::ADMINISTRATOR)
}

/// Shared memory of the client, with the client's own rights.
pub fn segment(handle: u32, id: u32, read_only: bool) -> Option<Box<dyn Segment>> {
    let segment = LxeSegment::attach(handle & !LOCAL, is_local(handle), id, read_only).ok()?;
    Some(Box::new(segment))
}

impl Segment for LxeSegment {
    fn size(&self) -> usize { LxeSegment::size(self) }
    fn read_only(&self) -> bool { LxeSegment::read_only(self) }
    fn read(&self, at: usize, out: &mut [u8]) { LxeSegment::read(self, at, out) }
    fn write(&self, at: usize, data: &[u8]) { LxeSegment::write(self, at, data) }
}

/// Received descriptors that no request has taken yet.
#[derive(Default)]
pub struct Descriptors(VecDeque<u32>);

impl Drop for Descriptors {
    fn drop(&mut self) {
        for &fd in &self.0 {
            fs::close(fd);
        }
    }
}

impl Host for Descriptors {
    fn open(&mut self) -> Option<u32> {
        net::open_render_node().ok()
    }

    fn memory(&mut self) -> Option<Box<dyn Memory>> {
        Some(Box::new(Shared(LxeBuffer::graphics(self.0.pop_front()?).ok()?)))
    }

    fn fence(&mut self) -> Option<Box<dyn Fence>> {
        Some(Box::new(Shared(LxeBuffer::memory(self.0.pop_front()?, 4096).ok()?)))
    }

    fn skip(&mut self) {
        if let Some(fd) = self.0.pop_front() {
            fs::close(fd);
        }
    }
}

struct Shared(LxeBuffer);

impl Memory for Shared {
    fn size(&self) -> usize {
        self.0.words().len() * 4
    }

    fn access(&self, begin: bool, write: bool) -> bool {
        self.0.sync(begin, write)
    }

    fn load(&self, at: usize, out: &mut [u32]) {
        for (to, from) in out.iter_mut().zip(&self.0.words()[at..]) {
            *to = from.load(Ordering::Relaxed);
        }
    }

    fn store(&self, at: usize, data: &[u32]) {
        for (from, to) in data.iter().zip(&self.0.words()[at..]) {
            to.store(*from, Ordering::Relaxed);
        }
    }
}

/// The protocol of libxshmfence: 0 is waiting to happen, 1 has happened, and
/// a program that sleeps until then has written -1.
impl Fence for Shared {
    fn triggered(&self) -> bool {
        self.0.words()[0].load(Ordering::Acquire) == 1
    }

    fn trigger(&self) {
        if self.0.words()[0].swap(1, Ordering::AcqRel) == u32::MAX {
            self.0.wake(0);
        }
    }

    fn reset(&self) {
        let _ = self.0.words()[0].compare_exchange(1, 0, Ordering::AcqRel, Ordering::Relaxed);
    }
}
