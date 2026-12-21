//! Full-speed USB network adapter. Control messages and Ethernet frames are
//! reassembled from UHCI transactions before delivery to the virtual gateway.
use alloc::{collections::VecDeque, vec, vec::Vec};
const MAC: [u8; 6] = [2, 0x41, 0x56, 0x4d, 0, 2];
const CONFIG: &[u8] = &[
    9, 2, 75, 0, 2, 1, 0, 0x80, 50, 8, 11, 0, 2, 0xe0, 1, 3, 0, 9, 4, 0, 0, 1, 0xe0, 1, 3, 0, 5,
    0x24, 0, 0x10, 1, 5, 0x24, 1, 0, 1, 4, 0x24, 2, 0, 5, 0x24, 6, 0, 1, 7, 5, 0x81, 3, 8, 0, 8, 9,
    4, 1, 0, 2, 10, 0, 0, 0, 7, 5, 2, 2, 64, 0, 0, 7, 5, 0x82, 2, 64, 0, 0,
];
const SUPPORTED: &[u32] = &[
    0x10101, 0x10102, 0x10103, 0x10104, 0x10105, 0x10106, 0x10107, 0x10108, 0x10109, 0x1010a,
    0x1010b, 0x1010c, 0x1010d, 0x1010e, 0x1010f, 0x10110, 0x10111, 0x10113, 0x10114, 0x10115,
    0x10116, 0x10202, 0x20101, 0x20102, 0x20103, 0x20104, 0x20105, 0x1010101, 0x1010102, 0x1010103,
    0x1010104, 0x1020101, 0x1020102, 0x1020103,
];
fn words(xs: &[u32]) -> Vec<u8> {
    xs.iter().flat_map(|x| x.to_le_bytes()).collect()
}
fn value(b: &[u8], i: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        b.get(i..i.checked_add(4)?)?.try_into().ok()?,
    ))
}
#[derive(Default, Clone, Debug, PartialEq, Eq)]
pub(in crate::vm) struct Adapter {
    pub addr: u8,
    #[cfg(not(target_os = "linux"))]
    port: Option<alloc::rc::Rc<libavm::lan::Port>>,
    configured: bool,
    pending: Option<(u8, u8)>,
    reply: Vec<u8>,
    command: Vec<u8>,
    expected: usize,
    completion: Vec<u8>,
    signal: bool,
    filter: u32,
    multicast: Vec<u8>,
    tx: Vec<u8>,
    rx: VecDeque<Vec<u8>>,
    sent: u32,
    received: u32,
    dropped: u32,
    outgoing: VecDeque<Vec<u8>>,
    last: u32,
}
impl Adapter {
    #[cfg(not(target_os = "linux"))]
    pub(super) fn open(mode: u8) -> Result<Self, crate::errors::VmError> {
        let mut adapter = Self::default();
        if mode != 1 {
            let lan = mode
                .checked_sub(1)
                .ok_or(crate::errors::VmError::InvalidArgument("invalid LAN"))?;
            adapter.port = Some(alloc::rc::Rc::new(libavm::lan::Port::open(lan).ok_or(
                crate::errors::VmError::BackendUnavailable("cannot connect to virtual LAN"),
            )?));
        }
        Ok(adapter)
    }
    pub(super) fn reset(&mut self) {
        *self = Self {
            #[cfg(not(target_os = "linux"))]
            port: self.port.take(),
            ..Default::default()
        }
    }
    fn mac(&self) -> [u8; 6] {
        #[cfg(not(target_os = "linux"))]
        if let Some(port) = &self.port {
            return port.mac();
        }
        MAC
    }

