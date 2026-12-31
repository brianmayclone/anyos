//! Native windows of Linux windows that are not rectangular.
use super::protocol::{error, id, put16, BAD_REGION};
use super::*;

impl Display {
    /// A request of SHAPE, or SetWindowShapeRegion of XFIXES
    pub(super) fn reshape(&mut self, fd: u32, b: &[u8]) -> Result<()> {
        let (seq, time) = (SEQUENCE.load(Ordering::Relaxed), sys::uptime_ms());
        let out = if b[0] == shape::OPCODE {
            self.tree.shape_request(seq, time, b)
        } else {
            let region = self.regions.rectangles(id(b, 16));
            if region.is_none() && id(b, 16) != 0 {
                let mut out = error(seq, BAD_REGION, b[0], id(b, 16));
                put16(&mut out, 8, b[1].into());
                return send(fd, &out);
            }
            self.tree.shape_from_region(seq, time, b, region)
        };
        for (&xid, view) in &self.views {
            if self.tree.shapes.frameless.contains(&xid) && self.tree.shapes.is_cut(xid) {
                view.window.set_color(0);
            }
        }
        self.dirty = true;
        if out.is_empty() { Ok(()) } else { send(fd, &out) }
    }
}
