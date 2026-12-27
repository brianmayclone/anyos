// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Runner draws a single translucent surface above the live compositor blur.
use crate::apps::{AppEntry, ICON_SIZE};
use crate::search::SearchResult;
use crate::files;
use libanyui_client as ui;

pub const SEARCH_HEIGHT: u32 = 64;
const BOTTOM: u32 = 10;
/// Below the field while nothing matches
pub const EMPTY_HEIGHT: u32 = 48;
const HEADING: u32 = 30;
const X: i32 = 66;

pub fn ink() -> u32 {
    if ui::theme::is_light() {
        0xff191b23
    } else {
        0xfffafaff
    }
}

fn rows(results: &[SearchResult]) -> impl Iterator<Item = (usize, u32, u32, bool)> + '_ {
    let mut y = SEARCH_HEIGHT;
    let mut last = None;
    results.iter().enumerate().map(move |(idx, r)| {
        let heading = last != Some(r.category());
        last = Some(r.category());
        if heading {
            y += HEADING;
        }
        let h = match r {
            SearchResult::Task | SearchResult::App { .. } => 44,
            SearchResult::File { .. } => 54,
        };
        y += h;
        (idx, y - h, h, heading)
    })
}

pub fn calc_height(results: &[SearchResult]) -> u32 {
    rows(results)
        .last()
        .map_or(SEARCH_HEIGHT, |(_, y, h, _)| y + h + BOTTOM)
}

pub fn hit_test(results: &[SearchResult], cy: i32) -> Option<usize> {
    rows(results)
        .find(|&(_, y, h, _)| (y..y + h).contains(&(cy as u32)))
        .map(|row| row.0)
}

fn label(canvas: &ui::Canvas, y: i32, color: u32, font: u16, size: u16, text: &str, limit: u32) {label_at(canvas,X,y,color,font,size,text,limit)}

pub fn label_at(canvas: &ui::Canvas,x:i32, y: i32, color: u32, font: u16, size: u16, text: &str, limit: u32) {
    if ui::measure_text(text, font, size).0 <= limit {
        canvas.draw_text(x, y, color, font as u32, size, text);
        return;
    }
    let mut end = 0;
    let mut hi = text.len();
    let budget = limit.saturating_sub(ui::measure_text("…", font, size).0);
    while end < hi {
        let mut mid = (end + hi + 1) / 2;
        while !text.is_char_boundary(mid) {
            mid += 1;
        }
        if ui::measure_text(&text[..mid], font, size).0 <= budget {
            end = mid;
        } else {
            hi = mid - 1;
            while !text.is_char_boundary(hi) {
                hi -= 1;
            }
        }
    }
    let mut clipped = anyos_std::String::from(&text[..end]);
    clipped.push('…');
    canvas.draw_text(x, y, color, font as u32, size, &clipped);
}

