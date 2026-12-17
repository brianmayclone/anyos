//! Exact comparison of 32x32 pixel tiles. Scan contiguous lines so idle
//! rows cost one comparison and the working set stays in the CPU cache.
use super::{alloc::vec::Vec, Result};

const TILE: usize = 32;
const MAX_COLS: usize = 8192 / TILE;

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Rect {
    pub x: u16,
    pub y: u16,
    pub w: u16,
    pub h: u16,
}

pub(super) fn changed(old: &[u32], new: &[u32], width: usize, out: &mut Vec<Rect>) -> Result<()> {
    let height = new.len() / width;
    let cols = width.div_ceil(TILE);
    let mut above = [usize::MAX; MAX_COLS];
    for y in (0..height).step_by(TILE) {
        let bottom = (y + TILE).min(height);
        let mut dirty = [false; MAX_COLS];
        let mut any = false;
        for row in y..bottom {
            let at = row * width;
            let a = &old[at..at + width];
            let b = &new[at..at + width];
            if a == b {
                continue;
            }
            any = true;
            for (i, flag) in dirty[..cols].iter_mut().enumerate() {
                let x = i * TILE;
                let end = (x + TILE).min(width);
                if !*flag && a[x..end] != b[x..end] {
                    *flag = true;
                }
            }
        }
        if !any {
            continue;
        }

        let mut col = 0;
        while col < cols {
            if !dirty[col] {
                col += 1;
                continue;
            }
            let start = col;
            while col < cols && dirty[col] {
                col += 1;
            }
            let left = start * TILE;
            let w = ((col * TILE).min(width) - left) as u16;
            let h = (bottom - y) as u16;
            // Merge only adjacent equal runs. Never transmit a clean gap
            // just because two changes share a bounding box.
            if let Some(r) = out.get_mut(above[start]) {
                if r.w == w && r.y + r.h == y as u16 {
                    r.h += h;
                    continue;
                }
            }
            above[start] = out.len();
            out.try_reserve(1)
                .map_err(|_| "no memory for desktop damage")?;
            out.push(Rect {
                x: left as u16,
                y: y as u16,
                w,
                h,
            });
        }
    }
    Ok(())
}
