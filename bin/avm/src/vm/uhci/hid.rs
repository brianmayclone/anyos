//! Low-speed HID endpoints. Keep transitions until the driver polls them,
//! including presses whose matching releases arrive in the same host update.
use alloc::{collections::VecDeque, vec::Vec};

const KEYBOARD: &[u8] = &[
    5, 1, 9, 6, 0xa1, 1, 5, 7, 0x19, 0xe0, 0x29, 0xe7, 0x15, 0, 0x25, 1, 0x75, 1, 0x95, 8, 0x81, 2,
    0x95, 1, 0x75, 8, 0x81, 1, 5, 8, 0x19, 1, 0x29, 5, 0x95, 5, 0x75, 1, 0x91, 2, 0x95, 1, 0x75, 3,
    0x91, 1, 5, 7, 0x19, 0, 0x29, 0x65, 0x15, 0, 0x25, 0x65, 0x75, 8, 0x95, 6, 0x81, 0, 0xc0,
];
const POINTER: &[u8] = &[
    5, 1, 9, 2, 0xa1, 1, 9, 1, 0xa1, 0, 5, 9, 0x19, 1, 0x29, 3, 0x15, 0, 0x25, 1, 0x75, 1, 0x95, 3,
    0x81, 2, 0x95, 1, 0x75, 5, 0x81, 1, 5, 1, 9, 0x30, 9, 0x31, 0x15, 0, 0x26, 0xff, 0x7f, 0x75,
    16, 0x95, 2, 0x81, 2, 9, 0x38, 0x15, 0x81, 0x25, 0x7f, 0x75, 8, 0x95, 1, 0x81, 6, 0xc0, 0xc0,
];

