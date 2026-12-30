//! CPU backing stores for one top-level X11 window, its children and pixmaps.
//! Children are composited only when presenting, so moving a child does not
//! destroy the pixels in its parent.
use super::protocol::{coord, fonts, id, word, DEFAULT_COLORMAP};
use alloc::{collections::BTreeMap, rc::Rc, vec, vec::Vec};
use core::cell::RefCell;
#[path = "angle.rs"]
mod angle;
#[path = "dashes.rs"]
mod dashes;
#[path = "shape.rs"]
pub(super) mod shape;
#[path = "mirror.rs"]
mod mirror;

type Result<T> = core::result::Result<T, &'static str>;

pub(super) fn value(mask: u32, data: &[u8], bit: u32) -> Result<Option<u32>> {
    if data.len() < 4 * mask.count_ones() as usize {
        return Err("short attribute list");
    }
    Ok((mask & bit != 0).then(|| id(data, 4 * (mask & (bit - 1)).count_ones() as usize)))
}

#[derive(Clone, Copy)]
struct Rect {
    x: i32,
    y: i32,
    right: i32,
    bottom: i32,
}

impl Rect {
    fn new(x: i32, y: i32, w: u16, h: u16) -> Self {
        Self {
            x,
            y,
            right: x + w as i32,
            bottom: y + h as i32,
        }
    }

    fn intersect(self, other: Self) -> Option<Self> {
        let r = Self {
            x: self.x.max(other.x),
            y: self.y.max(other.y),
            right: self.right.min(other.right),
            bottom: self.bottom.min(other.bottom),
        };
        (r.x < r.right && r.y < r.bottom).then_some(r)
    }
}

/// GTK double-buffers into pixmaps and copies only damaged rectangles.
pub(super) struct GraphicsContext {
    dashes: dashes::Dashes,
    pub color: u32,
    background: u32,
    alpha_mask: u32,
    function: u8,
    planes: u32,
    depth_mask: u32,
    pub exposures: bool,
    winding: bool,
    chord: bool,
    origin: (i32, i32),
    clips: Option<Vec<Rect>>,
    /// FillSolid, FillTiled, FillStippled or FillOpaqueStippled.
    fill_style: u8,
    tile: u32,
    stipple: u32,
    pattern_origin: (i32, i32),
    /// The pixmap as it was when the current request started.
    pattern: RefCell<Option<Pattern>>,
}

struct Pattern {
    pixels: Vec<u32>,
    w: i32,
    h: i32,
}

impl Default for GraphicsContext {
    fn default() -> Self {
        Self::for_depth(24)
    }
}

fn alpha_mask(depth: u8) -> u32 {
    if depth == 32 { 0 } else { 0xff00_0000 }
}

impl GraphicsContext {
    pub fn for_depth(depth: u8) -> Self {
        Self {
            dashes: Default::default(),
            color: alpha_mask(depth),
            background: 1 | alpha_mask(depth),
            alpha_mask: alpha_mask(depth),
            function: 3, // GXcopy
            planes: u32::MAX,
            depth_mask: if depth == 1 { 1 } else { !alpha_mask(depth) },
            exposures: true,
            winding: false,
            chord: false,
            origin: (0, 0),
            clips: None,
            fill_style: 0,
            tile: 0,
            stipple: 0,
            pattern_origin: (0, 0),
            pattern: RefCell::new(None),
        }
    }

    pub fn change(&mut self, mask: u32, values: &[u8]) -> core::result::Result<(), (u8, u32)> {
        if values.len() != 4 * mask.count_ones() as usize {
            return Err((16, 0)); // BadLength
        }
        let field = |bit| value(mask, values, bit).ok().flatten();
        for (bit, max) in [(1, 15), (1 << 8, 3), (1 << 22, 1)] {
            if let Some(bad) = field(bit).filter(|v| *v > max) {
                return Err((2, bad)); // BadValue
            }
        }
        self.dashes.change(field).map_err(|bad| (2, bad))?;
        if let Some(function) = field(1) {
            self.function = function as u8;
        }
        if let Some(planes) = field(2) {
            self.planes = planes;
        }
        if let Some(color) = field(4) {
            self.color = color | self.alpha_mask;
        }
        if let Some(bg) = field(8) {
            self.background = bg | self.alpha_mask;
        }
        if let Some(rule) = field(1 << 9) {
            self.winding = rule != 0;
        }
        if let Some(mode) = field(1 << 22) {
            self.chord = mode == 0;
        }
        if let Some(exposures) = field(1 << 16) {
            self.exposures = exposures != 0;
        }
        if let Some(style) = field(1 << 8) {
            self.fill_style = style as u8;
        }
        if let Some(tile) = field(1 << 10) {
            self.tile = tile;
        }
        if let Some(stipple) = field(1 << 11) {
            self.stipple = stipple;
        }
        if let Some(x) = field(1 << 12) {
            self.pattern_origin.0 = x as i16 as i32;
        }
        if let Some(y) = field(1 << 13) {
            self.pattern_origin.1 = y as i16 as i32;
        }
        if let Some(x) = field(1 << 17) {
            self.origin.0 = x as i16 as i32;
        }
        if let Some(y) = field(1 << 18) {
            self.origin.1 = y as i16 as i32;
        }
        if field(1 << 19) == Some(0) {
            self.clips = None;
        }
        Ok(())
    }

