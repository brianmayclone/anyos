//! i8042 controller with raw set 2, translated set 1 and a PS/2 mouse
//! with optional IntelliMouse wheel negotiation. The output queue carries its source on every byte.
use alloc::collections::VecDeque;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Controller {
    command_byte: u8,
    next: u8,
    queue: VecDeque<(u8, bool)>,
    delivered: bool,
    params: [u8; 2],
    mouse_stream: bool,
    mouse_rates: [u8; 3],
    wheel: bool,
    mouse_remote: bool,
    keyboard_disabled: bool,
    set_one: bool,
    extended: bool,
    buttons: u8,
    output: u8,
}
impl Controller {
    fn set_mode(&mut self, value: u8) {
        if let Some((_, mouse)) = self.queue.front() {
            let bit = 1 << (*mouse as u8);
            // Re-enabling the port or its interrupt with unread output
            // reasserts the corresponding line. Preserve data on the other
            // channel if only the unrelated mode bit was changed.
            if (value & !self.command_byte & bit) != 0
                || (!value & self.command_byte & (bit << 4)) != 0
            {
                self.delivered = false;
            }
        }
        self.command_byte = value;
    }
    fn send(&mut self, data: &[u8], mouse: bool) {
        if self.queue.len() + data.len() <= 256 {
            self.queue.extend(data.iter().copied().map(|b| (b, mouse)));
        }
    }
    pub(super) fn status(&self) -> u8 {
        match self.queue.front() {
            None => 0x10 | (self.command_byte & 4),
            Some((_, mouse)) => 0x11 | (self.command_byte & 4) | ((*mouse as u8) << 5),
        }
    }
    pub(super) fn read(&mut self) -> u8 {
        self.delivered = false;
        self.queue.pop_front().map(|v| v.0).unwrap_or(0)
    }
    pub(super) fn pending(&self) -> Option<u8> {
        let mouse = self.queue.front()?.1;
        if self.delivered || self.command_byte & (1 << (mouse as u8)) == 0 {
            return None;
        }
        Some(if mouse { 12 } else { 1 })
    }
    pub(super) fn ack(&mut self) {
        self.delivered = true;
    }
    pub(super) fn command(&mut self, value: u8) {
        self.next = 0;
        match value {
            0x20 => self.send(&[self.command_byte], false),
            0x60 | 0xd1..=0xd4 => self.next = value,
            0xaa => {
                self.command_byte |= 4;
                self.send(&[0x55], false);
            }
            0xab | 0xa9 => self.send(&[0], false),
            0xad => self.set_mode(self.command_byte | 0x10),
            0xae => self.set_mode(self.command_byte & !0x10),
            0xa7 => self.set_mode(self.command_byte | 0x20),
            0xa8 => self.set_mode(self.command_byte & !0x20),
            0xd0 => self.send(&[self.output | 3], false),
            _ => {}
        }
    }
    pub(super) fn data(&mut self, value: u8) {
        let command = core::mem::take(&mut self.next);
        let mouse = command == 0xd4;
        match command {
            0x60 => {
                self.set_mode(value);
                return;
            }
            0xd1 => {
                self.output = value;
                return;
            }
            0xd2 | 0xd3 => {
                self.send(&[value], command == 0xd3);
                return;
            }
            _ => {}
        }
        let param = core::mem::take(&mut self.params[mouse as usize]);
        if param == 0 && !mouse && value == 0xee {
            // Keyboard Echo replaces the normal acknowledgement.
            self.send(&[0xee], false);
            return;
        }
        if !mouse && param == 0xf0 && value > 2 {
            self.send(&[0xfe], false);
            return;
        }
        self.send(&[0xfa], mouse);
        if param != 0 {
            if mouse && param == 0xf3 {
                self.mouse_rates.rotate_left(1);
                self.mouse_rates[2] = value;
                if self.mouse_rates == [200, 100, 80] {
                    self.wheel = true;
                }
            } else if !mouse && param == 0xf0 {
                if value == 0 {
                    let report = match (self.command_byte & 0x40 != 0, self.set_one) {
                        (false, false) => 2,
                        (false, true) => 1,
                        (true, false) => 0x41,
                        (true, true) => 0x43,
                    };
                    self.send(&[report], false);
                } else {
                    self.set_one = value == 1;
                }
            }
            return;
        }
        match (mouse, value) {
            (false, 0xff | 0xf5 | 0xf6) => {
                self.keyboard_disabled = value == 0xf5;
                self.set_one = false;
                self.extended = false;
                if value == 0xff {
                    self.send(&[0xaa], false);
                }
            }
            (false, 0xf2) => self.send(
                &[
                    0xab,
                    if self.command_byte & 0x40 != 0 {
                        0x41
                    } else {
                        0x83
                    },
                ],
                false,
            ),
            (false, 0xf4) => self.keyboard_disabled = false,
            (true, 0xff | 0xf6) => {
                self.mouse_rates = [0, 0, 100];
                self.mouse_remote = false;
                self.mouse_stream = false;
                if value == 0xff {
                    self.wheel = false;
                    self.send(&[0xaa, 0], true);
                }
            }
            (true, 0xf2) => self.send(&[if self.wheel { 3 } else { 0 }], true),
            (false, 0xed | 0xf0) | (true, 0xe8) | (_, 0xf3) => self.params[mouse as usize] = value,
            (true, 0xf4) => self.mouse_stream = true,
            (true, 0xf5) => self.mouse_stream = false,
            (true, 0xf0) => self.mouse_remote = true,
            (true, 0xea) => self.mouse_remote = false,
            (true, 0xeb) => self.motion(0, 0, 0),
            (true, 0xe9) => self.send(
                &[
                    self.buttons
                        | ((self.mouse_stream as u8) << 5)
                        | ((self.mouse_remote as u8) << 6),
                    2,
                    if self.mouse_rates[2] == 0 {
                        100
                    } else {
                        self.mouse_rates[2]
                    },
                ],
                true,
            ),
            _ => {}
        }
    }

