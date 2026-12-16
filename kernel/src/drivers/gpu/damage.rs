//! Bounded display updates per command batch. Merging nearby rectangles is
//! cheap, but two small updates in opposite corners must not force a full
//! scanout DMA. All coordinates here are clipped and half-open.

#[derive(Clone, Copy, Default, Debug)]
pub(crate) struct Region {
    pub x: u32,
    pub y: u32,
    right: u32,
    bottom: u32,
}

impl Region {
    pub fn width(self) -> u32 {
        self.right - self.x
    }
    pub fn height(self) -> u32 {
        self.bottom - self.y
    }
    fn area(self) -> u64 {
        self.width() as u64 * self.height() as u64
    }
    fn union(self, other: Self) -> Self {
        Self {
            x: self.x.min(other.x),
            y: self.y.min(other.y),
            right: self.right.max(other.right),
            bottom: self.bottom.max(other.bottom),
        }
    }
}

/// Keep synchronous control-queue round trips bounded under the GPU lock.
#[derive(Default)]
pub(crate) struct Damage {
    rects: [Region; 8],
    used: usize,
}

impl Damage {
    pub fn add(&mut self, x: u32, y: u32, w: u32, h: u32, screen: (u32, u32)) {
        let mut r = Region {
            x,
            y,
            right: x.saturating_add(w).min(screen.0),
            bottom: y.saturating_add(h).min(screen.1),
        };
        if r.x >= r.right || r.y >= r.bottom {
            return;
        }
        let mut best = (u64::MAX, 0);
        let mut i = 0;
        while i < self.used {
            let other = self.rects[i];
            let union = other.union(r);
            let extra = union.area() - other.area();
            if extra <= r.area() {
                r = union;
                self.used -= 1;
                self.rects[i] = self.rects[self.used];
                continue;
            }
            if extra < best.0 {
                best = (extra, i);
            }
            i += 1;
        }
        if self.used == self.rects.len() {
            self.rects[best.1] = self.rects[best.1].union(r);
        } else {
            self.rects[self.used] = r;
            self.used += 1;
        }
    }

    pub fn take(&mut self) -> &[Region] {
        let count = core::mem::take(&mut self.used);
        &self.rects[..count]
    }
}

pub(crate) fn scanout_offset(pitch: u32, x: u32, y: u32) -> u64 {
    u64::from(pitch) * u64::from(y) + u64::from(x) * 4
}
