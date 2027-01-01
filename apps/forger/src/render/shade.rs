//! When the shadow map has to be drawn again. It is in world coordinates, so
//! turning the camera does not matter, but walking, building and time do.

type Mat4 = [f32; 16];

/// Blocks to every side that a map of this size covers. Twice the size goes
/// into both, distance and finer edges.
pub fn reach(map: u32) -> f32 {
    match map {
        0..=1024 => 42.0,
        1025..=2048 => 76.0,
        _ => 110.0,
    }
}

/// Milliseconds the shadows of the land may get old while others are drawn
/// over them. The sun does not get far in that time.
pub const STILL: u32 = 200;

/// The same where the shadows of the boughs move with the wind. Smaller maps
/// are chosen for weaker cards.
pub fn swaying(map: u32) -> u32 {
    match map {
        0..=1024 => 100,
        1025..=2048 => 50,
        _ => 15,
    }
}

/// The map as it was drawn last.
#[derive(Clone, Copy)]
struct Drawn {
    at: u32,
    target: [f32; 3],
    radius: f32,
    matrix: Mat4,
}

#[derive(Default)]
pub struct Shade {
    drawn: Option<Drawn>,
    /// Land within the map has changed since.
    stale: bool,
    /// Milliseconds the last drawing took.
    cost: u32,
}

impl Shade {
    pub fn forget(&mut self) {
        self.drawn = None;
    }

    pub fn matrix(&self) -> Option<Mat4> {
        self.drawn.map(|d| d.matrix)
    }

    /// The land of a chunk is another. Chunks out of reach cast no shadow here.
    pub fn changed(&mut self, cx: i32, cz: i32) {
        let near = |d: &Drawn| {
            let off = |c: i32, p: f32| (c as f32 * 16.0 + 8.0 - p).abs() - 8.0;
            // The sun stands to the side, so what is further away counts too.
            off(cx, d.target[0]).max(off(cz, d.target[2])) < d.radius * 1.5 + 18.0
        };
        self.stale |= self.drawn.as_ref().is_some_and(near);
    }

    /// Whether the last map still does. `age` is how old it may get. The
    /// processor draws it itself, there it may take a sixth of the time at most.
    pub fn fits(&self, now: u32, target: [f32; 3], radius: f32, age: u32, by_card: bool) -> bool {
        let Some(d) = &self.drawn else { return false };
        let old = now.wrapping_sub(d.at);
        let moved = (0..3).map(|i| (target[i] - d.target[i]).abs()).fold(0.0, f32::max);
        if !by_card && moved < 4.0 && old < (self.cost * 5).min(1000) {
            return true;
        }
        old < age && !self.stale && moved <= 1.0 && (radius - d.radius).abs() <= 1.0
    }

    pub fn drew(&mut self, at: u32, cost: u32, target: [f32; 3], radius: f32, matrix: Mat4) {
        *self = Self { drawn: Some(Drawn { at, target, radius, matrix }), stale: false, cost };
    }
}
