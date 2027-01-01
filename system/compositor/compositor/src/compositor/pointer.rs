//! Final primary-screen overlays. They come after all backdrop samples and
//! never enter the layer caches. Moving them damages the previous location.
use super::{Compositor, Rect};
use alloc::vec::Vec;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Kind {
    Edge(u8),
    Drag,
    Cursor,
}

#[derive(Default)]
pub(super) struct Pointer {
    outline: Option<Rect>,
    drag: Option<Rect>,
    pixels: Vec<u32>,
    cursor: Option<(Rect, &'static [u32])>,
}

impl Compositor {
    #[cfg(test)]
    pub(crate) fn card_composed(&self) -> bool {
        false
    }

    pub(crate) fn prepare_pointer(
        &mut self,
        x: i32,
        y: i32,
        cursor: Option<(Rect, &'static [u32])>,
    ) {
        self.pointer.cursor = cursor;
        self.pointer.outline = self.resize_outline;
        self.pointer.drag = self.drag_image.as_ref().map(|img| img.bounds(x, y));
    }

    pub(super) fn snapshot_drag(&mut self) {
        self.pointer.pixels.clear();
        let (Some(img), Some(bounds)) = (&self.drag_image, self.pointer.drag) else {
            return;
        };
        let visible = bounds.clip_to_screen(self.fb_width, self.fb_height);
        if visible.is_empty() {
            self.pointer.drag = None;
            return;
        }
        let count = img.image_w as usize * img.image_h as usize;
        let pixels = &mut self.pointer.pixels;
        if pixels.try_reserve(count).is_ok() {
            // drag_set_image checked the mapping size. Snapshot while the
            // desktop owns it, never let a worker retain an SHM pointer.
            unsafe {
                core::ptr::copy_nonoverlapping(img.pixels, pixels.as_mut_ptr(), count);
                pixels.set_len(count);
            }
        }
        self.add_overlay_damage(visible);
    }
}

impl Pointer {
    pub(super) fn append(
        &self,
        area: Rect,
        mut add: impl FnMut(Kind, Rect, &[u32]) -> Option<()>,
    ) -> Option<()> {
        if let Some(r) = self.outline {
            // Limit each opaque strip to the target, even for an oversized
            // window. The four texture keys must be distinct within a draw.
            let edges = [
                Rect::new(r.x, r.y, r.width, 2),
                Rect::new(r.x, r.bottom() - 2, r.width, 2),
                Rect::new(r.x, r.y, 2, r.height),
                Rect::new(r.right() - 2, r.y, 2, r.height),
            ];
            let mut line = Vec::new();
            for (index, edge) in edges.into_iter().enumerate() {
                if let Some(bounds) = area.intersect(&edge) {
                    let count = bounds.width as usize * bounds.height as usize;
                    line.try_reserve(count.saturating_sub(line.len())).ok()?;
                    line.resize(count, 0xff4a9eff);
                    add(Kind::Edge(index as u8), bounds, &line)?;
                }
            }
        }
        if let Some(bounds) = self.drag {
            if area.intersect(&bounds).is_some() {
                if self.pixels.len() != bounds.width as usize * bounds.height as usize {
                    return None;
                }
                add(Kind::Drag, bounds, &self.pixels)?;
            }
        }
        if let Some((bounds, pixels)) = self.cursor {
            if area.intersect(&bounds).is_some() {
                add(Kind::Cursor, bounds, pixels)?;
            }
        }
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::DragImageOverlay;
    use super::*;
    use Kind::*;

    #[test]
    fn clipped_drag_uses_owned_pixels_between_outline_and_cursor() {
        let mut fb = [0; 100];
        let mut c = Compositor::new(fb.as_mut_ptr(), 10, 10, 40);
        let mut image = [0x80778899; 4];
        c.resize_outline = Some(Rect::new(0, 0, 10, 10));
        c.drag_image = Some(DragImageOverlay {
            shm_id: 42,
            pixels: image.as_ptr(),
            image_w: 2,
            image_h: 2,
            hot_x: 1,
            hot_y: 1,
            last_x: 0,
            last_y: 0,
            last_drawn: false,
        });
        let corner = Rect::new(0, 0, 1, 1);
        c.prepare_pointer(0, 0, Some((Rect::new(-1, -1, 2, 2), &[1, 2, 3, 4])));
        c.snapshot_drag();
        image.fill(0);
        assert!(c.damage.contains(&corner));
        let mut order = Vec::new();
        c.pointer
            .append(corner, |kind, bounds, pixels| {
                order.push(kind);
                assert_eq!(pixels.len(), (bounds.width * bounds.height) as usize);
                match kind {
                    Edge(_) => assert_eq!(pixels, [0xff4a9eff]),
                    Cursor => assert_eq!(pixels, [1, 2, 3, 4]),
                    Drag => assert_eq!(pixels, [0x80778899; 4]),
                }
                Some(())
            })
            .unwrap();
        assert_eq!(order, [Edge(0), Edge(2), Drag, Cursor]);
        assert!(c
            .pointer
            .append(corner, |kind, _, _| (kind != Drag).then_some(()))
            .is_none());
    }

    #[test]
    fn cursor_move_rebuilds_old_position_without_old_sprite() {
        let mut fb = [0; 100];
        let mut c = Compositor::new(fb.as_mut_ptr(), 10, 10, 40);
        let old = Rect::new(1, 1, 1, 1);
        let new = Rect::new(5, 7, 1, 1);
        c.prepare_pointer(1, 1, Some((old, &[1])));
        c.prepare_pointer(5, 7, Some((new, &[2])));
        c.pointer
            .append(old, |_, _, _| panic!("stale pointer"))
            .unwrap();
        let mut emitted = false;
        c.pointer
            .append(new, |kind, bounds, pixels| {
                assert_eq!((kind, bounds, pixels), (Cursor, new, &[2][..]));
                emitted = true;
                Some(())
            })
            .unwrap();
        assert!(emitted);
        c.prepare_pointer(5, 7, None);
        c.pointer
            .append(new, |_, _, _| panic!("hardware cursor"))
            .unwrap();
    }
}