    pub(super) fn key(&mut self, key: u8) {
        if self.command_byte & 0x10 != 0 || self.keyboard_disabled {
            self.extended = false;
            return;
        }
        if key == 0xe0 {
            self.extended = true;
            return;
        }
        // The UI uses set-1 positions. Firmware typically enables
        // translation. A direct-boot kernel can leave it off and expect
        // the PS/2 keyboard's native set-2 make and break sequence.
        let mut bytes = [0u8; 3];
        let mut pos = 0;
        if core::mem::take(&mut self.extended) {
            bytes[pos] = 0xe0;
            pos += 1;
        }
        if self.set_one || self.command_byte & 0x40 != 0 {
            bytes[pos] = key;
        } else {
            let code = SET_TWO[(key & 0x7f) as usize];
            if code == 0 {
                return;
            }
            if key & 0x80 != 0 {
                bytes[pos] = 0xf0;
                pos += 1;
            }
            bytes[pos] = code;
        }
        self.send(&bytes[..=pos], false);
    }
    pub(super) fn mouse(&mut self, buttons: u8, x: i8, y: i8) {
        self.buttons = buttons & 7;
        if !self.mouse_stream || self.mouse_remote || self.command_byte & 0x20 != 0 {
            return;
        }
        // The FE input packet stores a signed wheel nibble above the
        // three button bits. Do not send a fourth byte to legacy drivers.
        let wheel = (buttons as i8) >> 4;
        if wheel != 0 && !self.wheel && x == 0 && y == 0 {
            return;
        }
        self.motion(x, y, wheel);
    }

    fn motion(&mut self, x: i8, y: i8, wheel: i8) {
        let y = -(y as i16);
        let flags = 8 | self.buttons | (((x < 0) as u8) << 4) | (((y < 0) as u8) << 5);
        let packet = [flags, x as u8, y as u8, wheel as u8];
        self.send(&packet[..3 + usize::from(self.wheel)], true);
    }
}

// Set-1 position to set-2 code. E0 prefixes are preserved separately.
#[rustfmt::skip]
const SET_TWO:[u8;128]=[
    0x00,0x76,0x16,0x1e,0x26,0x25,0x2e,0x36,0x3d,0x3e,0x46,0x45,0x4e,0x55,0x66,0x0d,
    0x15,0x1d,0x24,0x2d,0x2c,0x35,0x3c,0x43,0x44,0x4d,0x54,0x5b,0x5a,0x14,0x1c,0x1b,
    0x23,0x2b,0x34,0x33,0x3b,0x42,0x4b,0x4c,0x52,0x0e,0x12,0x5d,0x1a,0x22,0x21,0x2a,
    0x32,0x31,0x3a,0x41,0x49,0x4a,0x59,0x7c,0x11,0x29,0x58,0x05,0x06,0x04,0x0c,0x03,
    0x0b,0x83,0x0a,0x01,0x09,0x77,0x7e,0x6c,0x75,0x7d,0x7b,0x6b,0x73,0x74,0x79,0x69,
    0x72,0x7a,0x70,0x71,0,0,0x61,0x78,0x07,0,0,0x1f,0x27,0x2f,0,0,
    0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,
    0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,
];

