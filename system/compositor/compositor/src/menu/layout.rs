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

/// The visible part of a square icon: left, top, width and height. Icons can
/// have asymmetric transparent margins.
pub(super) fn artwork(pixels: &[u32], side: u32) -> (u32, u32, u32, u32) {
    let (mut left, mut top, mut right, mut bottom) = (side, side, 0, 0);
    for (i, p) in pixels.iter().enumerate() {
        if p >> 24 == 0 {
            continue;
        }
        let (x, y) = (i as u32 % side, i as u32 / side);
        left = left.min(x);
        top = top.min(y);
        right = right.max(x + 1);
        bottom = bottom.max(y + 1);
    }
    if right == 0 { (0, 0, 0, 0) } else { (left, top, right - left, bottom - top) }
}

/// Fit the visible artwork into a common slot. Never stretch a narrow glyph to
/// a square.
pub(super) fn fit_artwork(w: u32, h: u32, slot: u32) -> (u32, u32) {
    let extent = w.max(h);
    if extent == 0 || slot == 0 {
        return (0, 0);
    }
    let fit = |v: u32| ((v * slot + extent / 2) / extent).max(1);
    (fit(w), fit(h))
}

/// Reduce a part of a square icon. Each new pixel is the average of the area
/// that it covers, so thin lines keep their weight at every scale.
pub(super) fn shrink(
    pixels: &[u32],
    side: u32,
    (left, top, w, h): (u32, u32, u32, u32),
    (dw, dh): (u32, u32),
) -> alloc::vec::Vec<u32> {
    // In units of 1/dw and 1/dh of a source pixel, all edges are integers.
    let covered = |i: u32, from: u32, to: u32, n: u32| ((i + 1) * n).min(to) - (i * n).max(from);
    let mut out = alloc::vec::Vec::with_capacity((dw * dh) as usize);
    for y in 0..dh {
        let (y0, y1) = (y * h, (y + 1) * h);
        for x in 0..dw {
            let (x0, x1) = (x * w, (x + 1) * w);
            let mut sum = [0u64; 4];
            for sy in y0 / dh..y1.div_ceil(dh) {
                for sx in x0 / dw..x1.div_ceil(dw) {
                    let p = pixels[((top + sy) * side + left + sx) as usize];
                    let area = covered(sx, x0, x1, dw) as u64 * covered(sy, y0, y1, dh) as u64;
                    let alpha = (p >> 24) as u64 * area;
                    sum[0] += alpha;
                    for (i, shift) in [(1, 16), (2, 8), (3, 0)] {
                        sum[i] += (p >> shift & 0xFF) as u64 * alpha;
                    }
                }
            }
            let all = w as u64 * h as u64;
            let channel = |i: usize| ((sum[i] + sum[0] / 2) / sum[0]) as u32;
            let alpha = ((sum[0] + all / 2) / all) as u32;
            out.push(if alpha == 0 {
                0
            } else {
                alpha << 24 | channel(1) << 16 | channel(2) << 8 | channel(3)
            });
        }
    }
    out
}

/// Level of a menu item below the title: 0 for the menu itself, 1 for the items
/// of a submenu, which follow the item that opens it.
pub(super) fn depth(flags: u32) -> u32 {
    flags >> 8 & 0xF
}

/// The items that one dropdown shows: those of the menu, or those below `opener`.
pub(super) fn rows(flags: &[u32], opener: Option<usize>) -> alloc::vec::Vec<usize> {
    let (from, level) = opener.map_or((0, 0), |i| (i + 1, depth(flags[i]) + 1));
    (from..flags.len())
        .take_while(|&i| depth(flags[i]) >= level)
        .filter(|&i| depth(flags[i]) == level)
        .collect()
}

/// Place a submenu beside its parent: right of it, left if the screen ends there.
/// `parent` is x and width, `row` the top of the opening item.
pub(super) fn beside(parent: (i32, u32), row: i32, size: (u32, u32), screen: (u32, u32), top: i32, overlap: i32) -> (i32, i32) {
    let right = parent.0 + parent.1 as i32 - overlap;
    let x = if right + size.0 as i32 <= screen.0 as i32 {
        right
    } else {
        (parent.0 - size.0 as i32 + overlap).max(0)
    };
    (x, row.min(screen.1 as i32 - size.1 as i32).max(top))
}

/// First visible pixel so that the row from `top` to `bottom` can be seen.
pub(super) fn reveal(scroll: i32, top: i32, bottom: i32, view: i32, content: i32) -> i32 {
    let scroll = if top < scroll { top } else if bottom > scroll + view { bottom - view } else { scroll };
    scroll.min(content - view).max(0)
}