// Set-1 positions. Bit 7 is used internally for E0-prefixed keys.
fn usage(sc: u8) -> u8 {
    const MAP: &[u8] = &[
        0, 41, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 45, 46, 42, 43, 20, 26, 8, 21, 23, 28, 24,
        12, 18, 19, 47, 48, 40, 224, 4, 22, 7, 9, 10, 11, 13, 14, 15, 51, 52, 53, 225, 49, 29, 27,
        6, 25, 5, 17, 16, 54, 55, 56, 229, 85, 226, 44, 57, 58, 59, 60, 61, 62, 63, 64, 65, 66, 67,
        83, 71, 95, 96, 97, 86, 92, 93, 94, 87, 89, 90, 91, 98, 99, 0, 0, 100, 68, 69,
    ];
    match sc {
        0x9c => 88,
        0x9d => 228,
        0xb5 => 84,
        0xb7 => 70,
        0xb8 => 230,
        0xc7 => 74,
        0xc8 => 82,
        0xc9 => 75,
        0xcb => 80,
        0xcd => 79,
        0xcf => 77,
        0xd0 => 81,
        0xd1 => 78,
        0xd2 => 73,
        0xd3 => 76,
        0xdb => 227,
        0xdc => 231,
        0xdd => 101,
        _ => MAP.get(sc as usize).copied().unwrap_or(0),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Device {
    pub addr: u8,
    pub configured: bool,
    keyboard: bool,
    protocol: u8,
    idle: u8,
    leds: u8,
    pending: Option<(u8, u8)>,
    response: Vec<u8>,
    offset: usize,
    held: Vec<u8>,
    report: [u8; 8],
    queue: VecDeque<[u8; 8]>,
}

impl Device {
    pub fn new(keyboard: bool) -> Self {
        Self {
            addr: 0,
            configured: false,
            keyboard,
            protocol: 1,
            idle: 0,
            leds: 0,
            pending: None,
            response: Vec::new(),
            offset: 0,
            held: Vec::new(),
            report: [0; 8],
            queue: VecDeque::new(),
        }
    }
    /// The firmware uses the keyboard in its boot protocol. Programs that it
    /// starts may read the PS/2 keyboard directly, so that one stays in use
    /// until a driver takes over.
    pub fn in_use(&self) -> bool {
        self.configured && self.protocol == 1
    }
    fn enqueue(&mut self, data: [u8; 8]) {
        if self.queue.len() >= 64 {
            self.queue.pop_front();
        }
        self.queue.push_back(data);
    }
    pub fn key(&mut self, sc: u8, down: bool) {
        let k = usage(sc);
        if k == 0 {
            return;
        }
        if k >= 224 {
            let mask = 1 << (k - 224);
            if down {
                self.report[0] |= mask;
            } else {
                self.report[0] &= !mask;
            }
        } else {
            if down {
                if self.held.contains(&k) {
                    return;
                }
                self.held.push(k);
            } else {
                self.held.retain(|v| *v != k);
            }
            self.report[2..].fill(0);
            if self.held.len() > 6 {
                self.report[2..].fill(1);
            } else {
                self.report[2..2 + self.held.len()].copy_from_slice(&self.held);
            }
        }
        self.enqueue(self.report);
    }
    pub fn mouse(&mut self, buttons: u8, x: u16, y: u16, wheel: i8) {
        let [xl, xh] = x.min(32767).to_le_bytes();
        let [yl, yh] = y.min(32767).to_le_bytes();
        let data = [buttons & 7, xl, xh, yl, yh, wheel as u8, 0, 0];
        if self.report == data {
            return;
        }
        if let Some(last) = self
            .queue
            .back_mut()
            .filter(|v| v[0] == data[0] && v[5] == 0 && wheel == 0)
        {
            *last = data;
        } else {
            self.enqueue(data);
        }
        self.report = data;
        self.report[5] = 0;
    }

    fn setup(&mut self, b: &[u8]) -> Option<()> {
        if b.len() != 8 {
            return None;
        }
        self.response.clear();
        self.offset = 0;
        self.pending = None;
        let key = self.keyboard as u8;
        let desc = if self.keyboard { KEYBOARD } else { POINTER };
        let cfg = [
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
            key,
            key,
            0,
            9,
            0x21,
            0x11,
            1,
            0,
            1,
            0x22,
            desc.len() as u8,
            0,
            7,
            5,
            0x81,
            3,
            8,
            0,
            10,
        ];
        let v = u16::from_le_bytes([b[2], b[3]]);
        let n = u16::from_le_bytes([b[6], b[7]]) as usize;
        let data: &[u8] = match (b[0], b[1], v) {
            (0x80, 6, 0x100) => &[
                18,
                1,
                0x10,
                1,
                0,
                0,
                0,
                8,
                0xff,
                0xfe,
                1 + key,
                0,
                0,
                1,
                0,
                0,
                0,
                1,
            ],
            (0x80, 6, 0x200) => &cfg,
            (0x80, 6, 0x300) => &[4, 3, 9, 4],
            (0x81, 6, 0x2100) => &cfg[18..27],
            (0x81, 6, 0x2200) => desc,
            (0x80..=0x82, 0, 0) => &[0, 0],
            (0x80, 8, 0) => &[self.configured as u8],
            (0x81, 10, 0) => &[0],
            (0xa1, 1, 0x100) => &self.report[..if self.keyboard { 8 } else { 6 }],
            (0xa1, 1, 0x200) if self.keyboard => &[self.leds],
            (0xa1, 2, 0) => &[self.idle],
            (0xa1, 3, 0) => &[self.protocol],
            (0, 5, 0..=127) | (0, 9, 0..=1) if n == 0 => {
                self.pending = Some((b[1], b[2]));
                &[]
            }
            (1, 11, 0) | (2, 1, 0) if n == 0 => &[],
            (0x21, 9, 0x200) if self.keyboard && n == 1 => {
                self.pending = Some((0x89, 0));
                &[]
            }
            (0x21, 10, _) if n == 0 => {
                self.idle = b[3];
                &[]
            }
            (0x21, 11, 0..=1) if n == 0 && self.keyboard => {
                self.protocol = b[2];
                &[]
            }
            _ => return None,
        };
        self.response.extend_from_slice(&data[..data.len().min(n)]);
        Some(())
    }

    pub fn transact(&mut self, pid: u8, ep: u8, buf: &mut [u8]) -> Result<usize, bool> {
        // Err(false) is a temporary NAK, Err(true) is STALL.
        match (pid, ep) {
            (0x2d, 0) => {
                self.setup(buf).ok_or(true)?;
                Ok(8)
            }
            (0xe1, 0) if buf.is_empty() => Ok(0),
            (0xe1, 0) if self.pending == Some((0x89, 0)) && buf.len() == 1 => {
                self.leds = buf[0];
                Ok(1)
            }
            (0x69, 0) => {
                if let Some((kind, value)) = self.pending.take() {
                    match kind {
                        5 => self.addr = value,
                        9 => {
                            self.configured = value == 1;
                            self.queue.clear();
                            self.held.clear();
                            self.report = [0; 8];
                        }
                        _ => {}
                    }
                    return Ok(0);
                }
                let n = buf.len().min(self.response.len() - self.offset);
                buf[..n].copy_from_slice(&self.response[self.offset..self.offset + n]);
                self.offset += n;
                Ok(n)
            }
            (0x69, 1) if self.configured => {
                let data = self.queue.pop_front().ok_or(false)?;
                let n = buf.len().min(if self.keyboard { 8 } else { 6 });
                buf[..n].copy_from_slice(&data[..n]);
                Ok(n)
            }
            _ => Err(true),
        }
    }
}
