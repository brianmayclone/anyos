//! A window inside a window of another connection. Each connection has its own
//! tree. The window stays in the tree of its program, and the tree of its
//! parent gets a mirror with the same number. So the order, the clipping and
//! the way of the pointer are those of every other child.
use super::super::protocol::{put16, put32, visual};
use super::*;

impl Drawables {
    /// CreateWindow with a parent in this tree, for the tree of the program:
    /// there it is a window without a parent. None if the depths do not match.
    pub fn guest(&self, b: &[u8]) -> Option<Vec<u8>> {
        let depth = self.window_depth(b)?;
        let mut own = b.to_vec();
        own[1] = depth;
        put32(&mut own, 8, 1);
        put32(&mut own, 24, visual(depth));
        Some(own)
    }

    /// Whether a mirror with so many pixels fits, after `freed` others go.
    pub fn has_room(&self, pixels: usize, freed: usize) -> bool {
        let children = self.surfaces.values().filter(|s| s.parent > 1).count();
        pixels <= self.available() + freed && children < 1024 + (freed > 0) as usize
    }

    /// The window without a parent in this tree that contains this one
    pub fn outermost(&self, mut window: u32) -> u32 {
        while let Some(s) = self.surfaces.get(&window).filter(|s| s.parent > 1) {
            window = s.parent;
        }
        window
    }

    /// Make a hidden mirror of a window of the other tree inside `parent`.
    pub fn mirror(&mut self, xid: u32, parent: u32, from: &Drawables) -> Result<()> {
        let s = from.get(xid)?;
        let mut b = [0; 32];
        (b[0], b[1]) = (1, s.depth);
        put32(&mut b, 4, xid);
        put32(&mut b, 8, parent);
        for (at, value) in [(12, s.x as u16), (14, s.y as u16), (16, s.w), (18, s.h), (22, 1)] {
            put16(&mut b, at, value);
        }
        put32(&mut b, 24, visual(s.depth));
        self.create(&b)
    }

    /// Put the mirror where the window is. True if something changed.
    pub fn follow(&mut self, xid: u32, (x, y, mapped): (i32, i32, bool)) -> bool {
        let Ok(s) = self.get_mut(xid) else { return false };
        let changed = (s.x, s.y, s.mapped) != (x, y, mapped);
        (s.x, s.y, s.mapped) = (x, y, mapped);
        changed
    }

    /// Give the mirror the picture of the window with everything inside it.
    /// True if it is another one, None if there is no room for it.
    pub fn reflect(&mut self, xid: u32, from: &mut Drawables, scratch: &mut Vec<u32>) -> Option<bool> {
        let free = self.available();
        let (Ok(mirror), Ok(s)) = (self.get_mut(xid), from.get(xid)) else { return None };
        let (w, h) = (s.w, s.h);
        if s.pixels.len() > free + mirror.pixels.len() {
            return None;
        }
        let top = core::mem::replace(&mut from.top, xid);
        let picture = from.compose(scratch);
        let changed = picture.map(|picture| (mirror.w, mirror.h) != (w, h) || mirror.pixels != picture);
        if let Some(picture) = picture.filter(|_| changed == Some(true)) {
            mirror.pixels.clear();
            mirror.pixels.extend_from_slice(picture);
            (mirror.w, mirror.h) = (w, h);
        }
        from.top = top;
        changed
    }
}
