//! A window inside a window of another connection. Each connection has its own
//! tree. The window stays in the tree of its program, and the tree of its
//! parent gets a mirror with the same number. So the order, the clipping and
//! the way of the pointer are those of every other child.
use super::super::protocol::{put32, visual};
use super::*;

impl Drawables {
    /// CreateWindow with a parent in this tree: the request for the tree of
    /// the program and the one for the mirror. None if the depths do not match.
    pub fn guest(&self, b: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
        let depth = self.window_depth(b)?;
        let mut own = b.to_vec();
        own[1] = depth;
        put32(&mut own, 24, visual(depth));
        let mut mirror = own[..32].to_vec();
        put32(&mut mirror, 28, 0);
        put32(&mut own, 8, 1);
        Some((own, mirror))
    }

    /// Put the mirror where the window is. True if something changed.
    pub fn follow(&mut self, xid: u32, (x, y, mapped): (i32, i32, bool)) -> bool {
        let Ok(s) = self.get_mut(xid) else { return false };
        let changed = (s.x, s.y, s.mapped) != (x, y, mapped);
        (s.x, s.y, s.mapped) = (x, y, mapped);
        changed
    }

    /// Give the mirror the picture of the window with everything inside it.
    pub fn reflect(&mut self, xid: u32, from: &mut Drawables, scratch: &mut Vec<u32>) {
        let (Ok(mirror), Ok(s)) = (self.get_mut(xid), from.get(xid)) else { return };
        let (w, h) = (s.w, s.h);
        let top = core::mem::replace(&mut from.top, xid);
        if let Some(picture) = from.compose(scratch) {
            mirror.pixels.clear();
            mirror.pixels.extend_from_slice(picture);
            (mirror.w, mirror.h) = (w, h);
        }
        from.top = top;
    }
}
