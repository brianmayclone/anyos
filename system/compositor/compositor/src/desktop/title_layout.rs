//! Shared physical bounds for painting and hit testing the title strip.

/// Font measurement scans the entire prefix. Limit the number of calls
/// during hover and resize, keeping both search bounds on UTF-8 boundaries.
pub(super) fn fitting_prefix(title: &str, mut fits: impl FnMut(&str) -> bool) -> usize {
    let (mut lo, mut hi) = (0, title.len());
    while lo < hi {
        let cut = title.ceil_char_boundary(lo + (hi - lo).div_ceil(2));
        if fits(&title[..cut]) {
            lo = cut;
        } else {
            hi = title.floor_char_boundary(cut - 1);
        }
    }
    lo
}

pub(super) struct Strip {
    pub left: i32,
    pub step: i32,
    pub first: usize,
    end: i32,
}

impl Strip {
    // Keep room for a drag handle and prioritize trailing commands when narrow.
    pub fn new(start: i32, end: i32, step: i32, count: usize) -> Self {
        let visible = count.min(((end - start - step).max(0) / step) as usize);
        Self {
            left: end - visible as i32 * step,
            step,
            first: count - visible,
            end,
        }
    }

    pub fn hit(&self, x: i32) -> Option<usize> {
        (self.left..self.end)
            .contains(&x)
            .then(|| self.first + ((x - self.left) / self.step) as usize)
    }

    pub fn caption_x(&self, start: i32, window: i32, text: i32, gap: i32) -> i32 {
        ((window - text) / 2).min(self.left - gap - text).max(start)
    }
}
