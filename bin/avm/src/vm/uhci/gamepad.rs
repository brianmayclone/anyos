//! Input-only USB HID joystick/gamepad. Only descriptor and report
//! copies cross the host boundary. USB control requests terminate here.
use alloc::{vec, vec::Vec};

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct Pad {
    #[cfg(not(target_os = "linux"))]
    handle: Option<alloc::sync::Arc<libavm::gamepad::Handle>>,
    pub addr: u8,
    configured: bool,
    interval: u8,
    descriptor: Vec<u8>,
    device: Vec<u8>,
    size: usize,
    reply: Vec<u8>,
    pending: Option<(u8, u8)>,
    input: Vec<u8>,
    dirty: bool,
    last_poll: u32,
}

impl Pad {
    fn new(id: &[u8], descriptor: &[u8], size: usize) -> Self {
        let mut device = vec![18, 1, 0x10, 1, 0, 0, 0, 64, 0, 0, 0, 0, 0, 1, 0, 0, 0, 1];
        device[8..12].copy_from_slice(id);
        Self {
            device,
            descriptor: descriptor.to_vec(),
            size,
            input: vec![0; size],
            ..Self::default()
        }
    }
    #[cfg(not(target_os = "linux"))]
    pub fn open(token: u32) -> Option<Self> {
        let mut data = [0u8; 520];
        let handle = libavm::gamepad::Handle::claim(token, &mut data)?;
        let len = u16::from_le_bytes([data[6], data[7]]) as usize;
        if !(1..=64).contains(&data[4]) {
            return None;
        }
        let mut pad = Self::new(&data[..4], data.get(8..8 + len)?, data[4] as usize);
        pad.handle = Some(alloc::sync::Arc::new(handle));
        Some(pad)
    }
    #[cfg(not(target_os = "linux"))]
    pub fn token(&self) -> u32 {
        self.handle.as_ref().map_or(0, |h| h.token())
    }
    pub fn reset(&mut self) {
        self.addr = 0;
        self.configured = false;
        self.interval = 0;
        self.reply.clear();
        self.pending = None;
        self.dirty = true;
    }
    #[cfg(not(target_os = "linux"))]
    pub fn poll(&mut self, now: u32) -> bool {
        if now.wrapping_sub(self.last_poll) < 8 {
            return true;
        }
        self.last_poll = now;
        let mut bytes = [0u8; 64];
        match self.handle.as_ref().and_then(|h| h.poll(&mut bytes)) {
            Some(0) => true,
            Some(n) if n == self.size => {
                self.input.copy_from_slice(&bytes[..n]);
                self.dirty = true;
                true
            }
            _ => false,
        }
    }
    fn setup(&mut self, b: &[u8]) -> Option<()> {
        self.pending = None;
        self.reply.clear();
        if b.len() != 8 {
            return None;
        }
        let value = u16::from_le_bytes([b[2], b[3]]);
        let index = u16::from_le_bytes([b[4], b[5]]);
        let n = u16::from_le_bytes([b[6], b[7]]) as usize;
        let [lo, hi] = (self.descriptor.len() as u16).to_le_bytes();
        let config = [
            9,
            2,
            34,
            0,
            1,
            1,
            0,
            0x80,
            25,
            9,
            4,
            0,
            0,
            1,
            3,
            0,
            0,
            0,
            9,
            0x21,
            0x11,
            1,
            0,
            1,
            0x22,
            lo,
            hi,
            7,
            5,
            0x81,
            3,
            self.size as u8,
            0,
            10,
        ];
        self.reply = match (b[0], b[1], value, index) {
            (0x80, 6, 0x100, 0) => self.device.clone(),
            (0x80, 6, 0x200, 0) => config.to_vec(),
            (0x81, 6, 0x2100, 0) => config[18..27].to_vec(),
            (0x81, 6, 0x2200, 0) => self.descriptor.clone(),
            (0x80..=0x82, 0, 0, 0 | 0x81) => vec![0, 0],
            (0x80, 8, 0, 0) => vec![self.configured as u8],
            (0x81, 10, 0, 0) => vec![0],
            (0xa1, 1, 0x100, 0) if self.configured => self.input.clone(),
            (0xa1, 2, 0, 0) => vec![self.interval],
            (0, 5, 0..=127, 0) | (0, 9, 0..=1, 0) if n == 0 => {
                self.pending = Some((b[1], b[2]));
                vec![]
            }
            (0x21, 10, _, 0) if n == 0 && b[2] == 0 => {
                self.pending = Some((10, b[3]));
                vec![]
            }
            (1, 11, 0, 0) | (2, 1, 0, 0x81) if n == 0 => vec![],
            _ => return None,
        };
        self.reply.truncate(n);
        Some(())
    }
    pub fn transact(&mut self, pid: u8, ep: u8, buf: &mut [u8]) -> Result<usize, bool> {
        match (pid, ep) {
            (0x2d, 0) => {
                self.setup(buf).ok_or(true)?;
                Ok(8)
            }
            (0xe1, 0) if buf.is_empty() => Ok(0),
            (0x69, 0) => {
                match self.pending.take() {
                    Some((5, v)) => self.addr = v,
                    Some((9, v)) => self.configured = v == 1,
                    Some((10, v)) => self.interval = v,
                    _ => {}
                }
                let n = buf.len().min(self.reply.len());
                buf[..n].copy_from_slice(&self.reply[..n]);
                self.reply.drain(..n);
                Ok(n)
            }
            (0x69, 1) if self.configured && buf.len() >= self.size => {
                if !self.dirty {
                    return Err(false);
                }
                buf[..self.size].copy_from_slice(&self.input);
                self.dirty = false;
                Ok(self.size)
            }
            _ => Err(true),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn guest_enumerates_and_polls_input_only_gamepad() {
        let desc = [
            5, 1, 9, 5, 0xa1, 1, 9, 0x30, 9, 0x31, 0x75, 8, 0x95, 2, 0x81, 2, 0xc0,
        ];
        let mut pad = Pad::new(&[1, 2, 3, 4], &desc, 2);
        let mut b = [0; 64];
        for (dir, kind, expected) in [(0x80, 1, 18), (0x80, 2, 34), (0x81, 0x22, desc.len())] {
            assert_eq!(
                pad.transact(0x2d, 0, &mut [dir, 6, 0, kind, 0, 0, 255, 0]),
                Ok(8)
            );
            assert_eq!(pad.transact(0x69, 0, &mut b), Ok(expected));
        }
        assert_eq!(&b[..desc.len()], desc);
        pad.transact(0x2d, 0, &mut [0, 9, 1, 0, 0, 0, 0, 0])
            .unwrap();
        pad.transact(0x69, 0, &mut []).unwrap();
        pad.input.copy_from_slice(&[21, 39]);
        pad.dirty = true;
        assert_eq!(pad.transact(0x69, 1, &mut b), Ok(2));
        assert_eq!(&b[..2], [21, 39]);
        assert_eq!(pad.transact(0x69, 1, &mut b), Err(false));
        assert_eq!(pad.transact(0xe1, 1, &mut b), Err(true));
        assert_eq!(
            pad.transact(0x2d, 0, &mut [0x21, 9, 0, 2, 0, 0, 1, 0]),
            Err(true)
        );
    }
}
