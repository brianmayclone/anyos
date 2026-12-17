//! Map RDP scan set 1, UTF-16 and absolute pointer events to the native
//! compositor messages. Keep modifier and button state per connection.
use super::{check, ipc, Input};
use anyos_std::kbd;

#[path = "layout.rs"]
mod layout;

const KEY: u32 = 0x1022;
const POINTER: u32 = 0x1023;
const MODIFIERS: [(u16, bool); 6] = [
    (0x2a, false),
    (0x36, false), // shift
    (0x1d, false),
    (0x1d, true), // control
    (0x38, false),
    (0x38, true), // alt, altgr
];

#[derive(Default)]
pub(super) struct Devices {
    token: u32,
    channel: u32,
    held: [bool; 6],
    caps: bool,
    caps_down: bool,
    surrogate: [Option<u16>; 2],
    position: (u16, u16),
    buttons: u32,
    wheel: i16,
}

impl Devices {
    pub fn new(token: u32, channel: u32) -> Self {
        Self {
            token,
            channel,
            ..Default::default()
        }
    }

    fn emit(&self, event: [u32; 5]) {
        if check(self.token).is_ok() {
            ipc::evt_chan_emit(self.channel, &event);
        }
    }

    pub fn apply(&mut self, event: Input, width: u16, height: u16) {
        match event {
            Input::Key {
                scancode,
                extended,
                down,
            } => {
                self.surrogate = [None; 2];
                self.key(scancode, extended, down);
            }
            Input::Unicode { unit, down } => self.unicode(unit, down),
            Input::Mouse { x, y, flags } => {
                self.mouse(x.min(width - 1), y.min(height - 1), flags);
            }
            Input::Refresh => {}
        }
    }

    fn modifiers(&self) -> u32 {
        let [ls, rs, lc, rc, alt, altgr] = self.held;
        // Some clients synthesize Left Ctrl along with Right Alt.
        u32::from(ls || rs)
            | (u32::from((lc && !altgr) || rc) << 1)
            | (u32::from(alt) << 2)
            | (u32::from(self.caps) << 3)
            | (u32::from(altgr) << 4)
    }

    fn key(&mut self, scan: u16, extended: bool, down: bool) {
        if !(1..128).contains(&scan) {
            return;
        }
        if let Some(i) = MODIFIERS.iter().position(|m| *m == (scan, extended)) {
            self.held[i] = down;
        }
        if scan == 0x3a && !extended {
            if down && !self.caps_down {
                self.caps = !self.caps;
            }
            self.caps_down = down;
        }
        let mods = self.modifiers();
        // Match SYS_INPUT_POLL: navigation keeps its raw scan code while
        // Super and media keys have virtual codes to avoid letter aliases.
        let code = match (scan, extended) {
            (0x5b | 0x5c | 0x30 | 0x2e | 0x20, true) => scan as u32 | 0x100,
            _ => scan as u32,
        };
        let ch = match scan {
            0x1c => '\r',
            0x0e => '\x08',
            0x0f => '\t',
            0x01 => '\x1b',
            0x39 => ' ',
            0x53 => '\x7f',
            0x35 if extended => '/',
            _ if extended => '\0',
            _ => layout::translate(kbd::get_layout(), scan as usize, mods),
        };
        self.emit([KEY, code, ch as u32, down as u32, mods]);
    }

    fn unicode(&mut self, unit: u16, down: bool) {
        // Clients may interleave up/down pairs for each surrogate.
        let pending = &mut self.surrogate[down as usize];
        let high = pending.take();
        let scalar = match unit {
            0xd800..=0xdbff => {
                *pending = Some(unit);
                return;
            }
            0xdc00..=0xdfff => {
                let Some(high) = high else {
                    return;
                };
                0x10000 + ((high as u32 - 0xd800) << 10) + unit as u32 - 0xdc00
            }
            0 => return,
            _ => unit as u32,
        };
        let scan = match scalar {
            8 => 0x0e,
            9 => 0x0f,
            13 => 0x1c,
            27 => 1,
            32 => 0x39,
            _ => 0,
        };
        self.emit([KEY, scan, scalar, down as u32, self.modifiers()]);
    }

    fn pointer(&self, buttons: u32) {
        let (x, y) = self.position;
        self.emit([POINTER, x as u32, y as u32, buttons, 0]);
    }

    fn mouse(&mut self, x: u16, y: u16, flags: u16) {
        if flags & 0x0400 != 0 {
            return;
        } // no native horizontal wheel
        if flags & 0x0200 != 0 {
            // The low nine bits are signed and wheel packets have no
            // position. Accumulate high-resolution motion to full notches.
            self.wheel += ((flags << 7) as i16) >> 7;
            while self.wheel.abs() >= 120 {
                let direction = self.wheel.signum();
                self.wheel -= 120 * direction;
                self.pointer(self.buttons | if direction > 0 { 8 } else { 16 });
                self.pointer(self.buttons);
            }
            return;
        }
        if flags & 0x7800 == 0 {
            return;
        }
        self.position = (x, y);
        // dispatch_injected_buttons passes the low three bits straight
        // through to anyUI: left=1, right=2, middle=4.
        let mask = ((flags >> 12) & 7) as u32;
        if flags & 0x8000 != 0 {
            self.buttons |= mask;
        } else {
            self.buttons &= !mask;
        }
        self.pointer(self.buttons);
    }
}

impl Drop for Devices {
    fn drop(&mut self) {
        // A disconnect during a drag must not leave the desktop dragging.
        // emit() rechecks the generation even on this cleanup path.
        if self.buttons != 0 {
            self.pointer(0);
        }
        for (i, (code, extended)) in MODIFIERS.iter().copied().enumerate() {
            if self.held[i] {
                self.key(code, extended, false);
            }
        }
    }
}