    #[cfg(not(target_os = "linux"))]
    pub fn exchange(&mut self, now: u32) {
        if now == self.last || !self.configured {
            return;
        }
        self.last = now;
        let mut frames = core::mem::take(&mut self.outgoing);
        if let Some(port) = self.port.clone() {
            while let Some(frame) = frames.pop_front() {
                if let Some(reply) = crate::vm::net::private(&frame, port.mac()) {
                    self.receive(&reply);
                } else {
                    port.send(&frame);
                }
            }
            self.outgoing = frames;
            let mut buf = [0u8; 1518];
            for _ in 0..(32 - self.rx.len()).min(8) {
                let n = port.receive(&mut buf);
                if n == 0 {
                    break;
                }
                self.receive(&buf[..n]);
            }
            return;
        }
        frames.retain(|f| {
            if let Some(reply) = crate::vm::net::local(f) {
                self.receive(&reply);
                false
            } else {
                true
            }
        });
        crate::vm::net::host::exchange(&mut frames, |frame| self.receive(&frame));
        self.outgoing = frames;
    }

    fn query(&self, oid: u32) -> Option<Vec<u8>> {
        let v = match oid {
            0x10101 => return Some(words(SUPPORTED)),
            0x10102
            | 0x10103
            | 0x10104
            | 0x10114
            | 0x10202
            | 0x20103
            | 0x20104
            | 0x1020101..=0x1020103 => 0,
            0x10105 => 1514,
            0x10106 => 1500,
            0x10107 => 120000,
            0x10108 | 0x10109 => 1514 * 32,
            0x1010a | 0x1010b | 0x10111 => 1514,
            0x1010c => 0xffffff,
            0x1010d => return Some(b"anyOS AVM USB Ethernet\0".to_vec()),
            0x1010e => self.filter,
            0x1010f => 1514,
            0x10110 => return Some(vec![0, 1]),
            0x10113 => 8,
            0x10115 => 1,
            0x10116 => 0x10000,
            0x20101 => self.sent,
            0x20102 => self.received,
            0x20105 => self.dropped,
            0x1010101 | 0x1010102 => return Some(self.mac().to_vec()),
            0x1010103 => return Some(self.multicast.clone()),
            0x1010104 => 32,
            _ => return None,
        };
        Some(words(&[v]))
    }
    fn rpc(&mut self, data: &[u8]) -> Option<Vec<u8>> {
        let ty = value(data, 0)?;
        let len = value(data, 4)? as usize;
        let data = data.get(..len)?;
        let id = value(data, 8)?;
        let cmplt = ty | 0x80000000;
        Some(match ty {
            2 if len >= 24 => {
                self.filter = 0;
                words(&[cmplt, 52, id, 0, 1, 0, 1, 0, 1, 1600, 0, 0, 0])
            }
            3 => {
                self.filter = 0;
                Vec::new()
            }
            4 if len >= 28 => {
                let Some(payload) = self.query(value(data, 12)?) else {
                    return Some(words(&[cmplt, 24, id, 0xc00000bb, 0, 0]));
                };
                let mut reply = words(&[
                    cmplt,
                    24 + payload.len() as u32,
                    id,
                    0,
                    payload.len() as u32,
                    16,
                ]);
                reply.extend(payload);
                reply
            }
            5 if len >= 28 => {
                let size = value(data, 16)? as usize;
                let start = 8 + value(data, 20)? as usize;
                let v = data.get(start..start + size)?;
                let status = match value(data, 12)? {
                    0x1010e if size == 4 => {
                        self.filter = value(v, 0)?;
                        0
                    }
                    0x1010103 if size <= 192 && size % 6 == 0 => {
                        self.multicast = v.to_vec();
                        0
                    }
                    _ => 0xc00000bb,
                };
                words(&[cmplt, 16, id, status])
            }
            6 => {
                self.filter = 0;
                words(&[cmplt, 16, 0, 1])
            }
            8 => words(&[cmplt, 16, id, 0]),
            _ => return None,
        })
    }
    fn setup(&mut self, b: &[u8]) -> Option<()> {
        if b.len() != 8 {
            return None;
        }
        let v = u16::from_le_bytes([b[2], b[3]]);
        let n = u16::from_le_bytes([b[6], b[7]]) as usize;
        self.command.clear();
        self.pending = None;
        self.expected = 0;
        self.reply = match (b[0], b[1], v) {
            (0x80, 6, 256) => vec![
                18, 1, 0, 2, 0xef, 2, 1, 64, 255, 254, 3, 0, 0, 1, 0, 0, 0, 1,
            ],
            (0x80, 6, 512) => CONFIG.to_vec(),
            (0x80, 6, 768) => vec![4, 3, 9, 4],
            (0x80, 6, 0x3ee) => vec![
                18, 3, b'M', 0, b'S', 0, b'F', 0, b'T', 0, b'1', 0, b'0', 0, b'0', 0, 0x20, 0,
            ],
            (0xc0, 0x20, 0) if b[4] == 4 => {
                let mut buf = vec![0; 40];
                buf[0] = 40;
                buf[5] = 1;
                buf[6] = 4;
                buf[8] = 1;
                buf[17] = 1;
                buf[18..23].copy_from_slice(b"RNDIS");
                buf[26..33].copy_from_slice(b"5162001");
                buf
            }
            (0x80..=0x82, 0, 0) => vec![0, 0],
            (0x80, 8, 0) => vec![self.configured as u8],
            (0x81, 10, 0) => vec![0],
            (0, 5, 0..=127) | (0, 9, 0..=1) if n == 0 => {
                self.pending = Some((b[1], b[2]));
                vec![]
            }
            (1, 11, 0) | (2, 1, 0) if n == 0 => vec![],
            (0x21, 0, 0) if (8..=4096).contains(&n) => {
                self.expected = n;
                vec![]
            }
            (0xa1, 1, 0) => {
                self.signal = false;
                core::mem::take(&mut self.completion)
            }
            _ => return None,
        };
        self.reply.truncate(n);
        Some(())
    }
    fn output(&mut self, b: &[u8]) -> Option<()> {
        if b.is_empty() || (b == [0] && self.tx.is_empty()) {
            return Some(());
        }
        if b.len() > 64 || self.tx.len() + b.len() > 1600 {
            self.tx.clear();
            return None;
        }
        self.tx.extend_from_slice(b);
        let msg = &self.tx;
        if msg.len() >= 8 && value(msg, 4)? as usize > msg.len() && b.len() == 64 {
            return Some(());
        }
        let msg = core::mem::take(&mut self.tx);
        if value(&msg, 0)? != 1 {
            return None;
        }
        let msg = msg.get(..value(&msg, 4)? as usize)?;
        let start = 8 + value(msg, 8)? as usize;
        let size = value(msg, 12)? as usize;
        if start < 44 || !(14..=1518).contains(&size) {
            return None;
        }
        let frame = msg.get(start..start + size)?;
        if self.outgoing.len() < 32 {
            self.sent = self.sent.wrapping_add(1);
            self.outgoing.push_back(frame.to_vec())
        } else {
            self.dropped = self.dropped.wrapping_add(1)
        }
        Some(())
    }
    pub fn receive(&mut self, frame: &[u8]) {
        if self.filter == 0 || !(14..=1518).contains(&frame.len()) {
            return;
        }
        if self.rx.len() >= 32 {
            self.dropped = self.dropped.wrapping_add(1);
            return;
        }
        let mut msg = words(&[1, 44 + frame.len() as u32, 36, frame.len() as u32]);
        msg.resize(44, 0);
        msg.extend_from_slice(frame);
        if msg.len() % 64 == 0 {
            msg.push(0)
        }
        self.rx.push_back(msg);
        self.received = self.received.wrapping_add(1)
    }
    pub fn transact(&mut self, pid: u8, ep: u8, buf: &mut [u8]) -> Result<usize, bool> {
        match (pid, ep) {
            (0x2d, 0) => {
                self.setup(buf).ok_or(true)?;
                Ok(8)
            }
            (0xe1, 0) if buf.is_empty() => Ok(0),
            (0xe1, 0) if self.command.len() + buf.len() <= self.expected => {
                self.command.extend_from_slice(buf);
                if self.command.len() == self.expected {
                    let cmd = core::mem::take(&mut self.command);
                    self.expected = 0;
                    self.completion = self.rpc(&cmd).ok_or(true)?;
                    self.signal = !self.completion.is_empty()
                }
                Ok(buf.len())
            }
            (0x69, 0) => {
                if let Some((kind, v)) = self.pending.take() {
                    if kind == 5 {
                        self.addr = v
                    } else {
                        self.configured = v == 1;
                        self.filter = 0
                    }
                }
                let n = buf.len().min(self.reply.len());
                buf[..n].copy_from_slice(&self.reply[..n]);
                self.reply.drain(..n);
                Ok(n)
            }
            (0x69, 1) if self.configured => {
                if !self.signal {
                    return Err(false);
                }
                self.signal = false;
                buf.get_mut(..8)
                    .ok_or(true)?
                    .copy_from_slice(&[1, 0, 0, 0, 0, 0, 0, 0]);
                Ok(8)
            }
            (0xe1, 2) if self.configured => {
                self.output(buf).ok_or(true)?;
                Ok(buf.len())
            }
            (0x69, 2) if self.configured => {
                let msg = self.rx.front_mut().ok_or(false)?;
                let n = buf.len().min(msg.len());
                buf[..n].copy_from_slice(&msg[..n]);
                msg.drain(..n);
                if msg.is_empty() {
                    self.rx.pop_front();
                }
                Ok(n)
            }
            _ => Err(true),
        }
    }
}

