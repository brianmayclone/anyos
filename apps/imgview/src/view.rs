//! Zoom and position of the picture. All sizes are in pixels of the display.
//! No drawing, tests: rustc --test apps/imgview/src/view.rs

pub const MAX_ZOOM: u32 = 800;
const STEPS: [u32; 14] = [5, 10, 16, 25, 33, 50, 67, 100, 150, 200, 300, 400, 600, MAX_ZOOM];

pub struct View {
    pub picture: (usize, usize),
    pub area: (usize, usize),
    /// Percent, or None while the picture fits into the window.
    pub zoom: Option<u32>,
    pub scroll: (i32, i32),
}

/// The largest size with the shape of the picture inside `room`. Never larger
/// than the picture itself.
pub fn fitted((w, h): (usize, usize), room: (usize, usize)) -> (usize, usize) {
    if w <= room.0 && h <= room.1 {
        (w, h)
    } else if w * room.1 > h * room.0 {
        (room.0, (h * room.0 / w).max(1))
    } else {
        ((w * room.1 / h).max(1), room.1)
    }
}

impl View {
    /// Size the picture is shown in.
    pub fn size(&self) -> (usize, usize) {
        match self.zoom {
            None => fitted(self.picture, self.area),
            Some(zoom) => {
                let scaled = |n: usize| (n * zoom as usize / 100).max(1);
                (scaled(self.picture.0), scaled(self.picture.1))
            }
        }
    }

    pub fn percent(&self) -> u32 {
        self.zoom.unwrap_or_else(|| {
            let (w, h) = self.picture;
            let shown = self.size();
            let (part, all) = if w >= h { (shown.0, w) } else { (shown.1, h) };
            (((part * 100 + all / 2) / all.max(1)) as u32).max(1)
        })
    }

    /// Top left corner of the picture in the window.
    pub fn origin(&self) -> (i32, i32) {
        let size = self.size();
        let place = |size: usize, area: usize, scroll: i32| {
            if size < area { ((area - size) / 2) as i32 } else { -scroll }
        };
        (place(size.0, self.area.0, self.scroll.0), place(size.1, self.area.1, self.scroll.1))
    }

    pub fn can_scroll(&self) -> bool {
        let size = self.size();
        size.0 > self.area.0 || size.1 > self.area.1
    }

    pub fn clamp(&mut self) {
        let size = self.size();
        let limit = |scroll: i32, size: usize, area: usize| scroll.clamp(0, size.saturating_sub(area) as i32);
        self.scroll = (limit(self.scroll.0, size.0, self.area.0), limit(self.scroll.1, size.1, self.area.1));
    }

    /// Next step up or down.
    pub fn step(&self, closer: bool) -> u32 {
        let now = self.percent();
        if closer {
            STEPS.into_iter().find(|s| *s > now).unwrap_or(MAX_ZOOM)
        } else {
            STEPS.into_iter().rev().find(|s| *s < now).unwrap_or(STEPS[0])
        }
    }

    /// Change the zoom. The point of the picture below `at` stays there.
    pub fn zoom_at(&mut self, zoom: Option<u32>, at: (i32, i32)) {
        let (before, origin) = (self.size(), self.origin());
        self.zoom = zoom;
        let after = self.size();
        let keep = |at: i32, origin: i32, before: usize, after: usize| {
            let inside = (at - origin).clamp(0, before as i32) as i64;
            (inside * after as i64 / before.max(1) as i64) as i32 - at
        };
        self.scroll = (keep(at.0, origin.0, before.0, after.0), keep(at.1, origin.1, before.1, after.1));
        self.clamp();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(picture: (usize, usize)) -> View {
        View { picture, area: (800, 600), zoom: None, scroll: (0, 0) }
    }

    #[test]
    fn small_pictures_keep_their_size_and_large_ones_fit() {
        assert_eq!((view((100, 50)).size(), view((100, 50)).origin()), ((100, 50), (350, 275)));
        assert_eq!((view((1600, 600)).size(), view((1600, 600)).percent()), ((800, 300), 50));
        assert_eq!(view((600, 2400)).size(), (150, 600));
        assert_eq!(view((1, 100_000)).size(), (1, 600));
    }

    #[test]
    fn steps_lead_away_from_the_fitted_size() {
        let v = view((1100, 600)); // 73 %
        assert_eq!((v.percent(), v.step(true), v.step(false)), (73, 100, 67));
        let end = View { zoom: Some(MAX_ZOOM), ..view((10, 10)) };
        assert_eq!(end.step(true), MAX_ZOOM);
    }

    #[test]
    fn the_point_below_the_pointer_stays() {
        let mut v = view((1600, 1200));
        v.zoom_at(Some(100), (400, 300));
        assert_eq!(v.scroll, (400, 300));
        v.zoom_at(Some(200), (400, 300));
        assert_eq!(v.scroll, (1200, 900));
        v.scroll = (99_999, -5);
        v.clamp();
        assert_eq!(v.scroll, (2400, 0));
        v.zoom_at(None, (0, 0));
        assert_eq!((v.scroll, v.can_scroll()), ((0, 0), false));
    }
}
