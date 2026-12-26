//! Video is in guest pixels. Layout and mouse callbacks are in logical
//! desktop coordinates. anyUI applies the desktop scale exactly once.
pub const MAX_WIDTH: u32 = 1920;
pub const MAX_HEIGHT: u32 = 1080;
/// Largest area of the desktop that shows a guest, in logical pixels.
const MAX_AREA: (u32, u32) = (7680, 4320);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Viewport {
    pub area: (u32, u32),
    pub guest_width: u32,
    pub guest_height: u32,
    pub width: u32,
    pub height: u32,
}

impl Viewport {
    pub fn fit(w: u32, h: u32, area: (u32, u32)) -> Option<Self> {
        if !(1..=MAX_WIDTH).contains(&w) || !(1..=MAX_HEIGHT).contains(&h) {
            return None;
        }
        let (aw, ah) = area;
        if !(1..=MAX_AREA.0).contains(&aw) || !(1..=MAX_AREA.1).contains(&ah) {
            return None;
        }
        let width = aw.min((w * ah + h / 2) / h).max(1);
        let height = ah.min((h * aw + w / 2) / w).max(1);
        Some(Self {
            area,
            guest_width: w,
            guest_height: h,
            width,
            height,
        })
    }

    /// Absolute HID coordinates, followed by the ordinary button/motion packet.
    pub fn absolute(self, (x, y): (i32, i32)) -> [u8; 5] {
        let encode = |v: i32, span: u32| {
            ((v.max(0) as u32).min(span - 1) * 32767 / (span - 1).max(1)) as u16
        };
        let [xl, xh] = encode(x, self.guest_width).to_le_bytes();
        let [yl, yh] = encode(y, self.guest_height).to_le_bytes();
        [0xfd, xl, xh, yl, yh]
    }

    pub fn origin(self) -> (i32, i32) {
        (
            ((self.area.0 - self.width) / 2) as i32,
            ((self.area.1 - self.height) / 2) as i32,
        )
    }

    // Map endpoints before subtracting. Slow motions accumulate exactly
    // instead of repeatedly rounding sub-pixel deltas to zero.
    pub fn position(self, x: i32, y: i32) -> (i32, i32) {
        fn coordinate(value: i32, span: u32, pixels: u32) -> i32 {
            let value = value.clamp(0, span as i32 - 1) as u32;
            let last = span.saturating_sub(1).max(1);
            ((value * (pixels - 1) + last / 2) / last) as i32
        }
        (
            coordinate(x, self.width, self.guest_width),
            coordinate(y, self.height, self.guest_height),
        )
    }
}

/// The size that a guest should draw in to fill this area without a border.
/// A larger area keeps its shape. Drivers only know widths in steps of eight.
pub fn wanted_size((w, h): (u32, u32)) -> Option<(u32, u32)> {
    if !(1..=MAX_AREA.0).contains(&w) || !(1..=MAX_AREA.1).contains(&h) {
        return None;
    }
    let (w, h) = if w > MAX_WIDTH || h > MAX_HEIGHT {
        (MAX_WIDTH.min(w * MAX_HEIGHT / h), MAX_HEIGHT.min(h * MAX_WIDTH / w))
    } else {
        (w, h)
    };
    Some((w.max(640) & !7, h.max(480)))
}

/// Starts with `libavm::DISPLAY_SIZE`.
pub fn size_packet((w, h): (u32, u32)) -> [u8; 5] {
    let ([wl, wh], [hl, hh]) = ((w as u16).to_le_bytes(), (h as u16).to_le_bytes());
    [0xfa, wl, wh, hl, hh]
}

/// A fast drag can cross the whole image between callbacks. PS/2 uses
/// signed bytes, so break up large movements without losing distance.
pub const PACKET_BYTES: usize = 4 * MAX_WIDTH.div_ceil(127) as usize;
pub fn mouse_packets(
    buf: &mut [u8; PACKET_BYTES],
    old: (i32, i32),
    new: (i32, i32),
    buttons: u8,
) -> &[u8] {
    let (dx, dy) = (new.0 - old.0, new.1 - old.1);
    let count = dx
        .unsigned_abs()
        .max(dy.unsigned_abs())
        .div_ceil(127)
        .max(1);
    let mut previous = (0, 0);
    for step in 1..=count as i32 {
        let at = (dx * step / count as i32, dy * step / count as i32);
        let i = (step - 1) as usize * 4;
        buf[i..i + 4].copy_from_slice(&[
            0xfe,
            buttons,
            (at.0 - previous.0) as u8,
            (at.1 - previous.1) as u8,
        ]);
        previous = at;
    }
    &buf[..count as usize * 4]
}

/// anyUI reports positive steps for wheel up. IntelliMouse uses negative.
pub fn wheel_packet(buttons: u8, delta: i32) -> [u8; 4] {
    let scroll = -delta.clamp(-7, 8);
    [0xfe, (buttons & 7) | ((scroll as u8) << 4), 0, 0]
}
