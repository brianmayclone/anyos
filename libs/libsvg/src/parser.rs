// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! SVG document parser.
//!
//! Converts a flat stream of [`xml::Token`]s into a structured [`SvgDoc`].
//!
//! Supports SVG 1.1 static subset:
//! - Elements: svg, g, path, rect, circle, ellipse, line, polyline, polygon,
//!   defs, linearGradient, radialGradient, stop, use, symbol, title, desc
//! - Attributes: all geometry, style, transform, gradientUnits, spreadMethod,
//!   gradientTransform, xlink:href, href
//! - Inline style="" attribute parsed as CSS key:value pairs

use alloc::string::String;
use alloc::vec::Vec;
use alloc::collections::BTreeMap;
use alloc::string::ToString;

use crate::color::parse_color;
use crate::types::*;
use crate::xml::{Token, Attr, tokenize};

// ── Public entry point ───────────────────────────────────────────────

/// Parse SVG from raw UTF-8 bytes.
///
/// Returns `None` if the data is not a valid SVG document.
pub fn parse(data: &[u8]) -> Option<SvgDoc> {
    parse_for(data, (300.0, 150.0))
}

/// Parse for a picture of the size `viewport`, which counts for documents
/// without a size of their own.
pub fn parse_for(data: &[u8], viewport: (f32, f32)) -> Option<SvgDoc> {
    let tokens = tokenize(data);
    let mut parser = Parser::new();
    parser.viewport = viewport;
    parser.run(&tokens);
    parser.finish()
}

// ── Internal parser state ────────────────────────────────────────────

struct Parser {
    // Stack of element groups being built
    stack: Vec<GroupFrame>,
    // Accumulated defs
    defs: BTreeMap<String, Def>,
    stencils: BTreeMap<String, Stencil>,
    // Root <svg> dimensions
    width: f32,
    height: f32,
    view_box: Option<[f32; 4]>,
    fit: Fit,
    viewport: (f32, f32),
    // Inside <defs> block
    in_defs: usize,
    // Gradient being built
    pending_grad: Option<PendingGrad>,
    // Gradients without stops of their own, and the gradient they refer to.
    borrowed_stops: Vec<(String, String)>,
    // Simple CSS rules from <style> blocks: selector -> declarations.
    css_rules: Vec<CssRule>,
    in_style: bool,
    style_text: String,
    /// Places of the elements with a name, if there are `use` elements.
    names: BTreeMap<String, usize>,
    /// `use` elements that are open, and tokens that they may still read.
    uses: usize,
    budget: usize,
}

struct GroupFrame {
    elements: Vec<Element>,
    transform: Transform,
    opacity: f32,
    style: Style,
    is_defs_container: bool,
    /// Of an `<svg>` inside another: size and view box of the outer one.
    outer: Option<(f32, f32, Option<[f32; 4]>)>,
    /// Of a clip path or a mask: its name and what is known without the content.
    stencil: Option<(String, Stencil)>,
}

struct CssRule {
    selector: String,
    props: BTreeMap<String, String>,
}

enum PendingGrad {
    Linear {
        id: String,
        x1: f32, y1: f32, x2: f32, y2: f32,
        units: GradientUnits,
        xform: Transform,
        spread: Spread,
        stops: Vec<GradientStop>,
        href: Option<String>,
    },
    Radial {
        id: String,
        cx: f32, cy: f32, r: f32, fx: f32, fy: f32,
        units: GradientUnits,
        xform: Transform,
        spread: Spread,
        stops: Vec<GradientStop>,
        href: Option<String>,
    },
}

impl Parser {
    fn new() -> Self {
        Parser {
            stack: Vec::new(),
            defs: BTreeMap::new(),
            stencils: BTreeMap::new(),
            width: 0.0,
            height: 0.0,
            view_box: None,
            fit: Fit::parse(None),
            viewport: (0.0, 0.0),
            in_defs: 0,
            pending_grad: None,
            borrowed_stops: Vec::new(),
            css_rules: Vec::new(),
            in_style: false,
            style_text: String::new(),
            names: BTreeMap::new(),
            uses: 0,
            budget: 200_000,
        }
    }

    fn run(&mut self, tokens: &[Token]) {
        if tokens.iter().any(|token| matches!(token, Token::Open { tag, .. } if tag == "use")) {
            for (at, token) in tokens.iter().enumerate() {
                if let Token::Open { attrs, .. } = token {
                    if let Some(name) = attr_str(attrs, "id") {
                        self.names.entry(name).or_insert(at);
                    }
                }
            }
        }
        self.read(tokens, 0, tokens.len());
    }

    fn read(&mut self, tokens: &[Token], start: usize, end: usize) {
        for token in &tokens[start..end] {
            match token {
                Token::Open { tag, attrs, .. } if tag == "use" => self.open_use(tokens, attrs),
                Token::Open { tag, attrs, self_closing } => {
                    self.handle_open(tag, attrs, *self_closing);
                }
                Token::Close { tag } => {
                    self.handle_close(tag);
                }
                Token::Text(text) => {
                    if self.in_style {
                        self.style_text.push_str(text);
                    }
                }
            }
        }
    }

