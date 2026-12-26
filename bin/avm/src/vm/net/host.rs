//! One socket worker per AVM process. The vCPU only exchanges owned packets
//! and never waits on the worker, even during TCP connection setup.
use super::*;
use alloc::collections::VecDeque;
use anyos_std::{ipc, net, process, sys};
use core::{
    cell::UnsafeCell,
    sync::atomic::{AtomicBool, AtomicU32, Ordering},
};

type Frames = VecDeque<Vec<u8>>;
struct Mailbox {
    busy: AtomicBool,
    queues: UnsafeCell<(Frames, Frames)>,
}
// Access requires a successful acquire. No callback returns borrowed storage.
unsafe impl Sync for Mailbox {}
impl Mailbox {
    fn visit(&self, f: impl FnOnce(&mut Frames, &mut Frames)) {
        if self
            .busy
            .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_ok()
        {
            let (tx, rx) = unsafe { &mut *self.queues.get() };
            f(tx, rx);
            self.busy.store(false, Ordering::Release)
        }
    }
}
static BOX: Mailbox = Mailbox {
    busy: AtomicBool::new(false),
    queues: UnsafeCell::new((VecDeque::new(), VecDeque::new())),
};
/// Segments that one connection may add in one round.
const BURST: usize = 32;
static ON: AtomicBool = AtomicBool::new(false);
/// Received frames wait for the machine.
static NEWS: AtomicBool = AtomicBool::new(false);
/// Wakes the worker when the guest sends. 0 without one.
static CHANNEL: AtomicU32 = AtomicU32::new(0);

pub(in crate::vm) fn waiting() -> bool {
    NEWS.load(Ordering::Acquire)
}
pub struct Worker(process::Thread);
impl Worker {
    pub fn start() -> Option<Self> {
        if ON.swap(true, Ordering::AcqRel) {
            return None;
        }
        let channel = ipc::evt_chan_create(&alloc::format!("avm-network-{}", process::getpid()));
        CHANNEL.store(if channel == u32::MAX { 0 } else { channel }, Ordering::Release);
        match process::Thread::spawn(run, "avm-network") {
            Ok(t) => Some(Self(t)),
            Err(_) => {
                ON.store(false, Ordering::Release);
                close_channel();
                None
            }
        }
    }
    pub fn stop(self) {
        ON.store(false, Ordering::Release);
        self.0.join();
        close_channel();
        NEWS.store(false, Ordering::Release);
        BOX.visit(|tx, rx| {
            tx.clear();
            rx.clear()
        });
    }
}
fn close_channel() {
    let channel = CHANNEL.swap(0, Ordering::AcqRel);
    if channel != 0 {
        ipc::evt_chan_destroy(channel);
    }
}
/// Frames that wait in one direction.
const QUEUE: usize = 128;

