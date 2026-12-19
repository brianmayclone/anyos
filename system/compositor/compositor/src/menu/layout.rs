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