    /// The target stands in the place of the `use` element and inherits from
    /// it, not from what is around the target (SVG 2, 5.6).
    fn open_use(&mut self, tokens: &[Token], attrs: &[Attr]) {
        let Some(&start) = attr_href(attrs).and_then(|name| self.names.get(&name)) else { return };
        let Token::Open { tag, attrs: own, self_closing } = &tokens[start] else { return };
        let end = if *self_closing { start + 1 } else { end_of(tokens, start) };
        if self.uses >= 8 || self.budget < end - start || tag == "defs" || tag == "style" {
            return;
        }
        self.budget -= end - start;
        self.uses += 1;
        let x = self.length(attrs, "x").unwrap_or(0.0);
        let y = self.length(attrs, "y").unwrap_or(0.0);
        let style = self.resolve_style("use", attrs);
        let depth = self.stack.len();
        self.stack.push(GroupFrame {
            elements: Vec::new(),
            transform: parse_transform_attr(attrs).concat(&Transform([1.0, 0.0, 0.0, 1.0, x, y])),
            opacity: style.opacity,
            style,
            is_defs_container: false,
            outer: None,
            stencil: None,
        });
        if tag == "symbol" || tag == "svg" {
            // A viewport of the size of its use.
            let size = |attr: &&Attr| attr.key == "width" || attr.key == "height";
            let mut merged: Vec<Attr> = attrs.iter().filter(size).cloned().collect();
            let whole = tag == "svg";
            merged.extend(own.iter().filter(|attr| !size(attr) || whole && !attrs.iter().any(|own| own.key == attr.key)).cloned());
            self.open_viewport(tag, &merged);
            if !self_closing {
                self.read(tokens, start + 1, end - 1);
            }
        } else {
            self.read(tokens, start, end);
        }
        // Markup that is not well-formed may have left groups open.
        while self.stack.len() > depth + 1 {
            if self.stack.last().is_some_and(|frame| frame.outer.is_some()) {
                self.close_nested_svg();
            } else {
                self.handle_close("g");
            }
        }
        self.uses -= 1;
        if self.stack.len() == depth + 1 {
            self.handle_close("g");
        }
    }

    fn handle_open(&mut self, tag: &str, attrs: &[Attr], self_closing: bool) {
        match tag {
            "svg" if !self.stack.is_empty() => {
                if !self_closing {
                    self.open_viewport(tag, attrs);
                }
            }

            "svg" => {
                self.parse_svg_root(attrs);
                let style = self.resolve_style("svg", attrs);
                if !self_closing {
                    self.stack.push(GroupFrame {
                        elements: Vec::new(),
                        transform: Transform::identity(),
                        opacity: style.opacity,
                        style,
                        is_defs_container: false,
                        outer: None,
                        stencil: None,
                    });
                }
            }

            "defs" => {
                self.in_defs += 1;
                if !self_closing {
                    let style = self.resolve_style("defs", attrs);
                    self.stack.push(GroupFrame {
                        elements: Vec::new(),
                        transform: Transform::identity(),
                        opacity: style.opacity,
                        style,
                        is_defs_container: true,
                        outer: None,
                        stencil: None,
                    });
                }
            }

            "symbol" => {
                self.in_defs += 1;
                if !self_closing {
                    let style = self.resolve_style("symbol", attrs);
                    self.stack.push(GroupFrame {
                        elements: Vec::new(),
                        transform: Transform::identity(),
                        opacity: style.opacity,
                        style,
                        is_defs_container: false,
                        outer: None,
                        stencil: None,
                    });
                }
            }

            "g" => {
                let t = parse_transform_attr(attrs);
                let style = self.resolve_style("g", attrs);
                let op = style.opacity;
                if !self_closing {
                    self.stack.push(GroupFrame {
                        elements: Vec::new(),
                        transform: t,
                        opacity: op,
                        style,
                        is_defs_container: false,
                        outer: None,
                        stencil: None,
                    });
                }
            }

            "clippath" | "mask" => {
                self.open_stencil(tag, attrs);
                if self_closing { self.close_stencil(); }
            }

            "style" => {
                self.in_style = true;
                self.style_text.clear();
            }

            "lineargradient" => {
                self.flush_pending_grad();
                let id = attr_str(attrs, "id").unwrap_or_default();
                let units = parse_gradient_units(attrs);
                let spread = parse_spread_method(attrs);
                let xform = parse_gradient_transform(attrs);
                let href = attr_href(attrs);

                // Defaults for userSpaceOnUse: coordinates in px
                // Defaults for objectBoundingBox: 0..1
                let (x1, y1, x2, y2) = if units == GradientUnits::ObjectBoundingBox {
                    (
                        attr_pct_or_f32(attrs, "x1").unwrap_or(0.0),
                        attr_pct_or_f32(attrs, "y1").unwrap_or(0.0),
                        attr_pct_or_f32(attrs, "x2").unwrap_or(1.0),
                        attr_pct_or_f32(attrs, "y2").unwrap_or(0.0),
                    )
                } else {
                    (
                        attr_f32(attrs, "x1").unwrap_or(0.0),
                        attr_f32(attrs, "y1").unwrap_or(0.0),
                        attr_f32(attrs, "x2").unwrap_or(100.0),
                        attr_f32(attrs, "y2").unwrap_or(0.0),
                    )
                };

                self.pending_grad = Some(PendingGrad::Linear {
                    id, x1, y1, x2, y2, units, xform, spread,
                    stops: Vec::new(), href,
                });
                if self_closing { self.flush_pending_grad(); }
            }

            "radialgradient" => {
                self.flush_pending_grad();
                let id = attr_str(attrs, "id").unwrap_or_default();
                let units = parse_gradient_units(attrs);
                let spread = parse_spread_method(attrs);
                let xform = parse_gradient_transform(attrs);
                let href = attr_href(attrs);

                let (cx, cy, r) = if units == GradientUnits::ObjectBoundingBox {
                    (
                        attr_pct_or_f32(attrs, "cx").unwrap_or(0.5),
                        attr_pct_or_f32(attrs, "cy").unwrap_or(0.5),
                        attr_pct_or_f32(attrs, "r").unwrap_or(0.5),
                    )
                } else {
                    (
                        attr_f32(attrs, "cx").unwrap_or(50.0),
                        attr_f32(attrs, "cy").unwrap_or(50.0),
                        attr_f32(attrs, "r").unwrap_or(50.0),
                    )
                };
                let fx = attr_pct_or_f32(attrs, "fx").unwrap_or(cx);
                let fy = attr_pct_or_f32(attrs, "fy").unwrap_or(cy);

                self.pending_grad = Some(PendingGrad::Radial {
                    id, cx, cy, r, fx, fy, units, xform, spread,
                    stops: Vec::new(), href,
                });
                if self_closing { self.flush_pending_grad(); }
            }

            "stop" => {
                let offset = parse_stop_offset(attrs);
                let color = parse_stop_color(attrs);
                match &mut self.pending_grad {
                    Some(PendingGrad::Linear { stops, .. }) => stops.push((offset, color)),
                    Some(PendingGrad::Radial { stops, .. }) => stops.push((offset, color)),
                    None => {}
                }
            }

            "path" => {
                if let Some(el) = self.parse_path(attrs) {
                    self.push_element(el);
                }
            }

            "rect" => {
                if let Some(el) = self.parse_rect(attrs) {
                    self.push_element(el);
                }
            }

            "circle" => {
                if let Some(el) = self.parse_circle(attrs) {
                    self.push_element(el);
                }
            }

            "ellipse" => {
                if let Some(el) = self.parse_ellipse(attrs) {
                    self.push_element(el);
                }
            }

            "line" => {
                if let Some(el) = self.parse_line(attrs) {
                    self.push_element(el);
                }
            }

            "polyline" => {
                if let Some(el) = self.parse_poly(attrs, false) {
                    self.push_element(el);
                }
            }

            "polygon" => {
                if let Some(el) = self.parse_poly(attrs, true) {
                    self.push_element(el);
                }
            }

            // Everything else (title, desc, metadata, text, ...) — ignore
            _ => {}
        }
    }

