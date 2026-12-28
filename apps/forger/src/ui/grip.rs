//! Pulling the bag to another size by its edges. It stays in the middle of the
//! picture, so both sides follow the hand and the edge keeps below it.

/// An edge or corner that is held.
#[derive(Clone, Copy, Debug)]
pub struct Grip {
    edge: [i32; 2],
    from: [i32; 2],
    /// Size when it was caught, and the choice before.
    size: [i32; 2],
    wish: [i32; 2],
}

impl Grip {
    pub fn new(edge: [i32; 2], mouse: [i32; 2], size: [i32; 2], wish: [i32; 2]) -> Self {
        Self { edge, from: mouse, size, wish }
    }

    pub fn edge(&self) -> [i32; 2] {
        self.edge
    }

    /// What was chosen before it was caught.
    pub fn wish(&self) -> [i32; 2] {
        self.wish
    }

    /// The size wanted with the mouse at another place. Only what is pulled
    /// changes; the other side stays as it is on the picture.
    pub fn pull(&self, mouse: [i32; 2]) -> [i32; 2] {
        if mouse == self.from {
            return self.wish;
        }
        [0, 1].map(|i| match self.edge[i] {
            0 if self.wish[i] > 0 => self.wish[i],
            way => (self.size[i] + 2 * way * (mouse[i] - self.from[i])).max(1),
        })
    }
}
