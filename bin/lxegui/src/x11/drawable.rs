//! CPU backing stores for one top-level X11 window, its children and pixmaps.
//! Children are composited only when presenting, so moving a child does not
//! destroy the pixels in its parent.
use super::protocol::{coord, id, word};
use alloc::{collections::BTreeMap, vec, vec::Vec};
type Result<T> = core::result::Result<T, &'static str>;

pub(super) fn value(mask: u32, data: &[u8], bit: u32) -> Result<Option<u32>> {
    if data.len() < 4 * mask.count_ones() as usize {
        return Err("short attribute list");
    }
    Ok((mask & bit != 0).then(|| id(data, 4 * (mask & (bit - 1)).count_ones() as usize)))
}

struct Tile {
    pixels: Vec<u32>,
    width: usize,
}

pub(super) struct Surface {
    pub parent: u32,
    pub w: u16,
    pub h: u16,
    pub x: i32,
    pub y: i32,
    pub pixels: Vec<u32>,
    pub bg: u32,
    tile: Option<Tile>,
    pub events: u32,
    pub mapped: bool,
}

impl Surface {
    fn attributes(&mut self, mask: u32, data: &[u8], tile: Option<Tile>) -> Result<()> {
        if mask & 3 != 0 {
            self.tile = tile;
        }
        if let Some(bg) = value(mask, data, 2)? {
            self.bg = bg | 0xff000000;
        }
        if let Some(events) = value(mask, data, 1 << 11)? {
            self.events = events;
        }
        Ok(())
    }
    pub fn rect(&mut self, x: i32, y: i32, w: u16, h: u16, color: u32) {
        let start = x.max(0).min(self.w as i32) as usize;
        let end = (x + w as i32).max(0).min(self.w as i32) as usize;
        for row in y.max(0)..(y + h as i32).min(self.h as i32) {
            let at = row as usize * self.w as usize;
            self.pixels[at + start..at + end].fill(color);
        }
    }
    pub fn clear(&mut self, x: i32, y: i32, w: u16, h: u16) {
        let Some(tile) = &self.tile else {
            return self.rect(x, y, w, h, self.bg);
        };
        let start = x.max(0).min(self.w as i32) as usize;
        let end = (x + w as i32).max(0).min(self.w as i32) as usize;
        for row in y.max(0)..(y + h as i32).min(self.h as i32) {
            let at = row as usize * self.w as usize;
            let source = (row as usize * tile.width) % tile.pixels.len();
            let mut pos = start;
            while pos < end {
                let col = pos % tile.width;
                let n = (tile.width - col).min(end - pos);
                self.pixels[at + pos..at + pos + n]
                    .copy_from_slice(&tile.pixels[source + col..source + col + n]);
                pos += n;
            }
        }
    }
    pub fn put_image(&mut self, b: &[u8]) -> Result<()> {
        let (w, h) = (word(b, 12) as usize, word(b, 14) as usize);
        let (dx, dy) = (coord(b, 16), coord(b, 18));
        if b[1] != 2 || b[20] != 0 || b[21] != 24 || b.len() != 24 + 4 * w * h {
            return Err("unsupported image format");
        }
        let x1 = (-dx).max(0) as usize;
        let x2 = w.min((self.w as i32 - dx).max(0) as usize);
        if x1 >= x2 {
            return Ok(());
        }
        let count = x2 - x1;
        for y in (-dy).max(0) as usize..h.min((self.h as i32 - dy).max(0) as usize) {
            let off = (dy + y as i32) as usize * self.w as usize + (dx + x1 as i32) as usize;
            let src = 24 + (y * w + x1) * 4;
            let row = b[src..src + count * 4].chunks_exact(4);
            for (dst, pixel) in self.pixels[off..off + count].iter_mut().zip(row) {
                *dst = id(pixel, 0) | 0xff00_0000;
            }
        }
        Ok(())
    }
}
#[derive(Default)]
pub(super) struct Drawables {
    pub surfaces: BTreeMap<u32, Surface>,
    /// Toolkits create hidden leader/selection windows before the visible one.
    pub roots: Vec<u32>,
    pub top: u32,
    pub children: Vec<u32>,
}
impl Drawables {
    fn available(&self) -> usize {
        let used = self
            .surfaces
            .values()
            .map(|s| s.pixels.len() + s.tile.as_ref().map_or(0, |t| t.pixels.len()))
            .sum::<usize>();
        (16 * 1024 * 1024usize).saturating_sub(used)
    }