    pub fn copy_from(&mut self, other: &Self, mask: u32) {
        self.dashes.copy_from(&other.dashes, mask);
        if mask & 1 != 0 {
            self.function = other.function;
        }
        if mask & 2 != 0 {
            self.planes = other.planes;
        }
        if mask & 4 != 0 {
            self.color = other.color;
        }
        if mask & 8 != 0 {
            self.background = other.background;
        }
        if mask & (1 << 9) != 0 {
            self.winding = other.winding;
        }
        if mask & (1 << 22) != 0 {
            self.chord = other.chord;
        }
        if mask & (1 << 16) != 0 {
            self.exposures = other.exposures;
        }
        if mask & (1 << 8) != 0 {
            self.fill_style = other.fill_style;
        }
        if mask & (1 << 10) != 0 {
            self.tile = other.tile;
        }
        if mask & (1 << 11) != 0 {
            self.stipple = other.stipple;
        }
        if mask & (1 << 12) != 0 {
            self.pattern_origin.0 = other.pattern_origin.0;
        }
        if mask & (1 << 13) != 0 {
            self.pattern_origin.1 = other.pattern_origin.1;
        }
        if mask & (1 << 17) != 0 {
            self.origin.0 = other.origin.0;
        }
        if mask & (1 << 18) != 0 {
            self.origin.1 = other.origin.1;
        }
        if mask & (1 << 19) != 0 {
            self.clips.clone_from(&other.clips);
        }
    }

    pub fn set_clip(&mut self, b: &[u8]) -> Result<()> {
        if b.len() < 12 || (b.len() - 12) % 8 != 0 || b.len() > 12 + 4096 * 8 {
            return Err("invalid clip rectangle list");
        }
        self.origin = (coord(b, 8), coord(b, 10));
        self.clips = Some(
            b[12..]
                .chunks_exact(8)
                .map(|r| Rect::new(coord(r, 0), coord(r, 2), word(r, 4), word(r, 6)))
                .collect(),
        );
        Ok(())
    }

    fn clipped(&self, area: Rect, mut paint: impl FnMut(Rect)) {
        let Some(clips) = &self.clips else {
            return paint(area);
        };
        let (x, y) = self.origin;
        for clip in clips {
            let translated = Rect {
                x: x + clip.x,
                y: y + clip.y,
                right: x + clip.right,
                bottom: y + clip.bottom,
            };
            if let Some(r) = area.intersect(translated) {
                paint(r);
            }
        }
    }

    /// Draw on the backing store, including child windows and pixmaps.
    /// ImageText fills the background, PolyText preserves it.
    pub fn text(
        &self,
        dest: &mut Surface,
        b: &[u8],
        valid_font: impl Fn(u32) -> bool,
        mut render: impl FnMut(char, &mut [u32]),
    ) -> core::result::Result<(), (u8, u32)> {
        use fonts::{ASCII, ASCENT, HEIGHT, WIDTH};
        let top = coord(b, 14) - ASCENT;
        let bounds = Rect::new(0, 0, dest.w, dest.h);
        let mut cell = [0u32; (WIDTH * HEIGHT) as usize];
        fonts::text(b, valid_font, |x, ch| {
            let Some(area) = Rect::new(x, top, WIDTH as u16, HEIGHT as u16).intersect(bounds) else {
                return;
            };
            let ascii = (' '..='~').contains(&ch);
            if !ascii {
                cell.fill(0);
                render(ch, &mut cell);
            }
            self.clipped(area, |r| {
                for py in r.y..r.bottom {
                    let row = (py - top) as usize;
                    for px in r.x..r.right {
                        let col = (px - x) as usize;
                        let ink = if ascii {
                            ASCII[(ch as usize - 32) * HEIGHT as usize + row] & (0x80 >> col) != 0
                        } else {
                            cell[row * WIDTH as usize + col] & 0x00ff_ffff != 0
                        };
                        let at = py as usize * dest.w as usize + px as usize;
                        if ink {
                            dest.pixels[at] = if b[0] >= 76 {
                                self.color // ImageText always uses GXcopy.
                            } else {
                                self.pixel(self.color, dest.pixels[at])
                            };
                        } else if b[0] >= 76 {
                            dest.pixels[at] = self.background;
                        }
                    }
                }
            });
        })
    }

    #[inline]
    fn plain_copy(&self) -> bool {
        self.function == 3 && self.planes & self.depth_mask == self.depth_mask
    }

    /// Core X11 raster functions operate on the drawable planes only.
    /// The high byte of a depth-24 surface is storage, not an alpha plane.
    #[inline]
    fn pixel(&self, src: u32, dst: u32) -> u32 {
        let result = match self.function {
            0 => 0,
            1 => src & dst,
            2 => src & !dst,
            3 => src,
            4 => !src & dst,
            5 => dst,
            6 => src ^ dst,
            7 => src | dst,
            8 => !(src | dst),
            9 => !(src ^ dst),
            10 => !dst,
            11 => src | !dst,
            12 => !src,
            13 => !src | dst,
            14 => !(src & dst),
            _ => u32::MAX,
        };
        let mask = self.planes & self.depth_mask;
        (result & mask) | (dst & !mask) | self.alpha_mask
    }

    fn fill_area(&self, dest: &mut Surface, area: Rect) {
        let Some(area) = area.intersect(Rect::new(0, 0, dest.w, dest.h)) else { return };
        let pattern = self.pattern.borrow();
        self.clipped(area, |r| {
            if let Some(pattern) = &*pattern {
                for y in r.y..r.bottom {
                    let line = (y - self.pattern_origin.1).rem_euclid(pattern.h) * pattern.w;
                    for x in r.x..r.right {
                        let ink = pattern.pixels[(line + (x - self.pattern_origin.0).rem_euclid(pattern.w)) as usize];
                        let color = match self.fill_style {
                            1 => ink,
                            _ if ink & 1 != 0 => self.color,
                            3 => self.background,
                            _ => continue,
                        };
                        let dst = &mut dest.pixels[y as usize * dest.w as usize + x as usize];
                        *dst = self.pixel(color, *dst);
                    }
                }
                return;
            }
            if self.plain_copy() {
                dest.rect(r.x, r.y, (r.right - r.x) as u16, (r.bottom - r.y) as u16, self.color);
                return;
            }
            for y in r.y..r.bottom {
                let row = y as usize * dest.w as usize;
                for dst in &mut dest.pixels[row + r.x as usize..row + r.right as usize] {
                    *dst = self.pixel(self.color, *dst);
                }
            }
        });
    }