#[test]
fn enable_reasserts_pending_ack_without_duplicating_it() {
    let mut c = Controller::default();
    c.command(0x60);
    c.data(0x43);
    c.data(0xf4);
    assert_eq!(c.pending(), Some(1));
    c.ack();
    c.command(0x60);
    c.data(0x42);
    assert_eq!(c.pending(), None);
    c.command(0x60);
    c.data(0x43);
    assert_eq!(c.pending(), Some(1));
    assert_eq!(c.read(), 0xfa);
    assert_eq!(c.pending(), None);
    c.data(0xee);
    assert_eq!(c.read(), 0xee);
    assert_eq!(c.status() & 1, 0);
}

#[test]
fn keyboard_modes_and_aux_parameters_are_independent() {
    let mut c = Controller::default();
    c.data(0xf0);
    c.command(0xd4);
    c.data(0xf0);
    c.data(0);
    for expected in [0xfa, 0xfa, 0xfa, 2] {
        assert_eq!(c.read(), expected);
    }
    c.command(0xd4);
    c.data(0xf2);
    assert_eq!(c.read(), 0xfa);
    assert_eq!(c.status() & 0x21, 0x21);
    assert_eq!(c.read(), 0);
    for key in [0x1e, 0x9e, 0xe0, 0xd3] {
        c.key(key);
    }
    for expected in [0x1c, 0xf0, 0x1c, 0xe0, 0xf0, 0x71] {
        assert_eq!(c.read(), expected);
    }
    c.command(0x60);
    c.data(0x41);
    c.data(0xf5);
    c.key(0x1e);
    assert_eq!(c.read(), 0xfa);
    assert_eq!(c.pending(), None);
    c.data(0xf4);
    c.key(0x1e);
    c.key(0x9e);
    for expected in [0xfa, 0x1e, 0x9e] {
        assert_eq!(c.read(), expected);
    }
}
#[test]
fn reset_keyboard_and_mouse() {
    let mut c = Controller::default();
    c.command(0xaa);
    assert_eq!(c.read(), 0x55);
    c.command(0x60);
    c.data(0x43);
    c.data(0xff);
    c.command(0xd4);
    c.data(0xf4);
    c.mouse(1, -2, 3);
    for (irq, b) in [
        (1, 0xfa),
        (1, 0xaa),
        (12, 0xfa),
        (12, 0x39),
        (12, 254),
        (12, 253),
    ] {
        assert_eq!(c.pending(), Some(irq));
        c.ack();
        assert_eq!(c.pending(), None);
        assert_eq!(c.read(), b);
    }
    assert_eq!(c.pending(), None);
}

#[test]
fn wheel_protocol_requires_sample_rate_handshake_and_resets() {
    fn aux(c: &mut Controller, byte: u8) {
        c.command(0xd4);
        c.data(byte);
        assert_eq!(c.read(), 0xfa);
    }
    let mut c = Controller::default();
    aux(&mut c, 0xf4);
    c.mouse(0xf0, 0, 0);
    assert_eq!(c.status() & 1, 0);
    for rate in [200, 100, 80] {
        aux(&mut c, 0xf3);
        aux(&mut c, rate);
    }
    aux(&mut c, 0xf2);
    assert_eq!(c.read(), 3);
    c.mouse(0xf2, 0, 0);
    c.mouse(4, 1, -2);
    c.mouse(0x10, 0, 0);
    for b in [10, 0, 0, 255, 12, 1, 2, 0, 8, 0, 0, 1] {
        assert_eq!(c.status() & 0x21, 0x21);
        assert_eq!(c.read(), b);
    }
    aux(&mut c, 0xff);
    assert_eq!(c.read(), 0xaa);
    assert_eq!(c.read(), 0);
    aux(&mut c, 0xf2);
    assert_eq!(c.read(), 0);
}