pub(in crate::vm) fn exchange(send: &mut Frames, room: usize, mut receive: impl FnMut(Vec<u8>)) {
    if !ON.load(Ordering::Acquire) {
        send.clear();
        return;
    }
    let mut sent = false;
    BOX.visit(|tx, rx| {
        while tx.len() < QUEUE {
            let Some(frame) = send.pop_front() else { break };
            tx.push_back(frame);
            sent = true;
        }
        for frame in rx.drain(..room.min(rx.len())) {
            receive(frame)
        }
        NEWS.store(!rx.is_empty(), Ordering::Release);
    });
    let channel = CHANNEL.load(Ordering::Acquire);
    if sent && channel != 0 {
        ipc::evt_chan_emit(channel, &[1, 0, 0, 0, 0]);
    }
}
struct Binding {
    flow: Flow,
    remote: Ip,
    port: u16,
    last: u32,
}
impl Drop for Binding {
    fn drop(&mut self) {
        net::udp_unbind(self.port);
    }
}
impl Binding {
    fn new(flow: Flow, now: u32) -> Option<Self> {
        let mut cfg = [0; 24];
        if net::get_config(&mut cfg) != 0 {
            return None;
        }
        let remote = if flow.ip == GATEWAY && flow.dst == 53 {
            cfg[12..16].try_into().ok()?
        } else if allowed(flow.ip, &cfg) {
            flow.ip
        } else {
            return None;
        };
        if remote == [0; 4] || remote[0] == 127 {
            return None;
        }
        for n in 0..96 {
            let port = 49152 + ((flow.src.wrapping_add(now as u16).wrapping_add(n)) & 16383);
            if net::udp_bind(port) == 0 {
                let entry = Self {
                    flow,
                    remote,
                    port,
                    last: now,
                };
                if net::udp_set_opt(port, 2, 0) != 0 {
                    return None;
                }
                return Some(entry);
            }
        }
        None
    }
    fn poll(&mut self, rx: &mut Frames) {
        let mut b = [0u8; 1480];
        let n = net::udp_recvfrom(self.port, &mut b) as usize;
        if (8..=b.len()).contains(&n)
            && b[..4] == self.remote
            && u16::from_le_bytes([b[4], b[5]]) == self.flow.dst
            && u16::from_le_bytes([b[6], b[7]]) as usize == n - 8
        {
            rx.push_back(udp(
                &self.flow.mac,
                self.flow.ip,
                CLIENT,
                self.flow.dst,
                self.flow.src,
                &b[8..n],
            ));
        }
    }
}
fn allowed(ip: Ip, cfg: &[u8; 24]) -> bool {
    public(ip) && (0..4).any(|i| ip[i] & cfg[i + 4] != cfg[i] & cfg[i + 4])
}
fn run() {
    let mut ports: Vec<Binding> = Vec::new();
    let mut streams: Vec<Stream> = Vec::new();
    let mut tx = Frames::new();
    let mut rx = Frames::new();
    let mut buffer = vec![0u8; BURST * 1460];
    let channel = CHANNEL.load(Ordering::Acquire);
    let events = if channel != 0 { ipc::evt_chan_subscribe(channel, 0) } else { 0 };
    while ON.load(Ordering::Acquire) {
        BOX.visit(|send, recv| {
            if tx.is_empty() {
                core::mem::swap(&mut tx, send)
            }
            while recv.len() < QUEUE {
                if let Some(b) = rx.pop_front() {
                    recv.push_back(b)
                } else {
                    break;
                }
            }
            NEWS.store(!recv.is_empty(), Ordering::Release);
        });
        if waiting() {
            super::super::crew::ring(waiting);
        }
        let now = sys::uptime_ms();
        ports.retain(|p| now.wrapping_sub(p.last) < 30000);
        streams.retain(|p| now.wrapping_sub(p.last) < 120000 && !p.dead);
        while rx.len() < QUEUE - 2 && ON.load(Ordering::Relaxed) {
            let Some(frame) = tx.pop_front() else { break };
            let Some((flow, proto, p)) = outbound(&frame) else {
                continue;
            };
            if proto == 17 {
                if let Some(i) = ports.iter().position(|v| v.flow == flow).or_else(|| {
                    if ports.len() >= 32 {
                        return None;
                    }
                    ports.push(Binding::new(flow, now)?);
                    Some(ports.len() - 1)
                }) {
                    let e = &mut ports[i];
                    e.last = now;
                    net::udp_sendto(&e.remote, flow.dst, e.port, p, 0);
                }
            } else if let Some(s) = streams.iter_mut().find(|s| s.flow == flow && !s.dead) {
                s.packet(p, now, &mut rx)
            } else if p[13] & 0x17 == 2 && streams.len() < 24 {
                if let Some(s) = Stream::connect(flow, p, now, &mut rx) {
                    streams.push(s)
                }
            }
        }
        for port in &mut ports {
            if rx.len() >= QUEUE {
                break;
            }
            port.poll(&mut rx)
        }
        for s in &mut streams {
            if rx.len() >= QUEUE {
                break;
            }
            s.poll(&mut rx, now, &mut buffer)
        }
        if !rx.is_empty() || !tx.is_empty() {
            // Hand it over at once. A full mailbox needs a moment.
            if waiting() {
                process::sleep(1);
            }
            continue;
        }
        let pause = if streams.is_empty() && ports.is_empty() { 12 } else { 2 };
        if channel == 0 {
            process::sleep(pause);
            continue;
        }
        ipc::evt_chan_wait(channel, events, pause);
        while ipc::evt_chan_poll(channel, events, &mut [0; 5]) {}
    }
    if channel != 0 {
        ipc::evt_chan_unsubscribe(channel, events);
    }
}
struct Stream {
    flow: Flow,
    socket: u32,
    tx: window::Window,
    ack: u32,
    last: u32,
    closing: bool,
    fin: bool,
    dead: bool,

