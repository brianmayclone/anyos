//! Coordinate conversions shared by widget painting, damage and hit tests.
//! A logical interval [x, x + width) owns every display pixel between its
//! two rounded edges. Rounding the length separately leaves gaps at 125%.
#[inline]
pub fn edge(value: i32, percent: u32) -> i32 {
    let percent = percent.clamp(100, 300);
    if percent == 100 {
        return value;
    }
    signed_round(value as i64 * percent as i64, 100)
}

#[inline]
fn signed_round(n: i64, d: i64) -> i32 {
    let v = if n < 0 { n - d / 2 } else { n + d / 2 };
    (v / d).clamp(i32::MIN as i64, i32::MAX as i64) as i32
}

#[inline]
pub fn scale_size(value: u32, percent: u32) -> u32 {
    let percent = percent.clamp(100, 300);
    ((value as u64 * percent as u64 + 50) / 100).min(u32::MAX as u64) as u32
}

#[inline]
pub fn logical_size(value: u32, percent: u32) -> u32 {
    let percent = percent.clamp(100, 300);
    ((value as u64 * 100 + percent as u64 / 2) / percent as u64) as u32
}

#[inline]
pub fn logical_edge(value: i32, percent: u32) -> i32 {
    let percent = percent.clamp(100, 300);
    signed_round(value as i64 * 100, percent as i64)
}

/// Invert edge rounding for a pixel, including outside a captured window.
/// For x >= 0, edge(i) <= x iff i * percent <= x * 100 + 49.
#[inline]
pub fn pixel(x: i32, percent: u32) -> i32 {
    let percent = percent.clamp(100, 300);
    if percent == 100 {
        return x;
    }
    let p = if x < 0 { -1 - x as i64 } else { x as i64 };
    let cell = ((p * 100 + 49) / percent as i64) as i32;
    if x < 0 {
        -1 - cell
    } else {
        cell
    }
}

#[inline]
pub fn span(start: i32, length: u32, percent: u32) -> (i32, u32) {
    if percent == 100 {
        return (start, length);
    }
    let end = start.saturating_add_unsigned(length);
    let first = edge(start, percent);
    (first, edge(end, percent).abs_diff(first))
}

#[inline]
pub fn clip(start: i32, length: u32, limit: u32, percent: u32) -> (i32, u32) {
    let (a, n) = span(start, length, percent);
    let left = a.max(0);
    let right = (a as i64 + n as i64).clamp(0, limit as i64) as u32;
    (left, right.saturating_sub(left as u32))
}

/// The part of a view that is empty after its picture moved by `delta`: start
/// and length. A view can end below the last pixel of an odd sized window, so
/// this counts from what the window shows, not from the end of the view.
pub fn exposed(start: i32, length: u32, limit: u32, delta: i32, percent: u32) -> (i32, u32) {
    if delta <= 0 {
        return (start, delta.unsigned_abs().min(length));
    }
    let (first, shown) = clip(start, length, limit, percent);
    let moved = (delta as i64 * percent as i64 / 100) as i32;
    let from = pixel(first + shown as i32 - moved, percent).max(start);
    (from, (start as i64 + length as i64 - from as i64).max(0) as u32)
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::vec::Vec;

    #[test]
    fn neighboring_cells_meet_and_hit_only_their_own_pixels() {
        for percent in (100..=300).step_by(25) {
            for i in -240..=240 {
                let (x, w) = span(i, 1, percent);
                assert!(w >= 1);
                assert_eq!(x + w as i32, edge(i + 1, percent));
                assert_eq!(logical_edge(x, percent), i);
                for p in x..x + w as i32 {
                    assert_eq!(pixel(p, percent), i);
                }
                assert_eq!(pixel(x - 1, percent), i - 1);
            }
        }
    }

    #[test]
    fn contiguous_tiles_cover_the_surface_at_desktop_resolutions() {
        for percent in (100..=300).step_by(25) {
            for width in [1024, 1920, 2560, 3440, 3840, 5120, 7680] {
                let logical = logical_size(width, percent);
                let mut accumulated = 0;
                for x in (0..logical).step_by(37) {
                    let (left, count) = span(x as i32, 37.min(logical - x), percent);
                    assert_eq!(left as u32, accumulated);
                    accumulated += count;
                }
                assert_eq!(accumulated, scale_size(logical, percent));
            }
        }
    }

    #[test]
    fn damage_and_offscreen_edges() {
        assert_eq!(clip(-3, 5, 800, 125), (0, 3));
        assert_eq!(clip(-5, 2, 800, 150), (0, 0));
        assert_eq!(clip(3, 2, 5, 150), (5, 0));
        assert_eq!(span(1, 1, 125), (1, 2));
        assert_eq!(logical_size(100, 0), 100);
        assert_eq!(logical_edge(-10, 0), -10);
        assert_eq!(pixel(-1, 0), -1);
        assert_eq!(edge(-1, 100), -1);
        assert_eq!(edge(-1, 150), -2);
        assert_eq!(edge(i32::MIN, 300), i32::MIN);
        assert_eq!(scale_size(u32::MAX, 300), u32::MAX);
        assert_eq!(pixel(-1, 300), -1);
    }

    #[test]
    fn scrolling_leaves_no_old_rows_behind() {
        for percent in [100, 125, 150, 175, 200, 250, 300] {
            for limit in 90..=97u32 {
                let start = 7;
                let length = logical_size(limit, percent) - start as u32;
                let row = |p: i32, at: i32| pixel(p, percent) + at;
                let (top, shown) = clip(start, length, limit, percent);
                let rows = top..top + shown as i32;
                let mut at = 0;
                let mut seen: Vec<i32> = (0..limit as i32).map(|p| row(p, at)).collect();
                for delta in [4, 8, 4, -8, 4, -4, 12] {
                    if delta * percent as i32 % 100 != 0 { continue; }
                    let moved = delta * percent as i32 / 100;
                    let old = seen.clone();
                    for p in rows.clone().filter(|p| rows.contains(&(p + moved))) {
                        seen[p as usize] = old[(p + moved) as usize];
                    }
                    at += delta;
                    let (y, h) = exposed(start, length, limit, delta, percent);
                    let (y, h) = clip(y, h, limit, percent);
                    for p in y..y + h as i32 { seen[p as usize] = row(p, at); }
                    for p in rows.clone() {
                        assert_eq!(seen[p as usize], row(p, at), "{percent} % of {limit}, row {p}");
                    }
                }
            }
        }
    }
}
