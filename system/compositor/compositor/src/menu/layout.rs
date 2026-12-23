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