    fn handle_close(&mut self, tag: &str) {
        match tag {
            "style" => {
                self.css_rules.extend(parse_css_rules(&self.style_text));
                self.style_text.clear();
                self.in_style = false;
            }

            "lineargradient" | "radialgradient" => {
                self.flush_pending_grad();
            }

            "clippath" | "mask" => self.close_stencil(),

            "defs" | "symbol" => {
                self.in_defs = self.in_defs.saturating_sub(1);
                // Shapes in it only show where they are used.
                self.stack.pop();
            }

            "g" => {
                if let Some(frame) = self.stack.pop() {
                    if frame.is_defs_container {
                        return;
                    }
                    if frame.elements.is_empty() { return; }
                    self.push_element(Element::Group {
                        elements: frame.elements,
                        transform: frame.transform,
                        opacity: frame.opacity,
                        clip: frame.style.clip,
                        mask: frame.style.mask,
                    });
                }
            }

            "svg" => {
                // The root frame stays until finish().
                if self.stack.last().is_some_and(|frame| frame.outer.is_some()) {
                    self.close_nested_svg();
                }
            }

            _ => {}
        }
    }

    fn open_stencil(&mut self, tag: &str, attrs: &[Attr]) {
        let mut style = self.resolve_style(tag, attrs);
        // Its own opacity does not count.
        style.opacity = 1.0;
        let in_box = |name: &str, default: bool| match attr_str(attrs, name).as_deref() {
            Some("objectBoundingBox") => true,
            Some("userSpaceOnUse") => false,
            _ => default,
        };
        let mask = tag == "mask";
        let region = mask.then(|| {
            let shares = in_box("maskunits", true);
            let mut area = [-0.1, -0.1, 1.2, 1.2];
            if !shares {
                let (w, h) = self.viewport_size();
                area = [-0.1 * w, -0.1 * h, 1.2 * w, 1.2 * h];
            }
            for (place, name) in area.iter_mut().zip(["x", "y", "width", "height"]) {
                let given = if shares { attr_pct_or_f32(attrs, name) } else { self.length(attrs, name) };
                *place = given.unwrap_or(*place);
            }
            let kind = attr_str(attrs, "style").and_then(|text| parse_style_str(&text).remove("mask-type"))
                .or_else(|| attr_str(attrs, "mask-type"));
            MaskRegion { area, in_box: shares, luminance: kind.as_deref() != Some("alpha") }
        });
        let stencil = Stencil {
            elements: Vec::new(),
            in_box: in_box(if mask { "maskcontentunits" } else { "clippathunits" }, false),
            transform: if mask { Transform::identity() } else { parse_transform_attr(attrs) },
            clip: style.clip.take(),
            mask: style.mask.take(),
            region,
        };
        self.stack.push(GroupFrame {
            elements: Vec::new(),
            transform: Transform::identity(),
            opacity: 1.0,
            style,
            is_defs_container: true,
            outer: None,
            stencil: Some((attr_str(attrs, "id").unwrap_or_default(), stencil)),
        });
    }

