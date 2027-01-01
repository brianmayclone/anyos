//! Complete a damaged region before it can reach scanout.
use super::{Compositor, Rect};

impl Compositor {
    pub(super) fn paint_region(
        &mut self,
        rect: &Rect,
        opaque: Option<usize>,
        attempt: impl FnOnce(&mut Self) -> Option<usize>,
    ) {
        if let Some(end) = attempt(self) {
            // A frosted layer above an animated window must sample the
            // transformed pixels. Continue at that exact layer.
            self.paint_cpu(rect, end, self.layers.len(), None, false);
        } else {
            // The attempt may have prepared a partial backdrop. Restart at
            // the opaque base, or clear the region when there isn't one.
            self.paint_cpu(
                rect,
                opaque.unwrap_or(0),
                self.layers.len(),
                opaque,
                opaque.is_none(),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[test]
    fn failed_region_is_repainted_in_this_frame() {
        for opaque in [None, Some(0)] {
            let mut fb = vec![0; 32 * 16];
            let mut c = Compositor::new(fb.as_mut_ptr(), 32, 16, 32 * 4);
            if opaque.is_some() {
                let base = c.add_layer(0, 0, 32, 16, true);
                c.get_layer_mut(base).unwrap().pixels.fill(0xff17328a);
            }
            let top = c.add_layer(0, 0, 32, 16, false);
            c.get_layer_mut(top).unwrap().pixels.fill(0x80e05120);
            let area = Rect::new(4, 2, 20, 10);
            c.back_buffer.fill(0xffabcdef);
            c.paint_cpu(&area, 0, c.layers.len(), opaque, opaque.is_none());
            let expected = c.back_buffer.to_vec();
            assert_ne!(expected[68], 0xffabcdef);
            c.back_buffer.fill(0xffabcdef);
            c.paint_region(&area, opaque, |c| {
                // A failed GPU pass after preliminary CPU backdrop work.
                c.back_buffer[68..77].fill(0xff00ff00);
                None
            });
            assert_eq!(c.back_buffer[..], expected[..]);
        }
    }
}
