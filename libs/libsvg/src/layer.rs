// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! Groups that count as one picture: clipped, masked or see-through ones.
//!
//! They are drawn into a layer of their own, only as large as needed, which is
//! then cut and laid over what is there.

use alloc::vec;
use alloc::vec::Vec;

use crate::path::device_scale;
use crate::render::{alpha_blend, apply_alpha, poly_bounds, shape_lines, RenderCtx};
use crate::types::*;

/// Masks in masks and references in a circle end here.
const MAX_DEPTH: u32 = 6;

/// A part of the picture in whole pixels: left, top, right, bottom.
#[derive(Clone, Copy)]
struct Area([i32; 4]);

impl Area {
    fn cut(self, other: Area) -> Area {
        let (a, b) = (self.0, other.0);
        Area([a[0].max(b[0]), a[1].max(b[1]), a[2].min(b[2]), a[3].min(b[3])])
    }

    fn around(edges: [f32; 4]) -> Area {
        Area([libm_floor(edges[0]) as i32, libm_floor(edges[1]) as i32,
            libm_ceil(edges[2]) as i32, libm_ceil(edges[3]) as i32])
    }

    fn is_empty(&self) -> bool {
        self.0[0] >= self.0[2] || self.0[1] >= self.0[3]
    }
}

const NOTHING: [f32; 4] = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];

/// The edges of everything in `elements`, as seen through `xform`.
fn edges(elements: &[Element], xform: &Transform, with_strokes: bool, into: &mut [f32; 4]) {
    for element in elements {
        if let Element::Group { elements, transform, .. } = element {
            edges(elements, &xform.concat(transform), with_strokes, into);
            continue;
        }
        let Some((lines, own, style)) = shape_lines(element, xform) else { continue };
        if lines.iter().all(|line| line.is_empty()) { continue; }
        let bounds = poly_bounds(&lines);
        let margin = if with_strokes && !matches!(style.stroke, Paint::None) {
            style.stroke_width * device_scale(&own) * 0.5 * style.stroke_miterlimit.max(1.5) + 1.0
        } else {
            0.0
        };
        *into = [into[0].min(bounds.x - margin), into[1].min(bounds.y - margin),
            into[2].max(bounds.x + bounds.w + margin), into[3].max(bounds.y + bounds.h + margin)];
    }
}

/// From shares of the box of `elements` to their coordinate system.
fn box_transform(elements: &[Element]) -> Option<Transform> {
    let mut found = NOTHING;
    edges(elements, &Transform::identity(), false, &mut found);
    let (w, h) = (found[2] - found[0], found[3] - found[1]);
    (w > 0.0 && h > 0.0).then(|| Transform([w, 0.0, 0.0, h, found[0], found[1]]))
}

impl RenderCtx<'_> {
    pub(crate) fn draw_group(
        &mut self, elements: &[Element], xform: &Transform, opacity: f32, clip: Option<&str>, mask: Option<&str>,
    ) {
        let stencils = self.stencils;
        // Unknown names count as if they were not there. The colours of what
        // cuts something do not matter, so neither does a mask.
        let find = |name: Option<&str>| name.and_then(|name| stencils.get(name));
        let clip = find(clip).filter(|stencil| stencil.region.is_none());
        let mask = find(mask).filter(|stencil| stencil.region.is_some() && !self.silhouette);
        let see_through = opacity < 1.0 && !self.silhouette && !matches!(elements, [] | [Element::Group { .. }]);
        if clip.is_none() && mask.is_none() && !see_through {
            for element in elements { self.draw_element(element, xform, opacity); }
            return;
        }
        if self.depth >= MAX_DEPTH { return; }

        let mut found = NOTHING;
        edges(elements, xform, true, &mut found);
        let mut area = Area([0, 0, self.width as i32, self.height as i32]).cut(Area::around(found));
        // Nothing has a box without an extent, so nothing shows.
        let local = |in_box: bool| if in_box { box_transform(elements) } else { Some(Transform::identity()) };
        let mut cuts: Vec<(&Stencil, Transform)> = Vec::new();
        for stencil in [clip, mask].into_iter().flatten() {
            let Some(own) = local(stencil.in_box) else { return };
            let content = xform.concat(&stencil.transform).concat(&own);
            let mut found = NOTHING;
            if let Some(region) = &stencil.region {
                let Some(own) = local(region.in_box) else { return };
                let place = xform.concat(&own);
                let [x, y, w, h] = region.area;
                if !(w > 0.0 && h > 0.0) { return; }
                for (x, y) in [(x, y), (x + w, y), (x, y + h), (x + w, y + h)] {
                    let (x, y) = place.apply(x, y);
                    found = [found[0].min(x), found[1].min(y), found[2].max(x), found[3].max(y)];
                }
            } else {
                edges(&stencil.elements, &content, false, &mut found);
            }
            area = area.cut(Area::around(found));
            cuts.push((stencil, content));
        }
        if area.is_empty() { return; }

        let mut layer = self.layer(area, false, |ctx, shift| {
            for element in elements { ctx.draw_element(element, &shift.concat(xform), 1.0); }
        });
        for (stencil, content) in cuts {
            let outline = stencil.region.is_none();
            let cover = self.layer(area, outline, |ctx, shift| {
                ctx.draw_group(&stencil.elements, &shift.concat(&content), 1.0, stencil.clip.as_deref(), stencil.mask.as_deref());
            });
            let luminance = stencil.region.is_some_and(|region| region.luminance);
            for (pixel, cover) in layer.iter_mut().zip(cover) {
                let mut share = cover >> 24;
                if luminance {
                    let [_, r, g, b] = cover.to_be_bytes().map(u32::from);
                    share = share * ((r * 54 + g * 183 + b * 19 + 128) >> 8) / 255;
                }
                *pixel = (((*pixel >> 24) * share + 127) / 255) << 24 | (*pixel & 0xFF_FFFF);
            }
        }
        let opacity = if self.silhouette { 1.0 } else { opacity };
        let [left, top, right, bottom] = area.0;
        let width = (right - left) as usize;
        for (row, line) in layer.chunks_exact(width).enumerate().take((bottom - top) as usize) {
            let start = (top as usize + row) * self.width as usize + left as usize;
            for (below, &pixel) in self.pixels[start..start + width].iter_mut().zip(line) {
                *below = alpha_blend(*below, apply_alpha(pixel, opacity));
            }
        }
    }

    /// Draw into an empty picture that shows only `area` of this one.
    fn layer(&self, area: Area, silhouette: bool, draw: impl FnOnce(&mut RenderCtx, &Transform)) -> Vec<u32> {
        let [left, top, right, bottom] = area.0;
        let (width, height) = ((right - left) as u32, (bottom - top) as u32);
        let mut pixels = vec![0u32; width as usize * height as usize];
        draw(&mut RenderCtx {
            pixels: &mut pixels, width, height, defs: self.defs, stencils: self.stencils, scale: self.scale,
            silhouette: silhouette || self.silhouette, depth: self.depth + 1,
        }, &Transform([1.0, 0.0, 0.0, 1.0, -left as f32, -top as f32]));
        pixels
    }
}