// Exercise against the actual anyOS USB host driver, including exact packet
// multiples and its end-of-message padding convention.
#[cfg(test)]
#[path = "../../../../../drivers/usb/cdc_ecm/rndis.rs"]
mod driver;
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn usb_driver_negotiates_and_exchanges_frames() {
        assert_eq!(CONFIG.len(), CONFIG[2] as usize);
        let mut dev = Adapter::default();
        dev.transact(0x2d, 0, &mut [0, 9, 1, 0, 0, 0, 0, 0])
            .unwrap();
        dev.transact(0x69, 0, &mut []).unwrap();
        let host = driver::Transport::negotiate(|bytes| {
            let mut setup = [0x21, 0, 0, 0, 0, 0, bytes.len() as u8, 0];
            dev.transact(0x2d, 0, &mut setup).ok()?;
            dev.transact(0xe1, 0, &mut bytes.to_vec()).ok()?;
            dev.transact(0x69, 0, &mut []).ok()?;
            let mut interrupt = [0; 8];
            assert_eq!(dev.transact(0x69, 1, &mut interrupt), Ok(8));
            assert_eq!(interrupt, [1, 0, 0, 0, 0, 0, 0, 0]);
            dev.transact(0x2d, 0, &mut [0xa1, 1, 0, 0, 0, 0, 0, 4])
                .ok()?;
            let mut response = vec![0; 64];
            let n = dev.transact(0x69, 0, &mut response).ok()?;
            response.truncate(n);
            Some(response)
        })
        .unwrap();
        assert_eq!(host.mac, MAC);
        let mut buf = [0; 1600];
        for size in [60, 84, 255, 1500, 1514] {
            let frame = vec![0x42; size];
            let n = host.encode(&frame, 64, &mut buf).unwrap();
            for chunk in buf[..n].chunks_mut(64) {
                dev.transact(0xe1, 2, chunk).unwrap();
            }
            assert_eq!(dev.outgoing.pop_front(), Some(frame.clone()));
            dev.receive(&frame);
            let mut n = 0;
            loop {
                let len = dev.transact(0x69, 2, &mut buf[n..n + 64]).unwrap();
                n += len;
                if len < 64 {
                    break;
                }
            }
            let mut received = None;
            driver::Transport::decode(&buf[..n], |data| received = Some(data.to_vec())).unwrap();
            assert_eq!(received, Some(frame));
        }
    }
}