    mss: usize,
}
impl Drop for Stream {
    fn drop(&mut self) {
        net::tcp_close(self.socket);
    }
}
impl Stream {
    fn connect(flow: Flow, p: &[u8], now: u32, rx: &mut Frames) -> Option<Self> {
        let mut cfg = [0; 24];
        let ack = u32::from_be_bytes(p[4..8].try_into().ok()?).wrapping_add(1);
        let socket = if net::get_config(&mut cfg) == 0 && allowed(flow.ip, &cfg) {
            net::tcp_connect(&flow.ip, flow.dst, 1200)
        } else {
            u32::MAX
        };
        if socket == u32::MAX {
            rx.push_back(tcp(flow, 0, ack, 0x14, &[]));
            return None;
        }
        let mut s = Self {
            flow,
            socket,
            tx: window::Window::new(now.rotate_left(13) ^ ack),
            ack,
            last: now,
            closing: false,
            fin: false,
            dead: false,

            mss: 536,
        };
        let mut opts = &p[20..(p[12] >> 4) as usize * 4];
        while let Some(&v) = opts.first() {
            match v {
                0 => break,
                1 => {
                    opts = &opts[1..];
                    continue;
                }
                2 if opts.len() >= 4 && opts[1] == 4 => {
                    s.mss = (short(&opts[2..]) as usize).clamp(1, 1460);
                    break;
                }
                _ => {
                    if opts.len() < 2 || opts[1] < 2 || opts[1] as usize > opts.len() {
                        break;
                    }
                    opts = &opts[opts[1] as usize..]
                }
            }
        }
        s.send(0x12, &[], now, rx);
        Some(s)
    }
    fn send(&mut self, flags: u8, data: &[u8], now: u32, rx: &mut Frames) {
        let pkt = tcp(self.flow, self.tx.next, self.ack, flags, data);
        self.tx.push(flags, data, now);
        rx.push_back(pkt)
    }
    fn packet(&mut self, p: &[u8], now: u32, rx: &mut Frames) {
        let flags = p[13];
        if flags & 4 != 0 {
            self.dead = true;
            return;
        }
        if flags & 16 == 0 {
            return;
        }
        let peer_ack = u32::from_be_bytes(p[8..12].try_into().unwrap());
        if !self.tx.acknowledge(peer_ack, short(&p[14..]), now) {
            return;
        }
        self.last = now;
        if self.fin && self.tx.empty() {
            self.dead = true;
        }
        let payload = &p[(p[12] >> 4) as usize * 4..];
        if payload.is_empty() && flags & 1 == 0 {
            return;
        }
        if !self.closing && p[4..8] == self.ack.to_be_bytes() {
            let written = if payload.is_empty() {
                0
            } else {
                net::tcp_send(self.socket, payload) as usize
            };
            if written > payload.len() {
                self.dead = true;
                rx.push_back(tcp(self.flow, self.tx.next, self.ack, 0x14, &[]));
                return;
            }
            self.ack = self.ack.wrapping_add(written as u32);
            if written == payload.len() && flags & 1 != 0 {
                self.ack = self.ack.wrapping_add(1);
                self.closing = true;
            }
        }
        rx.push_back(tcp(self.flow, self.tx.next, self.ack, 0x10, &[]))
    }
    fn poll(&mut self, rx: &mut Frames, now: u32, buffer: &mut [u8]) {
        if self.dead {
            return;
        }
        if let Some(pkt) = self.tx.retry(self.flow, self.ack, now) {
            rx.push_back(pkt);
            return;
        }
        if self.fin {
            return;
        }
        if self.closing {
            if self.tx.empty() {
                self.fin = true;
                self.send(0x11, &[], now, rx);
            }
            return;
        }
        // Keep one stream from consuming the entire mailbox. Bound the
        // socket read before it removes data from the host receive queue.
        let budget = self
            .tx
            .budget(self.mss)
            .min((QUEUE - rx.len()).min(BURST) * self.mss)
            .min(buffer.len());
        if budget == 0 {
            return;
        }
        let n = net::tcp_recv_available(self.socket);
        if n == u32::MAX {
            self.dead = true;
            rx.push_back(tcp(self.flow, self.tx.next, self.ack, 0x14, &[]));
            return;
        }
        if n == u32::MAX - 1 {
            self.closing = true;
            return;
        }
        let cap = budget.min(n as usize);
        if cap == 0 {
            return;
        }
        let n = net::tcp_recv(self.socket, &mut buffer[..cap]) as usize;
        if n > cap {
            return;
        }
        for chunk in buffer[..n].chunks(self.mss) {
            self.send(0x18, chunk, now, rx);
        }
    }
}
