//! How large the shadow map is.

/// What every way of drawing can do, and all that a processor should.
pub const PLAIN: u32 = 1024;
pub const LARGEST: u32 = 4096;

pub struct MapSize {
    wish: u32,
    /// Shrinks once a driver could not make a larger one.
    limit: u32,
}

impl MapSize {
    pub const fn new() -> Self {
        Self { wish: PLAIN, limit: LARGEST }
    }

    /// Only 1024, 2048 and 4096 are taken, everything else changes nothing.
    pub fn wish(&mut self, size: u32) {
        if size.is_power_of_two() && (PLAIN..=LARGEST).contains(&size) {
            self.wish = size;
        }
    }

    /// `card`: a driver draws the map, not the rasterizer.
    pub fn now(&self, card: bool) -> u32 {
        if card { self.wish.min(self.limit) } else { PLAIN }
    }

    /// The driver has refused the size. Whether a smaller one is left to try.
    pub fn refused(&mut self) -> bool {
        let less = self.now(true) > PLAIN;
        self.limit = PLAIN;
        less
    }
}
