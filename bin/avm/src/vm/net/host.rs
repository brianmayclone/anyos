//! One socket worker per AVM process. The vCPU only exchanges owned packets
//! and never waits on the worker, even during TCP connection setup.
use super::*;
use alloc::collections::VecDeque;
use anyos_std::{net, process, sys};
use core::{
    cell::UnsafeCell,
    sync::atomic::{AtomicBool, Ordering},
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
static ON: AtomicBool = AtomicBool::new(false);
pub struct Worker(process::Thread);
impl Worker {
    pub fn start() -> Option<Self> {
        if ON.swap(true, Ordering::AcqRel) {
            return None;
        }
        match process::Thread::spawn(run, "avm-network") {
            Ok(t) => Some(Self(t)),
            Err(_) => {
                ON.store(false, Ordering::Release);
                None
            }
        }
    }
    pub fn stop(self) {
        ON.store(false, Ordering::Release);
        self.0.join();
        BOX.visit(|tx, rx| {
            tx.clear();
            rx.clear()
        });
    }
}
pub(in crate::vm) fn exchange(send: &mut Frames, mut receive: impl FnMut(Vec<u8>)) {
    if !ON.load(Ordering::Acquire) {
        send.clear();
        return;
    }
    BOX.visit(|tx, rx| {
        while tx.len() < 32 {
            let Some(frame) = send.pop_front() else { break };
            tx.push_back(frame);
        }
        while let Some(frame) = rx.pop_front() {
            receive(frame)
        }
    })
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
    while ON.load(Ordering::Acquire) {
        BOX.visit(|send, recv| {
            if tx.is_empty() {
                core::mem::swap(&mut tx, send)
            }
            while recv.len() < 32 {
                if let Some(b) = rx.pop_front() {
                    recv.push_back(b)
                } else {
                    break;
                }
            }
        });
        let now = sys::uptime_ms();
        ports.retain(|p| now.wrapping_sub(p.last) < 30000);
        streams.retain(|p| now.wrapping_sub(p.last) < 120000 && !p.dead);
        while rx.len() < 30 && ON.load(Ordering::Relaxed) {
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
            if rx.len() >= 32 {
                break;
            }
            port.poll(&mut rx)
        }
        for s in &mut streams {
            if rx.len() >= 32 {
                break;
            }
            s.poll(&mut rx, now)
        }
        process::sleep(if streams.is_empty() && ports.is_empty() {
            12
        } else {
            2
        })
    }
}
struct Stream {
    flow: Flow,
    socket: u32,
    seq: u32,
    ack: u32,
    last: u32,
    deadline: u32,
    pending: Option<Vec<u8>>,
    fin: bool,
    dead: bool,
    window: u16,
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
            seq: now.rotate_left(13) ^ ack,
            ack,
            last: now,
            deadline: now,
            pending: None,
            fin: false,
            dead: false,
            window: short(&p[14..]),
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
        let pkt = tcp(self.flow, self.seq, self.ack, flags, data);
        self.seq = self
            .seq
            .wrapping_add(data.len() as u32 + u32::from(flags & 3 != 0));
        self.pending = Some(pkt.clone());
        self.deadline = now;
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
        self.last = now;
        self.window = short(&p[14..]);
        if p[8..12] == self.seq.to_be_bytes() {
            self.pending = None;
            if self.fin {
                self.dead = true;
            }
        }
        let payload = &p[(p[12] >> 4) as usize * 4..];
        if payload.is_empty() && flags & 1 == 0 {
            return;
        }
        if p[4..8] == self.ack.to_be_bytes() {
            let written = if payload.is_empty() {
                0
            } else {
                net::tcp_send(self.socket, payload) as usize
            };
            if written > payload.len() {
                self.dead = true;
                rx.push_back(tcp(self.flow, self.seq, self.ack, 0x14, &[]));
                return;
            }
            self.ack = self.ack.wrapping_add(written as u32);
            if written == payload.len() && flags & 1 != 0 {
                self.ack = self.ack.wrapping_add(1);
                self.fin = true;
                if self.pending.is_none() {
                    self.send(0x11, &[], now, rx);
                    return;
                }
            }
        }
        rx.push_back(tcp(self.flow, self.seq, self.ack, 0x10, &[]))
    }
    fn poll(&mut self, rx: &mut Frames, now: u32) {
        if self.dead {
            return;
        }
        if let Some(pkt) = &self.pending {
            if now.wrapping_sub(self.deadline) >= 500 {
                rx.push_back(pkt.clone());
                self.deadline = now
            }
            return;
        }
        let n = net::tcp_recv_available(self.socket);
        if n >= u32::MAX - 1 {
            self.fin = true;
            self.send(0x11, &[], now, rx);
            return;
        }
        if n == 0 || self.window == 0 {
            return;
        }
        let mut data = [0u8; 1460];
        let n = net::tcp_recv(
            self.socket,
            &mut data[..(n as usize).min(self.mss).min(self.window as usize)],
        ) as usize;
        if (1..=1460).contains(&n) {
            self.send(0x18, &data[..n], now, rx)
        }
    }
}
