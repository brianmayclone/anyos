//! Connections of the system. Each has a thread, because sending waits until
//! the other side has everything. The game only touches the two buffers.

use alloc::string::String;
use alloc::vec::Vec;
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, AtomicUsize, Ordering::*};

use anyos_std::net;
use anyos_std::process::Thread;

use super::protocol::PORT;

/// Enough for the largest server and those at its gate.
const SLOTS: usize = super::rules::PLAYERS + 8;
const FREE: u8 = 0;
/// Waits for its thread to look up an address, or to take over a socket.
const CALLING: u8 = 1;
const TAKING: u8 = 2;
const RUNNING: u8 = 3;
const OPEN: u8 = 4;
const LOST: u8 = 5;
const CLOSING: u8 = 6;
/// Bytes received and not read yet, more waits in the system.
const UNREAD: usize = 4 * 1024 * 1024;

struct Buffers {
    input: Vec<u8>,
    output: Vec<u8>,
    address: String,
}

struct Slot {
    state: AtomicU8,
    socket: AtomicU32,
    sending: AtomicUsize,
    busy: AtomicBool,
    data: UnsafeCell<Buffers>,
    /// Only the thread of the game touches it, when it starts a connection.
    thread: UnsafeCell<Option<Thread>>,
}

// The buffers are only reached through `with`, one thread at a time.
unsafe impl Sync for Slot {}

static SLOT: [Slot; SLOTS] = [const {
    Slot {
        state: AtomicU8::new(FREE),
        socket: AtomicU32::new(0),
        sending: AtomicUsize::new(0),
        busy: AtomicBool::new(false),
        data: UnsafeCell::new(Buffers { input: Vec::new(), output: Vec::new(), address: String::new() }),
        thread: UnsafeCell::new(None),
    }
}; SLOTS];

impl Slot {
    fn with<T>(&self, work: impl FnOnce(&mut Buffers) -> T) -> T {
        while self.busy.compare_exchange_weak(false, true, Acquire, Relaxed).is_err() {
            anyos_std::process::yield_cpu();
        }
        let out = work(unsafe { &mut *self.data.get() });
        self.busy.store(false, Release);
        out
    }
}

/// One end of a connection. It closes when dropped.
pub struct Link(usize);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    Calling,
    Open,
    Lost,
}

impl Link {
    /// Call a server: a name or an address, with a port if it is not ours.
    pub fn call(address: &str) -> Option<Link> {
        Self::start(CALLING, 0, address)
    }

    /// Look after an accepted socket.
    pub fn take(socket: u32) -> Option<Link> {
        Self::start(TAKING, socket, "")
    }

    fn start(state: u8, socket: u32, address: &str) -> Option<Link> {
        let at = SLOT.iter().position(|s| s.state.load(Acquire) == FREE)?;
        let slot = &SLOT[at];
        // The last thread here is at its end. Dropping it frees its stack.
        let thread = unsafe { &mut *slot.thread.get() };
        *thread = None;
        slot.with(|b| {
            b.input = Vec::new();
            b.output = Vec::new();
            b.address = String::from(address);
        });
        slot.socket.store(socket, Relaxed);
        slot.sending.store(0, Relaxed);
        slot.state.store(state, Release);
        *thread = Thread::spawn_with_stack(serve, 128 * 1024, "forger-net").ok();
        if thread.is_none() {
            slot.state.store(FREE, Release);
            return None;
        }
        Some(Link(at))
    }

    pub fn number(&self) -> usize {
        self.0
    }

    pub fn state(&self) -> State {
        match SLOT[self.0].state.load(Acquire) {
            OPEN => State::Open,
            LOST => State::Lost,
            _ => State::Calling,
        }
    }

    pub fn read(&self) -> Vec<u8> {
        SLOT[self.0].with(|b| core::mem::take(&mut b.input))
    }

    pub fn write(&self, bytes: &mut Vec<u8>) {
        if !bytes.is_empty() {
            SLOT[self.0].with(|b| b.output.append(bytes));
        }
    }

    /// Bytes on their way.
    pub fn waiting(&self) -> usize {
        let slot = &SLOT[self.0];
        slot.with(|b| b.output.len()) + slot.sending.load(Relaxed)
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        SLOT[self.0].state.store(CLOSING, Release);
    }
}

fn serve() {
    for slot in &SLOT {
        for wanted in [CALLING, TAKING] {
            if slot.state.compare_exchange(wanted, RUNNING, AcqRel, Relaxed).is_ok() {
                run(slot, wanted == CALLING);
                return;
            }
        }
    }
}

fn run(slot: &Slot, call: bool) {
    let socket = if call {
        let address = slot.with(|b| b.address.clone());
        dial(&address)
    } else {
        slot.socket.load(Relaxed)
    };
    let next = if socket == u32::MAX { LOST } else { OPEN };
    // The game may have hung up in the meantime.
    let _ = slot.state.compare_exchange(RUNNING, next, AcqRel, Relaxed);
    let mut buf = alloc::vec![0u8; 16 * 1024];
    let mut leaving = false;
    loop {
        let state = slot.state.load(Acquire);
        if state == LOST {
            anyos_std::process::sleep(20);
            continue;
        }
        leaving |= state == CLOSING;
        let mut idle = true;
        let out = slot.with(|b| {
            let part = b.output.len().min(64 * 1024);
            let rest = b.output.split_off(part);
            let out = core::mem::replace(&mut b.output, rest);
            slot.sending.store(out.len(), Relaxed);
            out
        });
        if !out.is_empty() && socket != u32::MAX {
            idle = false;
            if net::tcp_send(socket, &out) != out.len() as u32 {
                let _ = slot.state.compare_exchange(OPEN, LOST, AcqRel, Relaxed);
            }
            slot.sending.store(0, Relaxed);
        }
        if leaving {
            if idle || socket == u32::MAX || slot.state.load(Acquire) == LOST {
                break;
            }
            // Say the last words, then go.
            let more = slot.with(|b| !b.output.is_empty());
            if !more {
                break;
            }
            continue;
        }
        let room = slot.with(|b| b.input.len() < UNREAD);
        match net::tcp_recv_available(socket) {
            n if n >= u32::MAX - 1 => {
                let _ = slot.state.compare_exchange(OPEN, LOST, AcqRel, Relaxed);
            }
            0 => {}
            _ if !room => {}
            _ => {
                idle = false;
                let n = net::tcp_recv(socket, &mut buf);
                if n != u32::MAX && n > 0 {
                    slot.with(|b| b.input.extend_from_slice(&buf[..n as usize]));
                }
            }
        }
        if idle {
            anyos_std::process::sleep(3);
        }
    }
    if socket != u32::MAX {
        net::tcp_close(socket);
    }
    slot.with(|b| *b = Buffers { input: Vec::new(), output: Vec::new(), address: String::new() });
    slot.state.store(FREE, Release);
}

fn dial(address: &str) -> u32 {
    let address = address.trim();
    let (host, port) = match address.rsplit_once(':') {
        Some((host, port)) => (host, port.parse().unwrap_or(0)),
        None => (address, PORT),
    };
    if host.is_empty() || port == 0 {
        return u32::MAX;
    }
    let mut ip = [0u8; 4];
    let mut parts = host.split('.').map(|p| p.parse::<u8>());
    let plain = ip.iter_mut().all(|b| parts.next().is_some_and(|p| p.map(|v| *b = v).is_ok())) && parts.next().is_none();
    if !plain && net::dns(host, &mut ip) != 0 {
        return u32::MAX;
    }
    net::tcp_connect(&ip, port, 6000)
}
