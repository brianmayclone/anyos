//! Geometry and timing for the account chooser, in logical pixels.
#[derive(Clone, Copy)]
pub struct Layout {
    pub center: i32,
    pub diameter: u32,
    pub cell: u32,
    pub visible: usize,
    pub picker_y: i32,
    pub form_y: i32,
    pub field_width: u32,
}

impl Layout {
    pub fn new(width: u32, height: u32, accounts: usize) -> Self {
        let compact = height < 620 || width < 600;
        let diameter = if compact {
            64
        } else {
            (height / 9).clamp(80, 104)
        };
        let available = width.saturating_sub(96);
        let visible = ((available / 130).max(1) as usize).min(accounts.max(1));
        let cell = (available / visible as u32).min(if compact { 146 } else { 168 });
        let field_width = width.saturating_sub(116).min((width / 4).clamp(280, 344));
        let form_h = diameter + 168;
        let margin = if height < 400 { 2 } else { 18 };
        let form_y = (height * 48 / 100).min(height.saturating_sub(form_h + margin));
        Self {
            center: width as i32 / 2,
            diameter,
            cell,
            visible,
            picker_y: (height / 2).min(height.saturating_sub(diameter + 70)) as i32,
            form_y: form_y as i32,
            field_width,
        }
    }

    pub fn origin(&self, index: usize, accounts: usize) -> (i32, i32) {
        let col = index % self.visible;
        let page_size = (accounts - (index - col)).min(self.visible);
        let center = self.center + (2 * col as i32 + 1 - page_size as i32) * self.cell as i32 / 2;
        (center - self.diameter as i32 / 2, self.picker_y)
    }
}

/// Smoothstep in 1/1024ths, independent of how often the UI thread runs.
pub fn ease(now: u32, start: u32, duration: u32) -> i32 {
    let t = (now.wrapping_sub(start).min(duration) * 1024 / duration) as i32;
    (t * t * (3072 - 2 * t) + 524288) / 1048576
}

pub fn interpolate(from: i32, to: i32, t: i32) -> i32 {
    (from * (1024 - t) + to * t + 512).div_euclid(1024)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn chooser_fits_each_page() {
        for (w, h) in [
            (342, 360),
            (512, 384),
            (640, 480),
            (1024, 768),
            (1600, 900),
            (3840, 2160),
        ] {
            for users in 1..=50 {
                let l = Layout::new(w, h, users);
                assert!(l.form_y as u32 + l.diameter + 168 <= h);
                assert!(l.field_width + 108 <= w);
                for i in 0..users {
                    let (x, y) = l.origin(i, users);
                    assert!(x > 12 && x as u32 + l.diameter + 12 <= w);
                    assert!(y > 12 && y as u32 + l.diameter + 44 <= h);
                    if i % l.visible != 0 {
                        assert!(l.origin(i - 1, users).0 + l.diameter as i32 + 20 <= x);
                    }
                }
            }
        }
    }

    #[test]
    fn positions_are_monotonic_and_independent_of_tick_count() {
        for start in [0u32, u32::MAX - 81] {
            let mut last = 0;
            for step in [0, 3, 5, 28, 33, 99, 164, 220, 1000] {
                let t = ease(start.wrapping_add(step), start, 190);
                assert!(t >= last && t <= 1024);
                last = t;
            }
            assert_eq!(interpolate(100, 440, last), 440);
            assert_eq!(interpolate(90, -10, last), -10);
            assert_eq!(interpolate(-22, 400, 0), -22);
        }
    }
}