pub fn draw(
    canvas: &ui::Canvas,
    w: u32,
    h: u32,
    extra:u32,
    results: &[SearchResult],
    apps: &[AppEntry],
    selected: usize,
) {
    let stride = canvas.get_stride();
    let buf = canvas.get_buffer();
    if buf.is_null() || stride < w || canvas.get_height() < h {
        return;
    }
    let (tint, edge, secondary, key, selection) = palette();
    let text = ink();
    let pixels = unsafe { core::slice::from_raw_parts_mut(buf, (stride * h) as usize) };
    pixels.fill(0);
    let mut panel = Panel { pixels, stride };
    panel.round(0, 0, w, h, 20, edge);
    panel.round(1, 1, w - 2, h - 2, 19, tint);
    panel.search(23, 19, secondary);
    panel.round(w - 61, 20, 40, 24, 7, key);
    if h > SEARCH_HEIGHT + extra {
        panel.round(20, SEARCH_HEIGHT + extra - 1, w - 40, 1, 0, edge);
    }
    for (idx, y, rh, _) in rows(results) {
        let y=y+extra;
        if idx == selected {
            panel.round(10, y, w - 20, rh, 11, selection);
        }
        let iy = y + (rh - ICON_SIZE) / 2;
        let icon = match results[idx] {
            SearchResult::App { app_idx } => apps[app_idx].icon.as_deref().unwrap_or(&[]),
            _ => &[],
        };
        if icon.len() >= (ICON_SIZE * ICON_SIZE) as usize {
            for j in 0..ICON_SIZE {
                for i in 0..ICON_SIZE {
                    panel.over(23 + i, iy + j, icon[(j * ICON_SIZE + i) as usize]);
                }
            }
        } else {
            let fg = if idx == selected {
                0xffffffff
            } else {
                secondary
            };
            if matches!(results[idx], SearchResult::Task) {
                for step in 0..11 {
                    let half = 13 / (step + 1);
                    for i in [13 + step, 13 - step] {
                        panel.round(24 + i, iy + 14 - half, 1, half * 2, 0, fg);
                    }
                }
            } else if matches!(results[idx], SearchResult::App { .. }) {
                for j in [3, 15] {
                    for i in [3, 15] {
                        panel.round(23 + i, iy + j, 10, 10, 3, fg);
                    }
                }
            } else {
                panel.round(27, iy + 2, 20, 24, 4, fg);
                for k in [9, 14, 19] {
                    panel.round(31, iy + k, 12, 1, 0, selection);
                }
            }
        }
    }
    if results.is_empty() && h > SEARCH_HEIGHT + extra {
        let y = (SEARCH_HEIGHT + extra + 14) as i32;
        label(canvas, y, secondary, 0, 14, anyos_std::i18n::t("Nothing found"), w - 90);
    }
    canvas.draw_text((w - 52) as i32, 25, secondary, 0, 12, "Esc");
    for (idx, y, rh, heading) in rows(results) {
        let y=y+extra;
        let r = &results[idx];
        if heading {
            canvas.draw_text(24, y as i32 - 23, secondary, 1, 12, r.category().label());
        }
        let sel = idx == selected;
        let fg = if sel { 0xffffffff } else { text };
        let name = r.display_name(apps);
        let budget = w - 124;
        match r {
            SearchResult::Task | SearchResult::App { .. } => label(canvas, y as i32 + 12, fg, 0, 16, name, budget),
            SearchResult::File { path, size, .. } => {
                label(canvas, y as i32 + 6, fg, 1, 15, name, budget);
                let mut detail = anyos_std::String::from(path.as_str());
                detail.push_str("   ·   ");
                detail.push_str(&files::fmt_size(*size));
                label(
                    canvas,
                    y as i32 + 28,
                    if sel { 0xffe6f0ff } else { secondary },
                    0,
                    12,
                    &detail,
                    budget,
                );
            }
        }
        if sel {
            let y = (y + rh / 2) as i32;
            let x = w as i32 - 34;
            for (x1, y1, x2, y2) in [
                (7, -5, 7, 2),
                (7, 2, -6, 2),
                (-6, 2, -2, -2),
                (-6, 2, -2, 6),
            ] {
                canvas.draw_thick_line(x + x1, y + y1, x + x2, y + y2, fg, 2);
            }
        }
    }
}