    fn close_stencil(&mut self) {
        if !self.stack.last().is_some_and(|frame| frame.stencil.is_some()) { return; }
        if let Some(GroupFrame { elements, stencil: Some((id, stencil)), .. }) = self.stack.pop() {
            self.stencils.entry(id).or_insert(Stencil { elements, ..stencil });
        }
    }

    fn push_element(&mut self, mut el: Element) {
        // A shape that is cut becomes a group, which has its coordinate system.
        if let Some((style, transform)) = el.look() {
            let (clip, mask) = (style.clip.take(), style.mask.take());
            if clip.is_some() || mask.is_some() {
                let transform = core::mem::replace(transform, Transform::identity());
                el = Element::Group { elements: alloc::vec![el], transform, opacity: 1.0, clip, mask };
            }
        }
        if let Some(frame) = self.stack.last_mut() {
            frame.elements.push(el);
        }
    }

    fn flush_pending_grad(&mut self) {
        if let Some(grad) = self.pending_grad.take() {
            match grad {
                PendingGrad::Linear { id, x1, y1, x2, y2, units, xform, spread, stops, href } => {
                    self.note_borrowed_stops(&id, &stops, href);
                    self.defs.insert(id, Def::LinearGradient(LinearGradient {
                        x1, y1, x2, y2, units, xform, spread, stops,
                    }));
                }
                PendingGrad::Radial { id, cx, cy, r, fx, fy, units, xform, spread, stops, href } => {
                    self.note_borrowed_stops(&id, &stops, href);
                    self.defs.insert(id, Def::RadialGradient(RadialGradient {
                        cx, cy, r, fx, fy, units, xform, spread, stops,
                    }));
                }
            }
        }
    }

    fn note_borrowed_stops(&mut self, id: &str, stops: &[GradientStop], href: Option<String>) {
        self.borrowed_stops.retain(|(borrower, _)| borrower != id);
        if let Some(href) = href.filter(|_| stops.is_empty()) {
            self.borrowed_stops.push((String::from(id), href));
        }
    }

    /// A gradient may refer to one that comes later in the file, and that one
    /// to a third.
    fn resolve_borrowed_stops(&mut self) {
        let mut open = core::mem::take(&mut self.borrowed_stops);
        loop {
            let before = open.len();
            open.retain(|(id, href)| {
                let stops = self.defs.get(href).map(|def| stops_of(def).clone()).unwrap_or_default();
                if stops.is_empty() { return true; }
                match self.defs.get_mut(id) {
                    Some(Def::LinearGradient(g)) => g.stops = stops,
                    Some(Def::RadialGradient(g)) => g.stops = stops,
                    None => {}
                }
                false
            });
            if open.len() == before { return; }
        }
    }

    fn finish(mut self) -> Option<SvgDoc> {
        self.flush_pending_grad();
        self.resolve_borrowed_stops();
        while let Some(frame) = self.stack.last() {
            if frame.outer.is_some() {
                self.close_nested_svg();
            } else if frame.is_defs_container {
                self.stack.pop();
            } else {
                break;
            }
        }
        let elements = if let Some(frame) = self.stack.pop() {
            frame.elements
        } else {
            return None;
        };
        Some(SvgDoc {
            width: self.width,
            height: self.height,
            view_box: self.view_box,
            fit: self.fit,
            elements,
            defs: self.defs,
            stencils: self.stencils,
        })
    }

    fn parse_svg_root(&mut self, attrs: &[Attr]) {
        self.view_box = parse_view_box_attr(attrs);
        self.fit = fit_of(attrs);
        self.width  = parse_svg_length(attr_str(attrs, "width" ).as_deref(), self.view_box.map(|v| v[2]));
        self.height = parse_svg_length(attr_str(attrs, "height").as_deref(), self.view_box.map(|v| v[3]));
        // One size alone brings the other along by the ratio.
        if let Some([_, _, w, h]) = self.view_box.filter(|v| v[2] > 0.0 && v[3] > 0.0) {
            let given = |name| attr_str(attrs, name).filter(|text| !text.trim_end().ends_with('%') && text != "auto").is_some();
            match (given("width"), given("height")) {
                (false, true) => self.width = self.height * w / h,
                (true, false) => self.height = self.width * h / w,
                _ => {}
            }
        }
        // Fall back to viewBox dimensions
        if self.width  == 0.0 { self.width  = self.view_box.map(|v| v[2]).unwrap_or(0.0); }
        if self.height == 0.0 { self.height = self.view_box.map(|v| v[3]).unwrap_or(0.0); }
    }