    // Snapshot when bound. X11 retains a window's background after FreePixmap.
    fn background(&self, mask: u32, data: &[u8], available: usize) -> Result<Option<Tile>> {
        let Some(xid) = value(mask, data, 1)? else {
            return Ok(None);
        };
        if xid == 0 || mask & 2 != 0 {
            return Ok(None);
        }
        let s = self.get(xid)?;
        if s.parent != 0 || s.pixels.len() > available {
            return Err("invalid or oversized background pixmap");
        }
        Ok(Some(Tile {
            pixels: s.pixels.clone(),
            width: s.w as usize,
        }))
    }

    pub fn attributes(&mut self, xid: u32, mask: u32, data: &[u8]) -> Result<()> {
        let tile = self.background(mask, data, self.available())?;
        self.get_mut(xid)?.attributes(mask, data, tile)
    }

    pub fn create(&mut self, b: &[u8]) -> Result<()> {
        let pixmap = b[0] == 53;
        let xid = id(b, 4);
        let parent = if pixmap { 0 } else { id(b, 8) };
        let (x, y, w, h) = if pixmap {
            (0, 0, word(b, 12), word(b, 14))
        } else {
            (coord(b, 12), coord(b, 14), word(b, 16), word(b, 18))
        };
        if xid <= 3
            || self.surfaces.contains_key(&xid)
            || self.surfaces.len() >= 128
            || w == 0
            || h == 0
            || w > 4096
            || h > 4096
            || (!pixmap && parent != 1 && !self.roots.contains(&parent))
        {
            return Err("invalid or unsupported X11 drawable");
        }
        let count = w as usize * h as usize;
        let available = self.available();
        if count > available {
            return Err("X11 drawable memory exhausted");
        }
        let mut s = Surface {
            parent,
            w,
            h,
            x,
            y,
            pixels: Vec::new(),
            bg: 0xff000000,
            tile: None,
            events: 0,
            mapped: false,
        };
        if !pixmap {
            let tile = self.background(id(b, 28), &b[32..], available - count)?;
            s.attributes(id(b, 28), &b[32..], tile)?;
            if parent == 1 {
                self.roots.push(xid);
                if self.top == 0 {
                    self.top = xid;
                }
            } else if parent == self.top {
                self.children.push(xid);
            }
        }
        s.pixels = vec![s.bg; count];
        self.surfaces.insert(xid, s);
        Ok(())
    }
    pub fn get(&self, window: u32) -> Result<&Surface> {
        self.surfaces.get(&window).ok_or("missing drawable")
    }
    pub fn get_mut(&mut self, window: u32) -> Result<&mut Surface> {
        self.surfaces.get_mut(&window).ok_or("missing drawable")
    }
    /// Rebuild the backing store using the new row stride. Preserve
    /// overlapping pixels and initialize newly exposed areas to the background.
    pub fn resize(&mut self, xid: u32, width: u32, height: u32) -> Result<()> {
        if width == 0 || height == 0 || width > 4096 || height > 4096 {
            return Err("invalid X11 window dimensions");
        }
        let count = width as usize * height as usize;
        let free = self.available();
        let s = self.get_mut(xid)?;
        if count > free + s.pixels.len() {
            return Err("X11 drawable memory exhausted");
        }
        let (old_w, old_h) = (s.w as usize, s.h as usize);
        let old = core::mem::replace(&mut s.pixels, vec![s.bg; count]);
        s.w = width as u16;
        s.h = height as u16;
        if s.tile.is_some() {
            s.clear(0, 0, s.w, s.h);
        }
        let cols = old_w.min(width as usize);
        for row in 0..old_h.min(height as usize) {
            let from = row * old_w;
            let to = row * width as usize;
            s.pixels[to..to + cols].copy_from_slice(&old[from..from + cols]);
        }
        Ok(())
    }

    pub fn select_top(&mut self, window: u32) {
        if self.top != window && self.roots.contains(&window) {
            self.top = window;
            self.children = self
                .surfaces
                .iter()
                .filter_map(|(&xid, s)| (s.parent == window).then_some(xid))
                .collect();
        }
    }

    pub fn remove(&mut self, window: u32) {
        if self.roots.contains(&window) {
            self.roots.retain(|&id| id != window);
            self.surfaces.retain(|_, s| s.parent != window);
            if self.top == window {
                self.top = 0;
                self.children.clear();
                if let Some(&next) = self.roots.first() {
                    self.select_top(next);
                }
            }
        }
        self.children.retain(|&child| child != window);
        self.surfaces.remove(&window);
    }

