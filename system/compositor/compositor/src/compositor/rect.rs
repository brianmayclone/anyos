//! Axis-aligned rectangle for damage tracking and hit testing.

/// An axis-aligned rectangle with integer coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, width: u32, height: u32) -> Self {
        Rect {
            x,
            y,
            width,
            height,
        }
    }

    pub fn right(&self) -> i32 {
        self.x + self.width as i32
    }

    pub fn bottom(&self) -> i32 {
        self.y + self.height as i32
    }

    pub fn is_empty(&self) -> bool {
        self.width == 0 || self.height == 0
    }

    pub fn contains(&self, px: i32, py: i32) -> bool {
        px >= self.x && px < self.right() && py >= self.y && py < self.bottom()
    }

    /// Returns true if this rect fully contains `other`.
    pub fn fully_contains(&self, other: &Rect) -> bool {
        !self.is_empty()
            && !other.is_empty()
            && self.x <= other.x
            && self.y <= other.y
            && self.right() >= other.right()
            && self.bottom() >= other.bottom()
    }

    /// Compute intersection of two rectangles. Returns None if no overlap.
    pub fn intersect(&self, other: &Rect) -> Option<Rect> {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        let r = self.right().min(other.right());
        let b = self.bottom().min(other.bottom());
        if r > x && b > y {
            Some(Rect::new(x, y, (r - x) as u32, (b - y) as u32))
        } else {
            None
        }
    }

    /// Compute bounding box union of two rectangles.
    pub fn union(&self, other: &Rect) -> Rect {
        if self.is_empty() {
            return *other;
        }
        if other.is_empty() {
            return *self;
        }
        let x = self.x.min(other.x);
        let y = self.y.min(other.y);
        let r = self.right().max(other.right());
        let b = self.bottom().max(other.bottom());
        Rect::new(x, y, (r - x) as u32, (b - y) as u32)
    }

    /// Expand rect by `n` pixels on all sides.
    pub fn expand(&self, n: i32) -> Rect {
        Rect::new(
            self.x - n,
            self.y - n,
            (self.width as i32 + n * 2).max(0) as u32,
            (self.height as i32 + n * 2).max(0) as u32,
        )
    }

    /// Shrink rect by `n` pixels on all sides. Returns empty if too small.
    pub fn shrink(&self, n: i32) -> Rect {
        let w = (self.width as i32 - n * 2).max(0) as u32;
        let h = (self.height as i32 - n * 2).max(0) as u32;
        Rect::new(self.x + n, self.y + n, w, h)
    }

    /// Clip rect to screen bounds.
    pub fn clip_to_screen(&self, w: u32, h: u32) -> Rect {
        let x = self.x.max(0);
        let y = self.y.max(0);
        let r = self.right().min(w as i32);
        let b = self.bottom().min(h as i32);
        if r > x && b > y {
            Rect::new(x, y, (r - x) as u32, (b - y) as u32)
        } else {
            Rect::new(0, 0, 0, 0)
        }
    }
}

/// Compact already-clipped damage in place. Multiple presents of one window
/// and its dirty layer frequently cover the same pixels. Bound search cost
/// for sparse updates and never increase the amount of work in pixels.
pub(super) fn compact_damage(rects: &mut [Rect]) -> usize {
    // Interleaved IPC presents can separate identical scanlines by far
    // more than our look-back window. Group these before the bounded pass.
    // Avoid sorting tiny batches such as cursor motion or one animation.
    if rects.len() > 12 {
        rects.sort_unstable_by_key(|r| (r.y, r.x));
    }
    let area = |r: Rect| u64::from(r.width) * u64::from(r.height);
    let mut used = 0usize;
    for i in 0..rects.len() {
        let mut r = rects[i];
        if r.is_empty() {
            continue;
        }
        let mut j = used;
        while j > used.saturating_sub(12) {
            j -= 1;
            let other = rects[j];
            if other.right() < r.x
                || r.right() < other.x
                || other.bottom() < r.y
                || r.bottom() < other.y
            {
                continue;
            }
            let union = other.union(&r);
            if area(union) <= area(other) + area(r) {
                r = union;
                used -= 1;
                rects[j] = rects[used];
            }
        }
        rects[used] = r;
        used += 1;
    }
    used
}

/// Find changes in a contiguous set of full-width rows. Canvas controls often
/// present their entire surface for one changing glyph. Compare in place so
/// unchanged rows never reach the layer, blur cache or display driver.
pub(crate) fn changed_pixels(before: &[u32], after: &[u32], stride: usize) -> Option<Rect> {
    debug_assert_eq!(before.len(), after.len());
    debug_assert!(stride > 0 && before.len() % stride == 0);
    diff_rows(
        before.chunks_exact(stride).zip(after.chunks_exact(stride)),
        stride,
    )
}

/// Restrict an unscaled texture comparison to the screen samples of this
/// draw. The snapshot still reflects actual GPU contents outside that clip,
/// so a later expose, CPU-only update or a transformed draw can detect them.
pub(super) fn changed_samples(
    before: &[u32],
    after: &[u32],
    bounds: Rect,
    area: Rect,
) -> Option<Rect> {
    let clip = bounds.intersect(&area)?;
    let stride = bounds.width as usize;
    let x = (clip.x - bounds.x) as usize;
    let y = (clip.y - bounds.y) as usize;
    let w = clip.width as usize;
    let start = y * stride;
    let end = start + clip.height as usize * stride;
    let old = &before[start..end];
    let new = &after[start..end];
    let mut delta = if w == stride {
        changed_pixels(old, new, stride)?
    } else {
        let rows = old.chunks_exact(stride).zip(new.chunks_exact(stride))
            .map(|(a, b)| (&a[x..x + w], &b[x..x + w]));
        diff_rows(rows, w)?
    };
    delta.x += x as i32;
    delta.y += y as i32;
    Some(delta)
}

pub(super) fn diff_rows<'a>(
    rows: impl DoubleEndedIterator<Item = (&'a [u32], &'a [u32])> + ExactSizeIterator,
    stride: usize,
) -> Option<Rect> {
    let mut rows = rows.enumerate();
    let (first, (old, new)) = rows.find(|(_, (a, b))| a != b)?;
    let mut left = old.iter().zip(new).position(|(a, b)| a != b).unwrap_or(0);
    let mut right = old
        .iter()
        .zip(new)
        .rposition(|(a, b)| a != b)
        .map_or(stride, |x| x + 1);
    let mut last = first;
    // Search backwards to avoid scanning the interior when a full frame changes.
    for (row, (a, b)) in rows.rev() {
        if last == first {
            if a == b {
                continue;
            }
            last = row;
        }
        if left == 0 && right == stride {
            break;
        }
        if let Some(x) = a[..left].iter().zip(b).position(|(a, b)| a != b) {
            left = x;
        }
        if let Some(x) = a[right..]
            .iter()
            .zip(&b[right..])
            .rposition(|(a, b)| a != b)
        {
            right += x + 1;
        }
    }
    Some(Rect::new(
        left as i32,
        first as i32,
        right.saturating_sub(left) as u32,
        (last - first + 1) as u32,
    ))
}