    /// An `<svg>` in another one is a viewport of its own (SVG 2, 8.2): it
    /// takes the outer one's size where it names none, and its view box is
    /// fitted into that.
    fn open_viewport(&mut self, tag: &str, attrs: &[Attr]) {
        let style = self.resolve_style(tag, attrs);
        let outer = (self.width, self.height, self.view_box);
        let (whole_w, whole_h) = self.viewport_size();
        let x = self.length(attrs, "x").unwrap_or(0.0);
        let y = self.length(attrs, "y").unwrap_or(0.0);
        let w = self.length(attrs, "width").filter(|&v| v >= 0.0).unwrap_or(whole_w);
        let h = self.length(attrs, "height").filter(|&v| v >= 0.0).unwrap_or(whole_h);
        let view_box = parse_view_box_attr(attrs).filter(|v| v[2] > 0.0 && v[3] > 0.0);
        let mut transform = Transform([1.0, 0.0, 0.0, 1.0, x, y]);
        if let Some([bx, by, bw, bh]) = view_box {
            transform = transform.concat(&fit_of(attrs).transform([bx, by, bw, bh], w, h));
        }
        self.stack.push(GroupFrame {
            elements: Vec::new(),
            transform,
            opacity: style.opacity,
            style,
            is_defs_container: false,
            outer: Some(outer),
            stencil: None,
        });
        (self.width, self.height, self.view_box) = (w, h, view_box);
    }

    fn close_nested_svg(&mut self) {
        let Some(frame) = self.stack.pop() else { return };
        // Nothing shows in a viewport without an extent.
        let empty = self.width <= 0.0 || self.height <= 0.0;
        if let Some(outer) = frame.outer {
            (self.width, self.height, self.view_box) = outer;
        }
        if empty || frame.elements.is_empty() {
            return;
        }
        self.push_element(Element::Group {
            elements: frame.elements,
            transform: frame.transform,
            opacity: frame.opacity,
            clip: frame.style.clip,
            mask: frame.style.mask,
        });
    }

    /// Width and height of the nearest viewport in its own units.
    fn viewport_size(&self) -> (f32, f32) {
        match self.view_box {
            Some([_, _, w, h]) => (w, h),
            None => (
                if self.width > 0.0 { self.width } else { self.viewport.0 },
                if self.height > 0.0 { self.height } else { self.viewport.1 },
            ),
        }
    }

    // ── Shape parsers ────────────────────────────────────────────────

    fn parse_path(&self, attrs: &[Attr]) -> Option<Element> {
        let d = attr_str(attrs, "d")?;
        let cmds = crate::path::parse_path_d(&d);
        if cmds.is_empty() { return None; }
        Some(Element::Path {
            cmds,
            style: self.resolve_style("path", attrs),
            transform: parse_transform_attr(attrs),
        })
    }

    /// A length of a shape; percentages refer to the nearest viewport.
    fn length(&self, attrs: &[Attr], key: &str) -> Option<f32> {
        let text = attr_str(attrs, key)?;
        let Some(percent) = text.trim().strip_suffix('%') else {
            return parse_length_px(&text);
        };
        let (w, h) = self.viewport_size();
        let whole = match key {
            "x" | "x1" | "x2" | "cx" | "rx" | "width" => w,
            "y" | "y1" | "y2" | "cy" | "ry" | "height" => h,
            _ => libm_sqrt((w * w + h * h) / 2.0),
        };
        Some(percent.trim().parse::<f32>().ok()? * whole / 100.0)
    }

    fn parse_rect(&self, attrs: &[Attr]) -> Option<Element> {
        let w = self.length(attrs, "width").filter(|&v| v > 0.0)?;
        let h = self.length(attrs, "height").filter(|&v| v > 0.0)?;
        let x  = self.length(attrs, "x").unwrap_or(0.0);
        let y  = self.length(attrs, "y").unwrap_or(0.0);
        // One radius alone counts for both directions.
        let (rx, ry) = (self.length(attrs, "rx"), self.length(attrs, "ry"));
        let (rx, ry) = (rx.or(ry).unwrap_or(0.0), ry.or(rx).unwrap_or(0.0));
        Some(Element::Rect {
            x, y, w, h, rx, ry,
            style: self.resolve_style("rect", attrs),
            transform: parse_transform_attr(attrs),
        })
    }

    fn parse_circle(&self, attrs: &[Attr]) -> Option<Element> {
        let r = self.length(attrs, "r").filter(|&v| v > 0.0)?;
        Some(Element::Circle {
            cx: self.length(attrs, "cx").unwrap_or(0.0),
            cy: self.length(attrs, "cy").unwrap_or(0.0),
            r,
            style: self.resolve_style("circle", attrs),
            transform: parse_transform_attr(attrs),
        })
    }

    fn parse_ellipse(&self, attrs: &[Attr]) -> Option<Element> {
        let rx = self.length(attrs, "rx").filter(|&v| v > 0.0)?;
        let ry = self.length(attrs, "ry").filter(|&v| v > 0.0)?;
        Some(Element::Ellipse {
            cx: self.length(attrs, "cx").unwrap_or(0.0),
            cy: self.length(attrs, "cy").unwrap_or(0.0),
            rx, ry,
            style: self.resolve_style("ellipse", attrs),
            transform: parse_transform_attr(attrs),
        })
    }

    fn parse_line(&self, attrs: &[Attr]) -> Option<Element> {
        Some(Element::Line {
            x1: self.length(attrs, "x1").unwrap_or(0.0),
            y1: self.length(attrs, "y1").unwrap_or(0.0),
            x2: self.length(attrs, "x2").unwrap_or(0.0),
            y2: self.length(attrs, "y2").unwrap_or(0.0),
            style: self.resolve_style("line", attrs),
            transform: parse_transform_attr(attrs),
        })
    }