    fn origin(&self, window: u32) -> Result<(i32, i32)> {
        if window == 1 {
            return Ok((0, 0));
        }
        let s = self.get(window)?;
        if s.parent == 0 {
            return Err("cannot translate pixmap coordinates");
        }
        if s.parent == 1 {
            return Ok((s.x, s.y));
        }
        let top = self.get(s.parent)?;
        Ok((top.x + s.x, top.y + s.y))
    }
    pub fn translate(&self, from: u32, to: u32, x: i32, y: i32) -> Result<(u32, i32, i32)> {
        let (sx, sy) = self.origin(from)?;
        let (dx, dy) = self.origin(to)?;
        let (x, y) = (x + sx - dx, y + sy - dy);
        let children = if to == 1 {
            self.roots.as_slice()
        } else if to == self.top {
            self.children.as_slice()
        } else {
            &[]
        };
        let child = children
            .iter()
            .copied()
            .rev()
            .find(|i| {
                self.surfaces.get(i).is_some_and(|s| {
                    s.mapped && x >= s.x && y >= s.y && x < s.x + s.w as i32 && y < s.y + s.h as i32
                })
            })
            .unwrap_or(0);
        Ok((child, x, y))
    }

    /// Core GetImage for direct GLX front-buffer reads. Stream ZPixmap
    /// rows in bounded batches even when the request covers a large surface.
    pub fn get_image(
        &self,
        seq: u16,
        b: &[u8],
        scratch: &mut Vec<u32>,
        mut emit: impl FnMut(&[u8]) -> Result<()>,
    ) -> Result<()> {
        use super::protocol::{error, put16, put32};
        if b.len() != 20 {
            return emit(&error(seq, 16, 73, 0));
        }
        let xid = id(b, 4);
        let Ok(s) = self.get(xid) else {
            return emit(&error(seq, 9, 73, xid));
        };
        if b[1] != 2 {
            return emit(&error(seq, if b[1] == 1 { 8 } else { 2 }, 73, b[1] as u32));
        }
        let (x, y) = (coord(b, 8), coord(b, 10));
        let (w, h) = (word(b, 12) as usize, word(b, 14) as usize);
        if x < 0
            || y < 0
            || w == 0
            || h == 0
            || x as usize + w > s.w as usize
            || y as usize + h > s.h as usize
        {
            return emit(&error(seq, 8, 73, xid));
        }
        let mut header = [0; 32];
        header[0] = 1;
        header[1] = 24;
        put16(&mut header, 2, seq);
        put32(&mut header, 4, (w * h) as u32);
        if s.parent != 0 {
            put32(&mut header, 8, super::VISUAL);
        }
        emit(&header)?;
        let mask = id(b, 16) & 0x00ff_ffff;
        let pixels = if xid == self.top {
            self.compose(scratch).unwrap_or(&s.pixels)
        } else {
            &s.pixels
        };
        let mut data = Vec::with_capacity((4 * w * h).min(65536));
        for row in y as usize..y as usize + h {
            let start = row * s.w as usize + x as usize;
            if data.len() + 4 * w > 65536 {
                emit(&data)?;
                data.clear();
            }
            for pixel in &pixels[start..start + w] {
                data.extend_from_slice(&(pixel & mask).to_le_bytes());
            }
        }
        emit(&data)
    }

    pub fn compose<'a>(&'a self, buffer: &'a mut Vec<u32>) -> Option<&'a [u32]> {
        let top = self.surfaces.get(&self.top)?;
        if self.children.is_empty() {
            return Some(&top.pixels);
        }
        buffer.clone_from(&top.pixels);
        for id in &self.children {
            let s = self.surfaces.get(id)?;
            if !s.mapped {
                continue;
            }
            let x = s.x.max(0);
            let end = (s.x + s.w as i32).min(top.w as i32);
            if x >= end {
                continue;
            }
            let count = (end - x) as usize;
            for y in s.y.max(0)..(s.y + s.h as i32).min(top.h as i32) {
                let to = y as usize * top.w as usize + x as usize;
                let from = (y - s.y) as usize * s.w as usize + (x - s.x) as usize;
                buffer[to..to + count].copy_from_slice(&s.pixels[from..from + count]);
            }
        }
        Some(buffer)
    }
}
