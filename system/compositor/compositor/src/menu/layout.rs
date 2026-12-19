/// Leave short titles untouched and divide the remaining space among the
/// longer titles. The same capped regions drive painting and pointer input.
pub(super) fn title_limit(widths: &[u32], budget: u32) -> u32 {
    let mut lo = 0;
    let mut hi = widths.iter().copied().max().unwrap_or(0);
    if widths.iter().sum::<u32>() <= budget {
        return hi;
    }
    while lo < hi {
        let mid = lo + (hi - lo + 1) / 2;
        if widths.iter().map(|&w| w.min(mid)).sum::<u32>() <= budget {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    lo
}

/// Fit the visible artwork into a common slot. The IPC bitmap can have
/// asymmetric transparent margins. Never stretch a narrow glyph to a square.
pub(super) fn artwork_size(pixels: &[u32; 256], slot: u32) -> (u32, u32) {
    let (mut left, mut top, mut right, mut bottom) = (16, 16, 0, 0);
    for (i, p) in pixels.iter().enumerate() {
        if p >> 24 == 0 {
            continue;
        }
        let (x, y) = (i as u32 % 16, i as u32 / 16);
        left = left.min(x);
        top = top.min(y);
        right = right.max(x + 1);
        bottom = bottom.max(y + 1);
    }
    if right == 0 || slot == 0 {
        return (0, 0);
    }
    let (w, h) = (right - left, bottom - top);
    let extent = w.max(h);
    let fit = |v: u32| ((v * slot + extent / 2) / extent).max(1);
    (fit(w), fit(h))
}