    fn parse_poly(&self, attrs: &[Attr], closed: bool) -> Option<Element> {
        let pts_str = attr_str(attrs, "points")?;
        let nums = parse_floats(&pts_str);
        let mut pts = Vec::new();
        let mut i = 0;
        while i + 1 < nums.len() {
            pts.push((nums[i], nums[i + 1]));
            i += 2;
        }
        if pts.is_empty() { return None; }
        let style = self.resolve_style(if closed { "polygon" } else { "polyline" }, attrs);
        let transform = parse_transform_attr(attrs);
        if closed {
            Some(Element::Polygon { pts, style, transform })
        } else {
            Some(Element::Polyline { pts, style, transform })
        }
    }

    fn current_style(&self) -> Style {
        self.stack
            .last()
            .map(|frame| frame.style.clone())
            .unwrap_or_default()
    }

    fn resolve_style(&self, tag: &str, attrs: &[Attr]) -> Style {
        let mut style = self.current_style();
        // Counts for a group as a whole and is not inherited.
        style.opacity = 1.0;
        style.clip = None;
        style.mask = None;
        self.apply_css_rules(tag, attrs, &mut style);
        apply_presentation_attrs(attrs, &mut style);
        if let Some(style_str) = attr_str(attrs, "style") {
            let props = parse_style_str(&style_str);
            apply_style_props(&props, &mut style);
        }
        style
    }

    fn apply_css_rules(&self, tag: &str, attrs: &[Attr], style: &mut Style) {
        for rule in &self.css_rules {
            if selector_matches(&rule.selector, tag, attrs) {
                apply_style_props(&rule.props, style);
            }
        }
    }
}

fn parse_view_box_attr(attrs: &[Attr]) -> Option<[f32; 4]> {
    let vb = attr_str(attrs, "viewbox").or_else(|| attr_str(attrs, "viewBox"))?;
    // An invalid value counts as if the attribute was not there.
    match number_list(&vb) {
        (fs, true) if fs.len() == 4 && fs[2] >= 0.0 && fs[3] >= 0.0 => Some([fs[0], fs[1], fs[2], fs[3]]),
        _ => None,
    }
}

/// The place after the end tag that belongs to the start tag at `start`.
fn end_of(tokens: &[Token], start: usize) -> usize {
    let Token::Open { tag: name, .. } = &tokens[start] else { return start + 1 };
    let mut open = 0usize;
    for (at, token) in tokens.iter().enumerate().skip(start) {
        match token {
            Token::Open { tag, self_closing: false, .. } if tag == name => open += 1,
            Token::Close { tag } if tag == name => {
                open -= 1;
                if open == 0 {
                    return at + 1;
                }
            }
            _ => {}
        }
    }
    tokens.len()
}

fn parse_css_rules(css: &str) -> Vec<CssRule> {
    let mut rules = Vec::new();
    let css = strip_css_comments(css);
    let mut rest = css.as_str();
    while let Some(open) = rest.find('{') {
        let selectors = rest[..open].trim();
        let after_open = &rest[open + 1..];
        let Some(close) = after_open.find('}') else {
            break;
        };
        let body = &after_open[..close];
        let props = parse_style_str(body);
        if !props.is_empty() {
            for selector in selectors.split(',') {
                let selector = selector.trim();
                if selector_is_supported(selector) {
                    rules.push(CssRule {
                        selector: selector.to_ascii_lowercase(),
                        props: props.clone(),
                    });
                }
            }
        }
        rest = &after_open[close + 1..];
    }
    rules
}

fn strip_css_comments(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    let mut rest = css;
    while let Some(start) = rest.find("/*") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        if let Some(end) = after.find("*/") {
            rest = &after[end + 2..];
        } else {
            return out;
        }
    }
    out.push_str(rest);
    out
}

fn selector_is_supported(selector: &str) -> bool {
    !selector.is_empty()
        && !selector.contains(' ')
        && !selector.contains('>')
        && !selector.contains(':')
        && !selector.contains('[')
}

fn selector_matches(selector: &str, tag: &str, attrs: &[Attr]) -> bool {
    if let Some(id) = selector.strip_prefix('#') {
        return attr_str(attrs, "id")
            .map(|v| v.eq_ignore_ascii_case(id))
            .unwrap_or(false);
    }
    if let Some(class) = selector.strip_prefix('.') {
        return has_class(attrs, class);
    }
    if let Some(dot) = selector.find('.') {
        return &selector[..dot] == tag && has_class(attrs, &selector[dot + 1..]);
    }
    selector == tag
}

fn has_class(attrs: &[Attr], wanted: &str) -> bool {
    let Some(classes) = attr_str(attrs, "class") else {
        return false;
    };
    classes
        .split_ascii_whitespace()
        .any(|class| class.eq_ignore_ascii_case(wanted))
}

// ── Attribute helpers ────────────────────────────────────────────────

fn attr_by_name<'a>(attrs: &'a [Attr], key: &str) -> Option<&'a str> {
    attrs.iter().find(|a| a.key == key || a.key.ends_with(&[':'])
        .then(|| false).unwrap_or(false) || a.key == key)
        .map(|a| a.value.as_str())
        // Also handle namespace-prefixed keys like xlink:href
        .or_else(|| attrs.iter()
            .find(|a| {
                let k = &a.key;
                k.ends_with(key) && k.len() > key.len() && k.as_bytes()[k.len()-key.len()-1] == b':'
            })
            .map(|a| a.value.as_str()))
}

