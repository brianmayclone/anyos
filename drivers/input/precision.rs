// SPDX-License-Identifier: MIT
//! Contact tracking for USB and HID-over-I2C precision touchpads.
//! Accept parallel finger collections and split reports with a contact count.
use super::Field;

/// As many contacts as Linux expects if a touchpad does not name a number
const MAX: usize = 10;

#[derive(Debug, Default, Clone, Copy)]
struct Finger {
    x: Field,
    y: Field,
    tip: Field,
    id: Field,
    confidence: Field,
}

#[derive(Debug, Default, Clone, Copy)]
struct Point {
    id: u32,
    x: i32,
    y: i32,
}

#[derive(Debug, Default, Clone, Copy)]
enum Motion {
    #[default]
    Idle,
    Move(Point),
    Scroll([u32; 2], i32, i32),
}

#[derive(Debug, Default, Clone, Copy)]
pub(super) struct Pad {
    fingers: [Finger; MAX],
    count: Field,
    slots: usize,
    motion: Motion,
    screen: (u32, u32),
    points: [Point; MAX],
    used: usize,
    remaining: usize,
    buttons: u8,
}

impl Pad {
    pub(super) fn field(&mut self, slot: usize, usage: u32, f: Field) -> Option<()> {
        let finger = self.fingers.get_mut(slot)?;
        match usage {
            0x10030 => finger.x = f,
            0x10031 => finger.y = f,
            0xd0042 => finger.tip = f,
            0xd0047 => finger.confidence = f,
            0xd0051 => finger.id = f,
            0xd0054 => self.count = f,
            _ => return Some(()),
        }
        if usage != 0xd0054 {
            self.slots = self.slots.max(slot + 1);
        }
        Some(())
    }

    pub(super) fn valid(&self) -> bool {
        self.slots != 0
            && self.fingers[..self.slots].iter().all(|f| {
                f.x.size != 0
                    && f.y.size != 0
                    && f.tip.size != 0
                    && (self.slots == 1 || f.id.size != 0)
            })
    }

    pub(super) fn reset(&mut self) {
        self.motion = Motion::Idle;
        self.remaining = 0;
        self.used = 0;
    }

    pub(super) fn decode(
        &mut self,
        data: &[u8],
        screen: (u32, u32),
        buttons: u8,
    ) -> Option<(i32, i32, i32, u8)> {
        // Coordinates and scroll remainders are in pixels. A mode switch
        // invalidates both the old origin and any partial hybrid frame.
        if self.screen != screen {
            self.reset();
            self.screen = screen;
        }
        let count = self.count.get(data) as usize;
        if count > MAX {
            self.reset();
            return Some((0, 0, 0, buttons));
        }
        // A new frame before the last continuation means a packet was
        // lost. Contact IDs can be reused after a lift in that gap.
        if count != 0 && self.remaining != 0 {
            self.reset();
        }
        if count != 0 || self.remaining == 0 {
            self.remaining = if self.count.size == 0 {
                self.slots
            } else {
                count
            };
            self.used = 0;
            self.buttons = buttons;
        }
        // In a hybrid report a non-zero count opens the frame. Subsequent
        // packets have count zero until all declared slots have arrived.
        let n = self.slots.min(self.remaining);
        for f in &self.fingers[..n] {
            if f.tip.get(data) == 0 || (f.confidence.size != 0 && f.confidence.get(data) == 0) {
                continue;
            }
            let point = Point {
                id: f.id.get(data),
                x: f.x.scale(data, screen.0),
                y: f.y.scale(data, screen.1),
            };
            // Some touchpads fill unused places with a copy. The first counts.
            if self.points[..self.used].iter().any(|p| p.id == point.id) {
                continue;
            }
            self.points[self.used] = point;
            self.used += 1;
        }
        self.remaining -= n;
        if self.remaining != 0 {
            return None;
        }
        let (mut dx, mut dy, mut wheel) = (0, 0, 0);
        let buttons = self.buttons;
        self.motion = match &self.points[..self.used] {
            [p] => {
                if let Motion::Move(old) = self.motion {
                    if old.id == p.id {
                        dx = p.x - old.x;
                        dy = p.y - old.y;
                    }
                }
                Motion::Move(*p)
            }
            [a, b] if buttons == 0 => {
                let ids = [a.id.min(b.id), a.id.max(b.id)];
                let y = a.y / 2 + b.y / 2;
                let mut carry = 0;
                if let Motion::Scroll(previous, old, remainder) = self.motion {
                    if ids == previous {
                        let step = (screen.1 / 32).clamp(8, 128) as i32;
                        let delta = (y - old).saturating_add(remainder);
                        wheel = (delta / step).clamp(-8, 8);
                        carry = delta % step;
                    }
                }
                Motion::Scroll(ids, y, carry)
            }
            _ => Motion::Idle,
        };
        Some((dx, dy, wheel, buttons))
    }
}

/// HID-over-I2C SET_REPORT, including the extended report ID form. Send
/// the command, data register and counted feature payload in a single write.
pub(crate) fn set_mode<'a>(
    cmd: u16,
    data: u16,
    (id, mode): (u8, &[u8]),
    buf: &'a mut [u8; 14],
) -> Option<&'a [u8]> {
    if cmd == 0 || data == 0 || cmd == data || id == 0 || !(1..=4).contains(&mode.len()) {
        return None;
    }
    buf[..2].copy_from_slice(&cmd.to_le_bytes());
    buf[2] = 0x30 | id.min(15);
    buf[3] = 3;
    let offset = if id >= 15 {
        buf[4] = id;
        5
    } else {
        4
    };
    buf[offset..offset + 2].copy_from_slice(&data.to_le_bytes());
    let end = offset + 5 + mode.len();
    buf[offset + 2..offset + 5].copy_from_slice(&[3 + mode.len() as u8, 0, id]);
    buf[offset + 5..end].copy_from_slice(mode);
    Some(&buf[..end])
}