    pub fn fill(&self, dest: &mut Surface, rect: &[u8]) {
        let area = Rect::new(coord(rect, 0), coord(rect, 2), word(rect, 4), word(rect, 6));
        self.fill_area(dest, area);
    }
}

struct Tile {
    pixels: Vec<u32>,
    width: usize,
}

pub(super) struct Surface {
    pub parent: u32,
    children: Vec<u32>,
    pub depth: u8,
    pub w: u16,
    pub h: u16,
    pub x: i32,
    pub y: i32,
    pub pixels: Vec<u32>,
    pub bg: u32,
    tile: Option<Rc<Tile>>,
    parent_relative: bool,
    pub events: u32,
    pub mapped: bool,
    pub override_redirect: bool,
    pub colormap: u32,
}

impl Surface {
    fn attributes(&mut self, mask: u32, data: &[u8], tile: Option<Rc<Tile>>) -> Result<()> {
        if mask & 3 != 0 {
            self.parent_relative = mask & 2 == 0 && value(mask, data, 1)? == Some(1);
            self.tile = tile;
        }
        if let Some(bg) = value(mask, data, 2)? {
            self.bg = bg | alpha_mask(self.depth);
        }
        if let Some(flag) = value(mask, data, 1 << 9)? {
            self.override_redirect = flag != 0;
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
    fn clear_tile(&mut self, x: i32, y: i32, w: u16, h: u16, tile: &Tile, origin: (i32, i32)) {
        let start = x.max(0).min(self.w as i32) as usize;
        let end = (x + w as i32).max(0).min(self.w as i32) as usize;
        let height = (tile.pixels.len() / tile.width) as i32;
        for row in y.max(0)..(y + h as i32).min(self.h as i32) {
            let at = row as usize * self.w as usize;
            let source = (row + origin.1).rem_euclid(height) as usize * tile.width;
            let mut pos = start;
            while pos < end {
                let col = (pos as i32 + origin.0).rem_euclid(tile.width as i32) as usize;
                let n = (tile.width - col).min(end - pos);
                self.pixels[at + pos..at + pos + n]
                    .copy_from_slice(&tile.pixels[source + col..source + col + n]);
                pos += n;
            }
        }
    }
    fn point(&mut self, x: i32, y: i32, color: u32, gc: &GraphicsContext) {
        gc.clipped(Rect::new(x, y, 1, 1), |_| {
            let pixel = &mut self.pixels[y as usize * self.w as usize + x as usize];
            *pixel = if gc.plain_copy() { color } else { gc.pixel(color, *pixel) };
        });
    }

    /// Zero-width PolySegment (including the last pixel).
    pub fn segment(&mut self, seg: &[u8], gc: &GraphicsContext) {
        self.line(
            (coord(seg, 0), coord(seg, 2)),
            (coord(seg, 4), coord(seg, 6)),
            gc, 0, true,
        );
    }

    fn line(&mut self, (mut x, mut y): (i32, i32), (tx, ty): (i32, i32),
            gc: &GraphicsContext, mut distance: u64, last: bool) {
        if x.max(tx) < 0
            || y.max(ty) < 0
            || x.min(tx) >= self.w as i32
            || y.min(ty) >= self.h as i32
        {
            return;
        }
        let (dx, dy) = ((tx - x).abs(), -(ty - y).abs());
        let (sx, sy) = ((tx - x).signum(), (ty - y).signum());
        let mut err = dx + dy;
        loop {
            let end = (x, y) == (tx, ty);
            if end && !last { break; }
            if x >= 0 && y >= 0 && x < self.w as i32 && y < self.h as i32 {
                if let Some(color) = gc.dashes.color(distance, gc) {
                    self.point(x, y, color, gc);
                }
            }
            if end { break; }
            distance += 1;
            let twice = err * 2;
            if twice >= dy {
                err += dy;
                x += sx;
            }
            if twice <= dx {
                err += dx;
                y += sy;
            }
        }
    }

    // Test pixels in unit-circle space. Flip the Y axis because X11
    // measures positive angles counterclockwise from three o'clock.
    fn arc(&mut self, a: &[u8], fill: bool, gc: &GraphicsContext) {
        let (x, y) = (coord(a, 0), coord(a, 2));
        let (w, h) = (word(a, 4), word(a, 6));
        let mut start = coord(a, 8);
        let mut span = coord(a, 10).clamp(-360 * 64, 360 * 64);
        if w == 0 || h == 0 || span == 0 { return; }
        if span < 0 {
            start += span;
            span = -span;
        }
        let bounds = Rect { x, y, right: x + i32::from(w) + 1, bottom: y + i32::from(h) + 1 };
        let Some(area) = bounds.intersect(Rect::new(0, 0, self.w, self.h)) else { return };
        let (sy, sx) = angle::sin_cos(start as f64 / 64.);
        let (ey, ex) = angle::sin_cos((start + span) as f64 / 64.);
        let (ix, iy) = (2. / w as f64, 2. / h as f64);
        let full = span == 360 * 64;
        gc.clipped(area, |clip| {
            for py in clip.y..clip.bottom {
                let v = 1. - (py - y) as f64 * iy;
                for px in clip.x..clip.right {
                    let u = (px - x) as f64 * ix - 1.;
                    let d = u * u + v * v - 1.;
                    if fill {
                        if d > 0. || (d == 0. && (v < 0. || (v == 0. && u > 0.))) { continue; }
                    } else {
                        // One-pixel outline. Rasterize each pixel at most
                        // once so XOR and other non-copy operations work.
                        let (gx, gy) = (u * ix, v * iy);
                        if d * d > gx * gx + gy * gy { continue; }
                    }
                    if !full {
                        let after = sx * v >= sy * u;
                        let before = u * ey >= v * ex;
                        let inside = if fill && gc.chord {
                            (ex - sx) * (v - sy) <= (ey - sy) * (u - sx)
                        } else if span <= 180 * 64 {
                            after && before
                        } else {
                            after || before
                        };
                        if !inside { continue; }
                    }
                    let pixel = &mut self.pixels[py as usize * self.w as usize + px as usize];
                    *pixel = gc.pixel(gc.color, *pixel);
                }
            }
        });
    }

    pub fn geometry(&mut self, b: &[u8], gc: &GraphicsContext) -> Result<()> {
        if b.len() < 12 {
            return Err("short geometry request");
        }
        let (start, mode) = match b[0] {
            64 | 65 => (12, b[1]),
            67 if (b.len() - 12) % 8 == 0 => {
                for r in b[12..].chunks_exact(8) {
                    let (x, y) = (coord(r, 0), coord(r, 2));
                    let right = x + i32::from(word(r, 4));
                    let bottom = y + i32::from(word(r, 6));
                    let (w, h) = (u64::from(x.abs_diff(right)), u64::from(y.abs_diff(bottom)));
                    // Shared vertices must only be combined once for XOR.
                    if x == right || y == bottom {
                        self.line((x, y), (right, bottom), gc, 0, true);
                    } else {
                        self.line((x, y), (right - 1, y), gc, 0, true);
                        self.line((right, y), (right, bottom - 1), gc, w, true);
                        self.line((right, bottom), (x + 1, bottom), gc, w + h, true);
                        self.line((x, bottom), (x, y + 1), gc, 2 * w + h, true);
                    }
                }
                return Ok(());
            }
            68 | 71 if (b.len() - 12) % 12 == 0 => {
                for arc in b[12..].chunks_exact(12) {
                    self.arc(arc, b[0] == 71, gc);
                }
                return Ok(());
            }
            69 if b.len() >= 16 && b[12] <= 2 => (16, b[13]),
            _ => return Err("invalid geometry request"),
        };
        if mode > 1 || (b.len() - start) % 4 != 0 {
            return Err("invalid coordinate mode or point count");
        }
        let mut distance = 0;
        let mut previous = (0, 0);
        let mut points = Vec::new();
        for (i, p) in b[start..].chunks_exact(4).enumerate() {
            let mut point = (coord(p, 0), coord(p, 2));
            if mode == 1 {
                // CoordModePrevious accumulates signed 16-bit coordinates.
                point.0 = (point.0 + previous.0) as i16 as i32;
                point.1 = (point.1 + previous.1) as i16 as i32;
            }
            match b[0] {
                64 if (point.0 as u32) < self.w as u32 && (point.1 as u32) < self.h as u32 => {
                    self.point(point.0, point.1, gc.color, gc);
                }
                65 if i != 0 => {
                    let last = start + (i + 1) * 4 == b.len()
                        && (i == 1 || point != (coord(b, start), coord(b, start + 2)));
                    self.line(previous, point, gc, distance, last);
                    distance += u64::from(previous.0.abs_diff(point.0).max(previous.1.abs_diff(point.1)));
                }
                69 => points.push(point),
                _ => {}
            }
            previous = point;
        }
        if points.len() >= 3 {
            self.fill_polygon(&points, gc);
        }
        Ok(())
    }

    // Scan-convert non-horizontal edges. Include the top endpoint only,
    // so two adjacent edges sharing an endpoint cross a scanline once.
    fn fill_polygon(&mut self, points: &[(i32, i32)], gc: &GraphicsContext) {
        let first = points.iter().map(|p| p.1).min().unwrap().max(0);
        let end = points.iter().map(|p| p.1).max().unwrap().min(self.h as i32);
        let mut edges = Vec::new();
        for y in first..end {
            edges.clear();
            let mut prev = points[points.len() - 1];
            for &p in points {
                let (lo, hi) = if prev.1 < p.1 { (prev, p) } else { (p, prev) };
                if lo.1 <= y && y < hi.1 {
                    let dy = i64::from(hi.1 - lo.1);
                    let dx = i64::from(hi.0 - lo.0) * i64::from(y - lo.1);
                    let x = lo.0 - (-dx).div_euclid(dy) as i32;
                    edges.push((x, if prev.1 < p.1 { 1 } else { -1 }));
                }
                prev = p;
            }
            edges.sort_unstable();
            let mut left = 0;
            let mut winding = 0i32;
            for &(x, step) in &edges {
                if winding == 0 {
                    left = x;
                }
                winding = if gc.winding {
                    winding + step
                } else {
                    winding ^ 1
                };
                if winding == 0 && x > left {
                    gc.fill_area(self, Rect::new(left, y, (x - left) as u16, 1));
                }
            }
        }
    }

    pub fn put_image(&mut self, b: &[u8], gc: &GraphicsContext) -> Result<()> {
        let (w, h) = (word(b, 12), word(b, 14));
        let (dx, dy) = (coord(b, 16), coord(b, 18));
        let pad = b[20] as usize;
        let stride = match (self.depth, b[21], b[1], pad) {
            // XYBitmap sources select GC foreground/background at any
            // destination depth. XYPixmap and ZPixmap must match depth.
            (_, 1, 0, 0..=31) | (1, 1, 1, 0..=31) | (1, 1, 2, 0) => {
                (w as usize + pad).div_ceil(32) * 4
            }
            (24, 24, 2, 0) | (32, 32, 2, 0) => w as usize * 4,
            _ => return Err("unsupported image format"),
        };
        if b.len() != 24 + stride * h as usize {
            return Err("invalid image size");
        }
        let Some(area) = Rect::new(dx, dy, w, h).intersect(Rect::new(0, 0, self.w, self.h)) else {
            return Ok(());
        };
        gc.clipped(area, |r| {
            let count = (r.right - r.x) as usize;
            let x = (r.x - dx) as usize;
            for y in r.y..r.bottom {
                let off = y as usize * self.w as usize + r.x as usize;
                let dst = &mut self.pixels[off..off + count];
                let src = 24 + (y - dy) as usize * stride;
                if b[21] == 1 {
                    for (i, dst) in dst.iter_mut().enumerate() {
                        let bit = x + i + pad;
                        let set = (b[src + bit / 8] >> (bit % 8)) & 1;
                        let value = if b[1] == 0 {
                            if set == 1 {
                                gc.color
                            } else {
                                gc.background
                            }
                        } else {
                            set as u32
                        };
                        *dst = gc.pixel(if self.depth == 1 { value & 1 } else { value }, *dst);
                    }
                } else {
                    let row = b[src + x * 4..src + (x + count) * 4].chunks_exact(4);
                    if gc.plain_copy() && gc.depth_mask == !gc.alpha_mask {
                        // Full-plane GXcopy never needs the old destination.
                        for (dst, pixel) in dst.iter_mut().zip(row) {
                            *dst = id(pixel, 0) | gc.alpha_mask;
                        }
                    } else {
                        for (dst, pixel) in dst.iter_mut().zip(row) {
                            *dst = gc.pixel(id(pixel, 0), *dst);
                        }
                    }
                }
            }
        });
        Ok(())
    }
}
#[derive(Default)]
pub(super) struct Drawables {
    pub surfaces: BTreeMap<u32, Surface>,
    /// Toolkits create hidden leader/selection windows before the visible one.
    pub roots: Vec<u32>,
    pub top: u32,
    pub shapes: shape::Shapes,
}
impl Drawables {
    /// A display whose window manager window exists, but stays unlisted.
    pub fn managed() -> Self {
        Self::unlisted(super::protocol::WM_WINDOW)
    }

    /// One window that exists, but that nobody sees or finds in a list.
    pub fn unlisted(xid: u32) -> Self {
        let mut tree = Self::default();
        tree.surfaces.insert(xid, Surface {
            children: Vec::new(),
            parent: 1,
            depth: 24,
            w: 1,
            h: 1,
            x: -1,
            y: -1,
            pixels: vec![0; 1],
            bg: 0,
            tile: None,
            parent_relative: false,
            events: 0,
            mapped: false,
            override_redirect: true,
            colormap: super::protocol::DEFAULT_COLORMAP,
        });
        tree
    }

    // A client can pipeline CreatePixmap and CreateGC. If the pixmap was
    // rejected, report BadDrawable on this request without closing the display.
    pub fn create_gc(&self, seq: u16, b: &[u8]) -> core::result::Result<GraphicsContext, [u8; 32]> {
        self.create_gc_for(seq, b, |_| None)
    }

    pub fn create_gc_for<'a>(&self, seq: u16, b: &[u8], peer: impl FnOnce(u32) -> Option<&'a Self>)
        -> core::result::Result<GraphicsContext, [u8; 32]>
    {
        use super::protocol::error;
        if b.len() < 16 || b.len() != 16 + 4 * id(b, 12).count_ones() as usize {
            return Err(error(seq, 16, 55, 0));
        }
        let drawable = id(b, 8);
        let depth = if drawable == 1 {
            24
        } else {
            let base = drawable & !super::protocol::RESOURCE_MASK;
            peer(base).unwrap_or(self).get(drawable).map_err(|_| error(seq, 9, 55, drawable))?.depth
        };
        let mut gc = GraphicsContext::for_depth(depth);
        gc.change(id(b, 12), &b[16..]).map_err(|(code, bad)| error(seq, code, 55, bad))?;
        Ok(gc)
    }

    /// Take the tile or stipple of a context for the request that follows.
    /// Clients draw glyph after glyph through one pixmap (Java does).
    pub fn load_pattern(&self, gc: &GraphicsContext) {
        let xid = match gc.fill_style {
            0 => 0,
            1 => gc.tile,
            _ => gc.stipple,
        };
        let source = self.surfaces.get(&xid).filter(|s| {
            xid != 0 && s.parent == 0 && if gc.fill_style == 1 { s.depth != 1 } else { s.depth == 1 }
        });
        *gc.pattern.borrow_mut() = source.map(|s| Pattern { pixels: s.pixels.clone(), w: s.w as i32, h: s.h as i32 });
    }

    pub fn window_depth(&self, b: &[u8]) -> Option<u8> {
        let parent_depth = if id(b, 8) == 1 { 24 } else { self.get(id(b, 8)).ok()?.depth };
        let depth = if b[1] == 0 { parent_depth } else { b[1] };
        let requested = match id(b, 24) {
            0 => super::protocol::visual(parent_depth),
            visual => visual,
        };
        (matches!(depth, 24 | 32) && requested == super::protocol::visual(depth)).then_some(depth)
    }

    pub fn parent_relative_matches(&self, b: &[u8], depth: u8) -> Result<bool> {
        let (offset, parent) = if b[0] == 1 {
            (28, id(b, 8))
        } else {
            (8, self.get(id(b, 4))?.parent)
        };
        let mask = id(b, offset);
        if mask & 3 != 1 || value(mask, &b[offset + 4..], 1)? != Some(1) {
            return Ok(true);
        }
        Ok(if parent == 1 { depth == 24 } else { self.get(parent)?.depth == depth })
    }

    fn available(&self) -> usize {
        let used = self
            .surfaces
            .values()
            .map(|s| s.pixels.len() + s.tile.as_ref().map_or(0, |t| t.pixels.len()))
            .sum::<usize>();
        // Two full 4096-square pixmaps plus a desktop and smaller widgets.
        (40 * 1024 * 1024usize).saturating_sub(used)
    }

    // Snapshot when bound. X11 retains a window's background after FreePixmap.
    fn background(&self, mask: u32, data: &[u8], available: usize) -> Result<Option<Rc<Tile>>> {
        let Some(xid) = value(mask, data, 1)? else {
            return Ok(None);
        };
        // X11 reserves values 0 and 1 for None and ParentRelative.
        if xid <= 1 || mask & 2 != 0 {
            return Ok(None);
        }
        let s = self.get(xid)?;
        if s.parent != 0 || s.pixels.len() > available {
            return Err("invalid or oversized background pixmap");
        }
        Ok(Some(Rc::new(Tile {
            pixels: s.pixels.clone(),
            width: s.w as usize,
        })))
    }

    /// ParentRelative follows changes to the parent and tracks the tile origin
    /// as the child moves. The virtual root has a solid black background.
    pub fn clear(&mut self, xid: u32, x: i32, y: i32, w: u16, h: u16) -> Result<()> {
        let mut source = self.get(xid)?;
        let mut origin = (0, 0);
        while source.parent_relative && source.parent != 1 {
            origin.0 += source.x;
            origin.1 += source.y;
            source = self.get(source.parent)?;
        }
        let bg = if source.parent_relative { alpha_mask(source.depth) } else { source.bg };
        let tile = source.tile.clone();
        let dest = self.get_mut(xid)?;
        if let Some(tile) = tile {
            dest.clear_tile(x, y, w, h, &tile, origin);
        } else {
            dest.rect(x, y, w, h, bg);
        }
        Ok(())
    }

    pub fn attributes(&mut self, xid: u32, mask: u32, data: &[u8]) -> Result<()> {
        let tile = self.background(mask, data, self.available())?;
        if let Some(map) = value(mask, data, 1 << 13)? {
            let map = self.colormap(self.get(xid)?.parent, map);
            self.get_mut(xid)?.colormap = map;
        }
        self.get_mut(xid)?.attributes(mask, data, tile)
    }

    pub(super) fn retire_colormaps(&mut self, retired: impl Fn(u32) -> bool) {
        for surface in self.surfaces.values_mut() {
            if surface.colormap != 0 && retired(surface.colormap) {
                surface.colormap = 0;
            }
        }
    }

    fn colormap(&self, parent: u32, requested: u32) -> u32 {
        if requested != 0 {
            requested
        } else {
            self.surfaces
                .get(&parent)
                .map_or(DEFAULT_COLORMAP, |s| s.colormap)
        }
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
        // A widget toolkit can create hundreds of child windows inside
        // a single native view. Keep the top-level cap and shared pixel
        // budget independent of the child and pixmap quotas.
        let limit = match parent {
            0 => 1024,
            1 => 128,
            _ => 1024,
        };
        let class = |p: u32| p.min(2);
        if xid <= 3 || xid == super::protocol::ARGB_VISUAL
            || self.surfaces.contains_key(&xid)
            || (self.surfaces.len() >= limit
                && self.surfaces.values().filter(|s| class(s.parent) == class(parent)).count() >= limit)
            || w == 0
            || h == 0
            || w > 4096
            || h > 4096
            || (!pixmap && parent != 1 && !self.get(parent).is_ok_and(|s| s.parent != 0))
        {
            return Err("invalid or unsupported X11 drawable");
        }
        let count = w as usize * h as usize;
        let available = self.available();
        if count > available {
            return Err("X11 drawable memory exhausted");
        }
        let depth = if pixmap { b[1] } else { self.window_depth(b).ok_or("invalid visual")? };
        let mut s = Surface {
            children: Vec::new(),
            parent,
            depth,
            w,
            h,
            x,
            y,
            pixels: Vec::new(),
            bg: alpha_mask(depth),
            tile: None,
            parent_relative: false,
            events: 0,
            mapped: false,
            override_redirect: false,
            colormap: 0,
        };
        if !pixmap {
            let requested = value(id(b, 28), &b[32..], 1 << 13)?.unwrap_or(0);
            s.colormap = self.colormap(parent, requested);
            let tile = self.background(id(b, 28), &b[32..], available - count)?;
            s.attributes(id(b, 28), &b[32..], tile)?;
            if parent == 1 {
                self.roots.push(xid);
                if self.top == 0 {
                    self.top = xid;
                }
            } else {
                self.get_mut(parent)?.children.push(xid);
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
        if s.tile.is_some() || s.parent_relative {
            self.clear(xid, 0, 0, width as u16, height as u16)?;
        }
        let s = self.get_mut(xid)?;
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
        }
    }

    pub fn children(&self, window: u32) -> &[u32] {
        if window == 1 { &self.roots } else {
            self.surfaces.get(&window).map_or(&[], |s| s.children.as_slice())
        }
    }

    // The creation path requires an existing parent and a fresh XID. Walk
    // this bounded tree iteratively, even for deeply nested widget windows.
    pub fn descendants(&self, window: u32) -> Vec<u32> {
        let mut ids = self.children(window).to_vec();
        let mut i = 0;
        while i < ids.len() {
            ids.extend_from_slice(self.children(ids[i]));
            i += 1;
        }
        ids
    }

    pub fn belongs(&self, mut window: u32, ancestor: u32) -> bool {
        while window != ancestor {
            let Some(s) = self.surfaces.get(&window) else { return false };
            window = s.parent;
        }
        true
    }

    /// The caller has checked both windows and that they form no loop.
    pub fn reparent(&mut self, window: u32, parent: u32, x: i32, y: i32) {
        let Some(s) = self.surfaces.get_mut(&window) else { return };
        let old = core::mem::replace(&mut s.parent, parent);
        (s.x, s.y) = (x, y);
        if old == 1 {
            self.roots.retain(|&id| id != window);
        } else if let Some(p) = self.surfaces.get_mut(&old) {
            p.children.retain(|&id| id != window);
        }
        if parent == 1 {
            self.roots.push(window);
        } else if let Some(p) = self.surfaces.get_mut(&parent) {
            p.children.push(window);
        }
        if !self.roots.contains(&self.top) {
            self.top = self.roots.first().copied().unwrap_or(0);
        }
    }

    pub fn remove(&mut self, window: u32) {
        let Some(s) = self.surfaces.get(&window) else { return };
        let parent = s.parent;
        if parent == 1 {
            self.roots.retain(|&id| id != window);
            if self.top == window {
                self.top = self.roots.first().copied().unwrap_or(0);
            }
        } else if let Some(p) = self.surfaces.get_mut(&parent) {
            p.children.retain(|&id| id != window);
        }
        for child in self.descendants(window) {
            self.surfaces.remove(&child);
            self.shapes.forget(child);
        }
        self.surfaces.remove(&window);
        self.shapes.forget(window);
    }

    fn origin(&self, mut window: u32) -> Result<(i32, i32)> {
        let (mut x, mut y) = (0, 0);
        while window != 1 {
            let s = self.get(window)?;
            if s.parent == 0 {
                return Err("cannot translate pixmap coordinates");
            }
            x += s.x;
            y += s.y;
            window = s.parent;
        }
        Ok((x, y))
    }
    /// Intersect a confined window with the screen and all ancestors.
    /// No visible interior means the passive grab cannot activate.
    pub fn pointer_bounds(&self, mut window: u32, screen: (u32, u32)) -> Option<(i32, i32, i32, i32)> {
        let (mut l, mut t, mut r, mut b) = (0, 0, screen.0 as i32, screen.1 as i32);
        let (mut x, mut y) = self.origin(window).ok()?;
        while window != 1 {
            let surface = self.get(window).ok()?;
            if !surface.mapped { return None; }
            l = l.max(x);
            t = t.max(y);
            r = r.min(x + surface.w as i32);
            b = b.min(y + surface.h as i32);
            x -= surface.x;
            y -= surface.y;
            window = surface.parent;
        }
        (l < r && t < b).then_some((l, t, r - 1, b - 1))
    }

    /// X11 WarpPointer uses a source rectangle as a condition, and a
    /// destination of None makes the signed offsets relative to the pointer.
    pub fn warp_pointer(
        &self,
        b: &[u8],
        pointer: (i32, i32),
        screen: (u32, u32),
    ) -> core::result::Result<Option<(i32, i32)>, u32> {
        // XIWarpPointer carries FP1616 coordinates. Preserve fractional
        // source bounds, then quantize the destination to a display pixel.
        let (sx0, sy0, width, height, dx, dy) = if b.len() == 36 {
            (id(b, 12) as i32, id(b, 16) as i32, word(b, 20), word(b, 22),
                id(b, 24) as i32 >> 16, id(b, 28) as i32 >> 16)
        } else {
            (coord(b, 12) << 16, coord(b, 14) << 16, word(b, 16), word(b, 18),
                coord(b, 20), coord(b, 22))
        };
        let (src, dst) = (id(b, 4), id(b, 8));
        let (x, y) = if dst == 0 {
            pointer
        } else {
            self.origin(dst).map_err(|_| dst)?
        };
        if src != 0 {
            let (sx, sy) = self.origin(src).map_err(|_| src)?;
            let (w, h) = if src == 1 {
                (screen.0 as i32, screen.1 as i32)
            } else {
                if super::protocol::map_state(self, src) != 2 {
                    return Ok(None);
                }
                let s = self.get(src).map_err(|_| src)?;
                (s.w as i32, s.h as i32)
            };
            let inside = |v, limit, start, size: u16| {
                let delta = (i64::from(v) << 16) - i64::from(start);
                (0..limit).contains(&v) && delta >= 0 && (size == 0 || delta < i64::from(size) << 16)
            };
            if !inside(pointer.0 - sx, w, sx0, width)
                || !inside(pointer.1 - sy, h, sy0, height)
            {
                return Ok(None);
            }
        }
        Ok(Some((
            (x + dx).clamp(0, screen.0.saturating_sub(1) as i32),
            (y + dy).clamp(0, screen.1.saturating_sub(1) as i32),
        )))
    }

    pub fn translate(&self, from: u32, to: u32, x: i32, y: i32) -> Result<(u32, i32, i32)> {
        let (sx, sy) = self.origin(from)?;
        let (dx, dy) = self.origin(to)?;
        let (x, y) = (x + sx - dx, y + sy - dy);
        let children = self.children(to);
        let child = children
            .iter()
            .copied()
            .rev()
            .find(|i| {
                self.surfaces.get(i).is_some_and(|s| {
                    s.mapped && x >= s.x && y >= s.y && x < s.x + s.w as i32 && y < s.y + s.h as i32
                        && self.shapes.hit(*i, x - s.x, y - s.y)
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
        header[1] = s.depth;
        put16(&mut header, 2, seq);
        let words = if s.depth == 1 { w.div_ceil(32) } else { w };
        put32(&mut header, 4, (words * h) as u32);
        if s.parent != 0 {
            put32(&mut header, 8, super::protocol::visual(s.depth));
        }
        emit(&header)?;
        let mask = id(b, 16) & !alpha_mask(s.depth);
        if s.depth == 1 {
            let mut row = alloc::vec![0u8; words * 4];
            for y in y as usize..y as usize + h {
                row.fill(0);
                let start = y * s.w as usize + x as usize;
                for (i, pixel) in s.pixels[start..start + w].iter().enumerate() {
                    row[i / 8] |= ((pixel & mask & 1) as u8) << (i % 8);
                }
                emit(&row)?;
            }
            return Ok(());
        }
        let pixels = if s.parent == 1 {
            self.compose_of(xid, scratch).unwrap_or(&s.pixels)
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

    /// Core CopyArea, with source and destination clipping in destination
    /// coordinates. Snapshot the source for overlapping copies within a window.
    pub fn copy_area(&mut self, b: &[u8], gc: &GraphicsContext) -> Result<()> {
        let (src, dst) = (id(b, 4), id(b, 8));
        let (x, y) = (coord(b, 20), coord(b, 22));
        let (dx, dy) = (coord(b, 16) - x, coord(b, 18) - y);
        let source = self.get(src)?;
        let dest = self.get(dst)?;
        let Some(area) = Rect::new(x, y, word(b, 24), word(b, 26))
            .intersect(Rect::new(0, 0, dest.w, dest.h))
            .and_then(|r| r.intersect(Rect::new(-dx, -dy, source.w, source.h)))
        else {
            return Ok(());
        };
        let copy = |pixels: &[u32], stride: usize, dest: &mut Surface| {
            gc.clipped(area, |r| {
                let width = (r.right - r.x) as usize;
                for row in r.y..r.bottom {
                    let from = (row + dy) as usize * stride + (r.x + dx) as usize;
                    let to = row as usize * dest.w as usize + r.x as usize;
                    let out = &mut dest.pixels[to..to + width];
                    let input = &pixels[from..from + width];
                    if b[0] == 63 {
                        let plane = id(b, 28);
                        for (dst, src) in out.iter_mut().zip(input) {
                            let value = if src & plane != 0 { gc.color } else { gc.background };
                            *dst = gc.pixel(value, *dst);
                        }
                    } else if gc.plain_copy() {
                        out.copy_from_slice(input);
                    } else {
                        for (dst, src) in out.iter_mut().zip(input) {
                            *dst = gc.pixel(*src, *dst);
                        }
                    }
                }
            });
        };
        if src == dst {
            let pixels = source.pixels.clone();
            let stride = source.w as usize;
            copy(&pixels, stride, self.get_mut(dst)?);
        } else {
            let mut dest = self.surfaces.remove(&dst).unwrap();
            let source = &self.surfaces[&src];
            copy(&source.pixels, source.w as usize, &mut dest);
            self.surfaces.insert(dst, dest);
        }
        Ok(())
    }

    /// Copy rows from memory outside of any drawable. The source gets its
    /// column, its row, and where to put the pixels.
    pub fn fill_rows(
        &mut self,
        win: u32,
        (x, y): (i32, i32),
        (w, h): (u16, u16),
        mut source: impl FnMut(usize, usize, &mut [u32]),
    ) -> Result<()> {
        let dest = self.get_mut(win)?;
        if let Some(r) = Rect::new(x, y, w, h).intersect(Rect::new(0, 0, dest.w, dest.h)) {
            for row in r.y..r.bottom {
                let to = row as usize * dest.w as usize;
                source((r.x - x) as usize, (row - y) as usize,
                    &mut dest.pixels[to + r.x as usize..to + r.right as usize]);
            }
        }
        Ok(())
    }

    pub fn compose<'a>(&'a self, buffer: &'a mut Vec<u32>) -> Option<&'a [u32]> {
        self.compose_of(self.top, buffer)
    }

    /// Any window with everything inside it
    pub fn compose_of<'a>(&'a self, window: u32, buffer: &'a mut Vec<u32>) -> Option<&'a [u32]> {
        if self.has_cut(window) {
            return self.compose_cut(window, buffer);
        }
        let top = self.surfaces.get(&window)?;
        // Avoid staging a whole frame when a single surface supplies every
        // pixel. Child composition below is opaque, including for depth 32.
        let front = top.children.iter().rev()
            .filter_map(|id| self.surfaces.get(id))
            .find(|s| s.mapped && s.x < top.w as i32 && s.y < top.h as i32
                && s.x + s.w as i32 > 0 && s.y + s.h as i32 > 0);
        let Some(front) = front else {
            return Some(&top.pixels);
        };
        if front.children.is_empty() && (front.x, front.y, front.w, front.h) == (0, 0, top.w, top.h) {
            return Some(&front.pixels);
        }
        buffer.clone_from(&top.pixels);
        // Clip each descendant against every ancestor and draw a whole
        // subtree before the next sibling, preserving X stacking order.
        let bounds = Rect::new(0, 0, top.w, top.h);
        let mut stack: Vec<_> = top.children.iter().rev().map(|&id| (id, 0, 0, bounds)).collect();
        while let Some((id, ox, oy, clip)) = stack.pop() {
            let s = self.surfaces.get(&id)?;
            if !s.mapped { continue; }
            let (x, y) = (ox + s.x, oy + s.y);
            let Some(r) = clip.intersect(Rect::new(x, y, s.w, s.h)) else { continue };
            let count = (r.right - r.x) as usize;
            for row in r.y..r.bottom {
                let to = row as usize * top.w as usize + r.x as usize;
                let from = (row - y) as usize * s.w as usize + (r.x - x) as usize;
                buffer[to..to + count].copy_from_slice(&s.pixels[from..from + count]);
            }
            stack.extend(s.children.iter().rev().map(|&child| (child, x, y, r)));
        }
        Some(buffer)
    }
}