fn fit_of(attrs: &[Attr]) -> Fit {
    let text = attr_str(attrs, "preserveaspectratio").or_else(|| attr_str(attrs, "preserveAspectRatio"));
    Fit::parse(text.as_deref())
}

fn attr_str(attrs: &[Attr], key: &str) -> Option<String> {
    // Check exact match and namespace-prefixed variants
    for a in attrs {
        if a.key == key {
            return Some(a.value.clone());
        }
        // e.g. "xlink:href" when looking for "href"
        if let Some(local) = a.key.rfind(':').map(|i| &a.key[i+1..]) {
            if local == key {
                return Some(a.value.clone());
            }
        }
    }
    None
}

fn attr_href(attrs: &[Attr]) -> Option<String> {
    attr_str(attrs, "href").map(|s| {
        s.trim_start_matches('#').to_string()
    })
}

fn attr_f32(attrs: &[Attr], key: &str) -> Option<f32> {
    attr_str(attrs, key)
        .and_then(|s| parse_length_px(&s))
}

fn attr_pct_or_f32(attrs: &[Attr], key: &str) -> Option<f32> {
    attr_str(attrs, key).and_then(|s| {
        if s.ends_with('%') {
            s[..s.len()-1].parse::<f32>().ok().map(|v| v / 100.0)
        } else {
            parse_length_px(&s)
        }
    })
}

// ── Length / dimension parsing ───────────────────────────────────────

/// Convert a CSS length string to pixels (96 dpi).
pub fn parse_length_px(s: &str) -> Option<f32> {
    let s = s.trim();
    if s.is_empty() { return None; }
    let (num_str, unit) = split_number_unit(s);
    let v: f32 = num_str.parse().ok()?;
    let px = match unit {
        "px" | ""   => v,
        "pt"        => v * 96.0 / 72.0,
        "pc"        => v * 16.0,
        "mm"        => v * 3.7795275,
        "cm"        => v * 37.795275,
        "in"        => v * 96.0,
        "em" | "ex" => v * 16.0,  // approximate
        "%"         => v,  // percentage — caller resolves
        _           => v,
    };
    Some(px)
}

fn split_number_unit(s: &str) -> (&str, &str) {
    let end = s.find(|c: char| c.is_alphabetic() || c == '%')
        .unwrap_or(s.len());
    (&s[..end], &s[end..])
}

fn parse_svg_length(s: Option<&str>, fallback: Option<f32>) -> f32 {
    s.and_then(|v| {
        if v.ends_with('%') {
            // percentage of viewport — not resolvable here, return fallback
            fallback
        } else {
            parse_length_px(v)
        }
    })
    .or(fallback)
    .unwrap_or(0.0)
}

// ── Style parsing ────────────────────────────────────────────────────

/// Parse element presentation attributes + `style=""` into a [`Style`].
pub fn parse_style_attrs(attrs: &[Attr]) -> Style {
    let mut s = Style::default();

    // First apply presentation attributes
    apply_presentation_attrs(attrs, &mut s);

    // Then override with inline style (higher specificity)
    if let Some(style_str) = attr_str(attrs, "style") {
        let props = parse_style_str(&style_str);
        apply_style_props(&props, &mut s);
    }

    s
}

fn apply_presentation_attrs(attrs: &[Attr], s: &mut Style) {
    for a in attrs {
        apply_one_prop(a.key.as_str(), a.value.as_str(), s);
    }
}

fn apply_style_props(props: &BTreeMap<String, String>, s: &mut Style) {
    for (k, v) in props {
        apply_one_prop(k.as_str(), v.as_str(), s);
    }
}

fn apply_one_prop(key: &str, val: &str, s: &mut Style) {
    let val = val.trim();
    match key.trim() {
        "fill" => { s.fill = parse_paint(val); }
        "fill-opacity" => { s.fill_opacity = clamp01(val.parse().unwrap_or(s.fill_opacity)); }
        "fill-rule" => {
            s.fill_rule = if val == "evenodd" { FillRule::EvenOdd } else { FillRule::NonZero };
        }
        "clip-rule" => {
            s.clip_rule = if val == "evenodd" { FillRule::EvenOdd } else { FillRule::NonZero };
        }
        "clip-path" => { s.clip = reference(val).map(String::from); }
        "mask" => { s.mask = reference(val).map(String::from); }
        "stroke" => { s.stroke = parse_paint(val); }
        "stroke-miterlimit" => { s.stroke_miterlimit = val.parse().ok().filter(|&v| v >= 1.0).unwrap_or(s.stroke_miterlimit); }
        "stroke-dashoffset" => { s.stroke_dashoffset = parse_length_px(val).unwrap_or(s.stroke_dashoffset); }
        "stroke-dasharray" => { s.stroke_dash = parse_dashes(val); }
        "stroke-width" => { s.stroke_width = parse_length_px(val).unwrap_or(s.stroke_width); }
        "stroke-opacity" => { s.stroke_opacity = clamp01(val.parse().unwrap_or(s.stroke_opacity)); }
        "stroke-linecap" => {
            s.stroke_linecap = match val {
                "round"  => LineCap::Round,
                "square" => LineCap::Square,
                _        => LineCap::Butt,
            };
        }
        "stroke-linejoin" => {
            s.stroke_linejoin = match val {
                "round" => LineJoin::Round,
                "bevel" => LineJoin::Bevel,
                _       => LineJoin::Miter,
            };
        }
        "opacity" => { s.opacity = clamp01(val.parse().unwrap_or(s.opacity)); }
        "display"    => { s.display = val != "none"; }
        "visibility" => { s.display = val != "hidden" && val != "collapse"; }
        _ => {}
    }
}

