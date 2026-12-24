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
    // Root <svg> dimensions
    width: f32,
    height: f32,
    view_box: Option<[f32; 4]>,
    viewport: (f32, f32),
    // Inside <defs> block
    in_defs: usize,
    // Gradient being built
    pending_grad: Option<PendingGrad>,
    // Simple CSS rules from <style> blocks: selector -> declarations.
    css_rules: Vec<CssRule>,
    in_style: bool,
    style_text: String,
}

struct GroupFrame {
    elements: Vec<Element>,
    transform: Transform,
    opacity: f32,
    id: Option<String>,
    view_box: Option<[f32; 4]>,
    style: Style,
    is_defs_container: bool,
    is_symbol: bool,
    /// Of an `<svg>` inside another: size and view box of the outer one.
    outer: Option<(f32, f32, Option<[f32; 4]>)>,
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
            width: 0.0,
            height: 0.0,
            view_box: None,
            viewport: (0.0, 0.0),
            in_defs: 0,
            pending_grad: None,
            css_rules: Vec::new(),
            in_style: false,
            style_text: String::new(),
        }
    }

    fn run(&mut self, tokens: &[Token]) {
        for token in tokens {
            match token {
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

    fn handle_open(&mut self, tag: &str, attrs: &[Attr], self_closing: bool) {
        match tag {
            "svg" if !self.stack.is_empty() => {
                if !self_closing {
                    self.open_nested_svg(attrs);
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
                        id: None,
                        view_box: self.view_box,
                        style,
                        is_defs_container: false,
                        is_symbol: false,
                        outer: None,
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
                        id: attr_str(attrs, "id"),
                        view_box: None,
                        style,
                        is_defs_container: true,
                        is_symbol: false,
                        outer: None,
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
                        id: attr_str(attrs, "id"),
                        view_box: parse_view_box_attr(attrs),
                        style,
                        is_defs_container: false,
                        is_symbol: true,
                        outer: None,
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
                        id: attr_str(attrs, "id"),
                        view_box: None,
                        style,
                        is_defs_container: false,
                        is_symbol: false,
                        outer: None,
                    });
                }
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

            "use" => {
                if let Some(el) = self.parse_use(attrs) {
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

            "defs" | "symbol" => {
                self.in_defs = self.in_defs.saturating_sub(1);
                if let Some(frame) = self.stack.pop() {
                    if frame.is_symbol {
                        if let Some(id) = frame.id {
                            self.defs.insert(id, Def::Symbol {
                                elements: frame.elements,
                                view_box: frame.view_box,
                            });
                        }
                    }
                }
            }

            "g" => {
                if let Some(frame) = self.stack.pop() {
                    if frame.is_defs_container {
                        return;
                    }
                    if frame.elements.is_empty() { return; }
                    let group = Element::Group {
                        elements: frame.elements.clone(),
                        transform: frame.transform,
                        opacity: frame.opacity,
                    };
                    if self.in_defs > 0 {
                        if let Some(id) = frame.id {
                            self.defs.insert(id, Def::Group(frame.elements));
                        }
                    }
                    self.push_element(group);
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

    fn push_element(&mut self, el: Element) {
        if let Some(frame) = self.stack.last_mut() {
            frame.elements.push(el);
        }
    }

    fn flush_pending_grad(&mut self) {
        if let Some(grad) = self.pending_grad.take() {
            match grad {
                PendingGrad::Linear { id, x1, y1, x2, y2, units, xform, spread, stops, href } => {
                    let stops = if stops.is_empty() {
                        inherit_stops(&self.defs, href.as_deref())
                    } else { stops };
                    self.defs.insert(id, Def::LinearGradient(LinearGradient {
                        x1, y1, x2, y2, units, xform, spread, stops,
                    }));
                }
                PendingGrad::Radial { id, cx, cy, r, fx, fy, units, xform, spread, stops, href } => {
                    let stops = if stops.is_empty() {
                        inherit_stops(&self.defs, href.as_deref())
                    } else { stops };
                    self.defs.insert(id, Def::RadialGradient(RadialGradient {
                        cx, cy, r, fx, fy, units, xform, spread, stops,
                    }));
                }
            }
        }
    }

    fn finish(mut self) -> Option<SvgDoc> {
        self.flush_pending_grad();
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
            elements,
            defs: self.defs,
        })
    }

    fn parse_svg_root(&mut self, attrs: &[Attr]) {
        self.view_box = parse_view_box_attr(attrs);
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
    fn open_nested_svg(&mut self, attrs: &[Attr]) {
        let style = self.resolve_style("svg", attrs);
        let outer = (self.width, self.height, self.view_box);
        let (whole_w, whole_h) = self.viewport_size();
        let x = self.length(attrs, "x").unwrap_or(0.0);
        let y = self.length(attrs, "y").unwrap_or(0.0);
        let w = self.length(attrs, "width").filter(|&v| v >= 0.0).unwrap_or(whole_w);
        let h = self.length(attrs, "height").filter(|&v| v >= 0.0).unwrap_or(whole_h);
        let view_box = parse_view_box_attr(attrs).filter(|v| v[2] > 0.0 && v[3] > 0.0);
        let mut transform = Transform([1.0, 0.0, 0.0, 1.0, x, y]);
        if let Some([bx, by, bw, bh]) = view_box {
            let (mut sx, mut sy) = (w / bw, h / bh);
            let stretch = attr_str(attrs, "preserveaspectratio")
                .or_else(|| attr_str(attrs, "preserveAspectRatio"))
                .is_some_and(|value| value.trim() == "none");
            if !stretch {
                sx = sx.min(sy);
                sy = sx;
            }
            transform = Transform([
                sx, 0.0, 0.0, sy,
                x + (w - bw * sx) * 0.5 - bx * sx,
                y + (h - bh * sy) * 0.5 - by * sy,
            ]);
        }
        self.stack.push(GroupFrame {
            elements: Vec::new(),
            transform,
            opacity: style.opacity,
            id: attr_str(attrs, "id"),
            view_box,
            style,
            is_defs_container: false,
            is_symbol: false,
            outer: Some(outer),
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
        let group = Element::Group {
            elements: frame.elements,
            transform: frame.transform,
            opacity: frame.opacity,
        };
        if self.in_defs > 0 {
            if let Some(id) = frame.id {
                self.defs.insert(id, Def::Group(alloc::vec![group.clone()]));
            }
        }
        self.push_element(group);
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
        let rx = self.length(attrs, "rx").unwrap_or(0.0);
        let ry = self.length(attrs, "ry").unwrap_or(rx);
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

    fn parse_use(&self, attrs: &[Attr]) -> Option<Element> {
        let href = attr_href(attrs)?;
        let (mut elements, view_box) = match self.defs.get(&href) {
            Some(Def::Group(elements)) => (elements.clone(), None),
            Some(Def::Symbol { elements, view_box }) => (elements.clone(), *view_box),
            _ => return None,
        };
        let x = self.length(attrs, "x").unwrap_or(0.0);
        let y = self.length(attrs, "y").unwrap_or(0.0);
        let mut transform = parse_transform_attr(attrs).concat(&Transform([1.0, 0.0, 0.0, 1.0, x, y]));
        // A symbol is a viewport of the size of its use (SVG 2, 5.6).
        if let Some([bx, by, bw, bh]) = view_box.filter(|v| v[2] > 0.0 && v[3] > 0.0) {
            let (whole_w, whole_h) = self.viewport_size();
            let w = self.length(attrs, "width").filter(|&v| v >= 0.0).unwrap_or(whole_w);
            let h = self.length(attrs, "height").filter(|&v| v >= 0.0).unwrap_or(whole_h);
            let scale = (w / bw).min(h / bh);
            transform = transform.concat(&Transform([
                scale, 0.0, 0.0, scale,
                (w - bw * scale) * 0.5 - bx * scale,
                (h - bh * scale) * 0.5 - by * scale,
            ]));
        }
        let style = self.resolve_style("use", attrs);
        if has_style_signal(attrs) {
            apply_style_to_elements(&mut elements, &style);
        }
        Some(Element::Group {
            elements,
            transform,
            opacity: style.opacity,
        })
    }

    fn current_style(&self) -> Style {
        self.stack
            .last()
            .map(|frame| frame.style.clone())
            .unwrap_or_default()
    }

    fn resolve_style(&self, tag: &str, attrs: &[Attr]) -> Style {
        let mut style = self.current_style();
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

fn has_style_signal(attrs: &[Attr]) -> bool {
    attrs.iter().any(|a| matches!(
        a.key.as_str(),
        "style" | "class" | "fill" | "stroke" | "opacity" | "fill-opacity" | "stroke-opacity"
    ))
}

fn apply_style_to_elements(elements: &mut [Element], style: &Style) {
    for el in elements {
        match el {
            Element::Path { style: s, .. }
            | Element::Rect { style: s, .. }
            | Element::Circle { style: s, .. }
            | Element::Ellipse { style: s, .. }
            | Element::Line { style: s, .. }
            | Element::Polyline { style: s, .. }
            | Element::Polygon { style: s, .. } => {
                *s = style.clone();
            }
            Element::Group { elements, opacity, .. } => {
                *opacity *= style.opacity;
                apply_style_to_elements(elements, style);
            }
        }
    }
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
        "stroke" => { s.stroke = parse_paint(val); }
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

/// Parse a paint value: `none`, `#rrggbb`, `rgb(...)`, named colour, `url(#id)`.
pub fn parse_paint(s: &str) -> Paint {
    let s = s.trim();
    if s == "none" || s.is_empty() { return Paint::None; }
    if let Some(id) = s.strip_prefix("url(#")
        .and_then(|r| r.strip_suffix(')'))
    {
        return Paint::Url(String::from(id));
    }
    if let Some(color) = parse_color(s) {
        return Paint::Color(color);
    }
    Paint::None
}

/// Parse a CSS colour to ARGB8888.
pub fn parse_color(s: &str) -> Option<u32> {
    let s = s.trim();
    if let Some(hex) = s.strip_prefix('#') {
        return parse_hex_color(hex);
    }
    if let Some(inner) = s.strip_prefix("rgb(").and_then(|r| r.strip_suffix(')')) {
        return parse_rgb_color(inner, false);
    }
    if let Some(inner) = s.strip_prefix("rgba(").and_then(|r| r.strip_suffix(')')) {
        return parse_rgb_color(inner, true);
    }
    // Named colours (CSS4 extended subset)
    named_color(s)
}

fn parse_hex_color(hex: &str) -> Option<u32> {
    match hex.len() {
        3 => {
            let r = u8::from_str_radix(&hex[0..1], 16).ok()? * 17;
            let g = u8::from_str_radix(&hex[1..2], 16).ok()? * 17;
            let b = u8::from_str_radix(&hex[2..3], 16).ok()? * 17;
            Some(0xFF000000 | ((r as u32) << 16) | ((g as u32) << 8) | b as u32)
        }
        4 => {
            let a = u8::from_str_radix(&hex[0..1], 16).ok()? * 17;
            let r = u8::from_str_radix(&hex[1..2], 16).ok()? * 17;
            let g = u8::from_str_radix(&hex[2..3], 16).ok()? * 17;
            let b = u8::from_str_radix(&hex[3..4], 16).ok()? * 17;
            Some(((a as u32) << 24) | ((r as u32) << 16) | ((g as u32) << 8) | b as u32)
        }
        6 => {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            Some(0xFF000000 | ((r as u32) << 16) | ((g as u32) << 8) | b as u32)
        }
        8 => {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            let a = u8::from_str_radix(&hex[6..8], 16).ok()?;
            Some(((a as u32) << 24) | ((r as u32) << 16) | ((g as u32) << 8) | b as u32)
        }
        _ => None,
    }
}

fn parse_rgb_color(inner: &str, has_alpha: bool) -> Option<u32> {
    let parts: Vec<&str> = inner.split(',').collect();
    if parts.len() < 3 { return None; }
    let parse_ch = |s: &str| -> u8 {
        let s = s.trim();
        if s.ends_with('%') {
            let pct: f32 = s[..s.len()-1].parse().unwrap_or(0.0);
            (pct * 2.55) as u8
        } else {
            s.parse::<f32>().unwrap_or(0.0) as u8
        }
    };
    let r = parse_ch(parts[0]);
    let g = parse_ch(parts[1]);
    let b = parse_ch(parts[2]);
    let a = if has_alpha && parts.len() >= 4 {
        (clamp01(parts[3].trim().parse::<f32>().unwrap_or(1.0)) * 255.0) as u8
    } else { 255 };
    Some(((a as u32) << 24) | ((r as u32) << 16) | ((g as u32) << 8) | b as u32)
}

fn named_color(name: &str) -> Option<u32> {
    // Most common SVG named colours
    Some(match name {
        "black"   => 0xFF000000, "white"   => 0xFFFFFFFF,
        "red"     => 0xFFFF0000, "green"   => 0xFF008000,
        "blue"    => 0xFF0000FF, "yellow"  => 0xFFFFFF00,
        "cyan"    | "aqua"    => 0xFF00FFFF,
        "magenta" | "fuchsia" => 0xFFFF00FF,
        "orange"  => 0xFFFFA500, "purple"  => 0xFF800080,
        "pink"    => 0xFFFFC0CB, "brown"   => 0xFFA52A2A,
        "gray"    | "grey"    => 0xFF808080,
        "darkgray"| "darkgrey"=> 0xFFA9A9A9,
        "lightgray"|"lightgrey"=>0xFFD3D3D3,
        "silver"  => 0xFFC0C0C0, "maroon"  => 0xFF800000,
        "navy"    => 0xFF000080, "teal"    => 0xFF008080,
        "olive"   => 0xFF808000, "lime"    => 0xFF00FF00,
        "darkred" => 0xFF8B0000, "darkblue"=> 0xFF00008B,
        "darkgreen"=>0xFF006400, "darkgoldenrod"=>0xFFB8860B,
        "skyblue" => 0xFF87CEEB, "steelblue"=>0xFF4682B4,
        "coral"   => 0xFFFF7F50, "salmon"  => 0xFFFA8072,
        "gold"    => 0xFFFFD700, "khaki"   => 0xFFF0E68C,
        "lavender"=> 0xFFE6E6FA, "beige"   => 0xFFF5F5DC,
        "ivory"   => 0xFFFFFFF0, "azure"   => 0xFFF0FFFF,
        "wheat"   => 0xFFF5DEB3, "tan"     => 0xFFD2B48C,
        "transparent" => 0x00000000,
        _ => return None,
    })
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

fn inherit_stops(defs: &BTreeMap<String, Def>, href: Option<&str>) -> Vec<GradientStop> {
    href.and_then(|id| defs.get(id)).map(|def| match def {
        Def::LinearGradient(g) => g.stops.clone(),
        Def::RadialGradient(g) => g.stops.clone(),
        Def::Group(_) | Def::Symbol { .. } => Vec::new(),
    }).unwrap_or_default()
}