struct Panel<'a> {
    pixels: &'a mut [u32],
    stride: u32,
}
impl Panel<'_> {
    fn over(&mut self, x: u32, y: u32, c: u32) {
        let dst = &mut self.pixels[(y * self.stride + x) as usize];
        let a = c >> 24;
        if a == 0 {
            return;
        }
        if a == 255 {
            *dst = c;
            return;
        }
        let sw = a * 255;
        let dw = (*dst >> 24) * (255 - a);
        let blend = |shift: u32| {
            ((((c >> shift) & 255) * sw + ((*dst >> shift) & 255) * dw) / (sw + dw)) << shift
        };
        *dst = ((sw + dw) / 255 << 24) | blend(16) | blend(8) | blend(0);
    }

    // Fill flat spans directly. Only the four corners need coverage samples.
    fn round(&mut self, x: u32, y: u32, w: u32, h: u32, r: u32, c: u32) {
        let r = r.min(w / 2).min(h / 2);
        for j in 0..h {
            let dy = j.min(h - 1 - j);
            let start = ((y + j) * self.stride + x) as usize;
            let inset = if dy < r { r as usize } else { 0 };
            self.pixels[start + inset..start + w as usize - inset].fill(c);
            if dy >= r {
                continue;
            }
            for i in 0..r {
                let coverage = coverage(|sx, sy| {
                    let a = (r - i) * 8 - sx;
                    let b = (r - dy) * 8 - sy;
                    a * a + b * b <= 64 * r * r
                });
                if coverage == 0 {
                    continue;
                }
                let color = (c & 0xffffff) | (((c >> 24) * coverage / 16) << 24);
                for x in [x + i, x + w - 1 - i] {
                    if coverage == 16 {
                        self.pixels[((y + j) * self.stride + x) as usize] = c;
                    } else {
                        self.over(x, y + j, color);
                    }
                }
            }
        }
    }

    fn search(&mut self, x: u32, y: u32, fg: u32) {
        for j in 0..27 {
            for i in 0..27 {
                let n = coverage(|sx, sy| {
                    let a = (8 * i + sx) as i32 - 86;
                    let b = (8 * j + sy) as i32 - 86;
                    let d = a * a + b * b;
                    let t = ((a + b) / 2).clamp(54, 116);
                    (68 * 68..=85 * 85).contains(&d)
                        || (a - t) * (a - t) + (b - t) * (b - t) <= 10 * 10
                });
                self.over(x + i, y + j, (fg & 0xffffff) | ((255 * n / 16) << 24));
            }
        }
    }
}

fn coverage(f: impl Fn(u32, u32) -> bool) -> u32 {
    let mut n = 0;
    for y in [1, 3, 5, 7] {
        for x in [1, 3, 5, 7] {
            n += f(x, y) as u32;
        }
    }
    n
}

pub fn palette()->(u32,u32,u32,u32,u32){
    let light = ui::theme::is_light();
    let glassy = ui::theme::glassy_active();
    if light {
        (if glassy { 0x66f9f9ff } else { 0xcdf9f9ff }, 0xeaffffff, 0xff484957, 0xd1dadce5, 0xff1562c5)
    } else {
        (if glassy { 0x681d202a } else { 0xb91d202a }, 0xc5828591, 0xffd0d1db, 0xb05b606c, 0xff185fb9)
    }
}

pub fn card(canvas:&ui::Canvas,w:u32,h:u32,markers:&[(u32,u8)]) {
    let stride=canvas.get_stride();
    let buf=canvas.get_buffer();
    if buf.is_null() || stride<w || canvas.get_height()<h{return;}
    let pixels=unsafe{core::slice::from_raw_parts_mut(buf,(stride*h) as usize)};
    pixels.fill(0);
    let mut panel=Panel{pixels,stride};
    let (tint,edge,secondary,_,_)=palette();
    panel.round(0,0,w,h,20,edge);
    panel.round(1,1,w-2,h-2,19,tint);
    let light=ui::theme::is_light();
    let accent=if light {0xff1762ce}else{0xff85c4ff};
    let success=if light {0xff187758}else{0xff6be1b9};
    // Antialias the fourteen-pixel status badges directly against the tint.
    for &(y,status) in markers {
        let color=match status {1=>accent,2=>success,_=>secondary};
        for j in 0..16 {
            for i in 0..16 {
                let n=coverage(|sx,sy|{
                    let a=(8*i+sx) as i32-64;
                    let b=(8*j+sy) as i32-64;
                    let d=a*a+b*b;
                    match status {
                        1=>d<=26*26 || (46*46..=58*58).contains(&d),
                        2=>d<=58*58,
                        _=>(43*43..=52*52).contains(&d),
                    }
                });
                panel.over(17+i,y+j,(color&0xffffff)|((255*n/16)<<24));
            }
        }
    }
    for &(y,status) in markers {
        if status==2 {
            let y=y as i32+8;
            canvas.draw_thick_line(22,y,24,y+2,if light{0xffffffff}else{0xff154037},2);
            canvas.draw_thick_line(24,y+2,28,y-2,if light{0xffffffff}else{0xff154037},2);
        }
    }
}