/// Parse `"key: val; key2: val2"` into a map.
pub fn parse_style_str(style: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for part in style.split(';') {
        if let Some(colon) = part.find(':') {
            let key = part[..colon].trim().to_ascii_lowercase();
            let val = part[colon+1..].trim().to_string();
            if !key.is_empty() {
                map.insert(key, val);
            }
        }
    }
    map
}

/// The name in `url(#name)`, with or without quotes.
fn reference(s: &str) -> Option<&str> {
    let (inner, _) = s.trim().strip_prefix("url(")?.split_once(')')?;
    inner.trim().trim_matches(['"', '\'']).strip_prefix('#')
}

/// Dashes and gaps by turns. An invalid list and one of zeros are a solid line.
fn parse_dashes(s: &str) -> Vec<f32> {
    let mut dashes = Vec::new();
    for word in s.split([',', ' ', '\t', '\n']).filter(|word| !word.is_empty()) {
        match parse_length_px(word) {
            Some(length) if length >= 0.0 => dashes.push(length),
            _ => return Vec::new(),
        }
    }
    if dashes.iter().all(|&length| length == 0.0) { return Vec::new(); }
    // An odd list is taken twice.
    if dashes.len() % 2 == 1 { dashes.extend_from_within(..); }
    dashes
}

/// Parse a paint value: `none`, `#rrggbb`, `rgb(...)`, named colour, `url(#id)`.
pub fn parse_paint(s: &str) -> Paint {
    let s = s.trim();
    if s == "none" || s.is_empty() { return Paint::None; }
    if let Some(id) = reference(s) {
        return Paint::Url(String::from(id));
    }
    if let Some(color) = parse_color(s) {
        return Paint::Color(color);
    }
    Paint::None
}

// ── Transform parsing ────────────────────────────────────────────────

fn parse_transform_attr(attrs: &[Attr]) -> Transform {
    attr_str(attrs, "transform")
        .map(|s| Transform::from_str(&s))
        .unwrap_or_else(Transform::identity)
}

fn parse_gradient_transform(attrs: &[Attr]) -> Transform {
    attr_str(attrs, "gradienttransform")
        .or_else(|| attr_str(attrs, "gradientTransform"))
        .map(|s| Transform::from_str(&s))
        .unwrap_or_else(Transform::identity)
}

fn parse_gradient_units(attrs: &[Attr]) -> GradientUnits {
    match attr_str(attrs, "gradientunits")
        .or_else(|| attr_str(attrs, "gradientUnits"))
        .as_deref()
    {
        Some("userSpaceOnUse") => GradientUnits::UserSpace,
        _ => GradientUnits::ObjectBoundingBox,
    }
}

fn parse_spread_method(attrs: &[Attr]) -> Spread {
    match attr_str(attrs, "spreadmethod")
        .or_else(|| attr_str(attrs, "spreadMethod"))
        .as_deref()
    {
        Some("reflect") => Spread::Reflect,
        Some("repeat")  => Spread::Repeat,
        _ => Spread::Pad,
    }
}

fn parse_stop_offset(attrs: &[Attr]) -> f32 {
    let raw = attr_str(attrs, "offset")
        .and_then(|s| {
            if s.ends_with('%') {
                s[..s.len()-1].parse::<f32>().ok().map(|v| v / 100.0)
            } else {
                s.parse::<f32>().ok()
            }
        })
        .unwrap_or(0.0f32);
    clamp01(raw)
}

fn parse_stop_color(attrs: &[Attr]) -> u32 {
    // stop-color can be in style="" or as a presentation attribute
    let color_str = attr_str(attrs, "stop-color")
        .or_else(|| {
            attr_str(attrs, "style").and_then(|s| {
                let props = parse_style_str(&s);
                props.get("stop-color").cloned()
            })
        });
    let opacity_str = attr_str(attrs, "stop-opacity")
        .or_else(|| {
            attr_str(attrs, "style").and_then(|s| {
                let props = parse_style_str(&s);
                props.get("stop-opacity").cloned()
            })
        });

    let color = color_str.as_deref()
        .and_then(parse_color)
        .unwrap_or(0xFF000000);
    let opacity: f32 = {
        let v: f32 = opacity_str.as_deref()
            .and_then(|s| s.parse().ok())
            .unwrap_or(1.0f32);
        if v < 0.0 { 0.0 } else if v > 1.0 { 1.0 } else { v }
    };

    let alpha = (((color >> 24) as f32) * opacity) as u32;
    (alpha << 24) | (color & 0x00FFFFFF)
}

fn stops_of(def: &Def) -> &Vec<GradientStop> {
    match def {
        Def::LinearGradient(g) => &g.stops,
        Def::RadialGradient(g) => &g.stops,
    }
}
