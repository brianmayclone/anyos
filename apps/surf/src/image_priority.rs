//! Visible images always win over author hints and DOM order. Use the same
//! ranking when promoting a request and when a background worker frees up.

type Bounds = (i32, i32, i32, i32);

#[derive(Clone, Copy)]
pub struct Viewport {
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Viewport {
    fn horizontal_overlap(self, x: i32, w: i32) -> i32 {
        x.saturating_add(w.max(1))
            .min(self.width.max(1))
            .saturating_sub(x.max(0))
            .max(0)
    }

    /// Keep a one-screen lookbehind and three-screen lookahead, except
    /// when filling slots reserved for images already visible on screen.
    pub fn contains(self, (x, y, w, h): Bounds, visible_only: bool) -> bool {
        let height = self.height.max(1);
        let before = if visible_only {
            self.y
        } else {
            self.y.saturating_sub(height)
        };
        let after = self
            .y
            .saturating_add(height.saturating_mul(if visible_only { 1 } else { 4 }));
        self.horizontal_overlap(x, w) != 0 && y < after && y.saturating_add(h.max(1)) > before
    }

    pub fn rank(self, hint: i32, bounds: Option<Bounds>) -> i32 {
        let Some((x, top, w, h)) = bounds else {
            return hint;
        };
        let width = self.horizontal_overlap(x, w);
        if width == 0 {
            return hint;
        }
        let end = top.saturating_add(h.max(1));
        let height = self.height.max(1);
        let bottom = self.y.saturating_add(height);
        let tie = hint.clamp(-5000, 8000) / 8;
        if top < bottom && end > self.y {
            // Prefer a photograph covering a large part of this viewport
            // over a preceding strip of icons. Never use intrinsic dimensions
            // or count the part outside the viewport.
            let rows = end.min(bottom).saturating_sub(top.max(self.y));
            let area = width as i64 * rows as i64;
            let screen = self.width.max(1) as i64 * height as i64;
            let coverage = (area.saturating_mul(16_000) / screen).min(8_000);
            return 40_000 + coverage as i32 + tie;
        }
        let distance = if top >= bottom {
            top.saturating_sub(bottom)
        } else {
            self.y.saturating_sub(end)
        };
        if distance <= height.saturating_mul(3) {
            let penalty = (distance as i64 * 4000 / height as i64) as i32;
            return 25_000 - penalty + tie;
        }
        hint
    }
}

pub fn backlog_full<T>(queue: &[T], limit: usize, is_image: impl Fn(&T) -> bool) -> bool {
    queue.len() >= limit
        && queue
            .iter()
            .filter(|item| is_image(item))
            .take(limit)
            .count()
            == limit
}

use alloc::vec::Vec;
use core::cmp::Reverse;

/// Select a small batch (normally 1–8) without sorting or copying the entire
/// queue. Rank each node once, break ties by input order, and compact the
/// remaining requests in one pass so they stay stable across scrolls.
pub fn take_best<T>(
    queue: &mut Vec<T>,
    count: usize,
    mut score: impl FnMut(&T) -> Option<i32>,
) -> impl ExactSizeIterator<Item = T> {
    let count = count.min(queue.len());
    let mut best = Vec::with_capacity(count);
    if count > 0 {
        for (index, item) in queue.iter().enumerate() {
            let Some(rank) = score(item) else { continue };
            let key = (Reverse(rank), index);
            if best.len() == count {
                if key >= best[count - 1] {
                    continue;
                }
                best.pop();
            }
            let pos = best.partition_point(|entry| *entry < key);
            best.insert(pos, key);
        }
    }

    best.sort_unstable_by_key(|&(_, index)| index);
    let mut chosen = best.iter().peekable();
    let mut index = 0;
    let items = queue.extract_if(.., |_| {
        let take = chosen.next_if(|&&(_, i)| i == index).is_some();
        index += 1;
        take
    });
    let mut ranked = Vec::with_capacity(best.len());
    // Zip the short iterator first, so an empty selection skips compaction.
    ranked.extend(best.iter().copied().zip(items));
    ranked.sort_unstable_by_key(|&(key, _)| key);
    ranked.into_iter().map(|(_, item)| item)
}

/// While waiting for CSS we have no boxes at all. Limit concurrent speculative
/// transfers to two and keep lazy and explicitly low-priority resources out.
pub fn early_candidate(loading: &str, priority: &str, remaining: &mut usize) -> bool {
    if *remaining == 0
        || loading.eq_ignore_ascii_case("lazy")
        || priority.eq_ignore_ascii_case("low")
    {
        return false;
    }
    *remaining -= 1;
    true
}
