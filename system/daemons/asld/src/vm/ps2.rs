//! i8042 controller with translated set-1 keyboard and a three-byte
//! relative PS/2 mouse. The output queue carries its source on every byte.
use alloc::collections::VecDeque;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Controller {
    command_byte: u8,
    next: u8,
    queue: VecDeque<(u8, bool)>,
    delivered: bool,
    params: [u8; 2],
    mouse_stream: bool,
    buttons: u8,
    output: u8,
}
impl Controller {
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
            0xad => self.command_byte |= 0x10,
            0xae => self.command_byte &= !0x10,
            0xa7 => self.command_byte |= 0x20,
            0xa8 => self.command_byte &= !0x20,
            0xd0 => self.send(&[self.output | 3], false),
            _ => {}
        }
    }
    pub(super) fn data(&mut self, value: u8) {
        let command = core::mem::take(&mut self.next);
        let mouse = command == 0xd4;
        match command {
            0x60 => {
                self.command_byte = value;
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
        self.send(&[0xfa], mouse);
        if param != 0 {
            if param == 0xf0 && value == 0 {
                self.send(&[2], mouse);
            }
            return;
        }
        match value {
            0xff => {
                if mouse {
                    self.mouse_stream = false;
                    self.send(&[0xaa, 0], true);
                } else {
                    self.send(&[0xaa], false);
                }
            }
            0xf2 => {
                if mouse {
                    self.send(&[0], true);
                } else {
                    self.send(&[0xab, 0x83], false);
                }
            }
            0xed | 0xe8 | 0xf0 | 0xf3 => self.params[mouse as usize] = value,
            0xf4 if mouse => self.mouse_stream = true,
            0xf5 | 0xf6 if mouse => self.mouse_stream = false,
            0xe9 if mouse => self.send(&[self.buttons, 2, 100], true),
            _ => {}
        }
    }
    pub(super) fn key(&mut self, key: u8) {
        if self.command_byte & 0x10 == 0 {
            self.send(&[key], false);
        }
    }
    pub(super) fn mouse(&mut self, buttons: u8, x: i8, y: i8) {
        self.buttons = buttons & 7;
        if !self.mouse_stream || self.command_byte & 0x20 != 0 {
            return;
        }
        let y = -(y as i16);
        let flags = 8 | self.buttons | (((x < 0) as u8) << 4) | (((y < 0) as u8) << 5);
        self.send(&[flags, x as u8, y as u8], true);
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
