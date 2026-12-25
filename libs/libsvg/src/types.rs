// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! Core SVG document types.

use alloc::string::String;
use alloc::vec::Vec;
use alloc::collections::BTreeMap;

// ── Affine Transform ────────────────────────────────────────────────

/// 6-element column-major affine transform matrix.
///
/// `[a, b, c, d, e, f]` applies as:
/// - `x' = a·x + c·y + e`
/// - `y' = b·x + d·y + f`
#[derive(Clone, Copy, Debug)]
pub struct Transform(pub [f32; 6]);

impl Transform {
    /// Identity transform.
    pub const fn identity() -> Self {
        Self([1.0, 0.0, 0.0, 1.0, 0.0, 0.0])
    }

    /// Apply this transform to a 2-D point.
    #[inline]
    pub fn apply(&self, x: f32, y: f32) -> (f32, f32) {
        let [a, b, c, d, e, f] = self.0;
        (a * x + c * y + e, b * x + d * y + f)
    }

    /// Concatenate (multiply): `self` is applied after `parent`.
    pub fn concat(&self, parent: &Transform) -> Transform {
        let [a, b, c, d, e, f] = self.0;
        let [p, q, r, s, t, u] = parent.0;
        Transform([
            a * p + c * q,
            b * p + d * q,
            a * r + c * s,
            b * r + d * s,
            a * t + c * u + e,
            b * t + d * u + f,
        ])
    }

    /// The way back, unless everything falls onto a line or a point.
    pub fn inverse(&self) -> Option<Transform> {
        let [a, b, c, d, e, f] = self.0;
        let det = a * d - b * c;
        if det == 0.0 || !det.is_finite() { return None; }
        Some(Transform([d / det, -b / det, -c / det, a / det,
            (c * f - d * e) / det, (b * e - a * f) / det]))
    }

    /// Parse a transform attribute string into a `Transform`.
    ///
    /// Supports: `matrix(a b c d e f)`, `translate(x[,y])`, `scale(x[,y])`,
    /// `rotate(angle[,cx,cy])`, `skewX(angle)`, `skewY(angle)`.
    pub fn from_str(s: &str) -> Transform {
        let mut result = Transform::identity();
        let mut rest = s.trim();
        while let Some(close) = rest.find(')') {
            let Some(t) = parse_one_transform(&rest[..close]) else { break };
            // SVG transform lists post-multiply each successive matrix.
            result = result.concat(&t);
            rest = rest[close + 1..].trim_start_matches([' ', ',', '\t', '\n', '\r']);
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::Transform;

    #[test]
    fn chained_transforms_consume_only_the_current_operation() {
        let t = Transform::from_str("translate(10 20), scale(2) translate(3, -4)");
        assert_eq!(t.apply(1., 2.), (18., 16.));
        assert_eq!(Transform::from_str(")translate(1)").apply(0., 0.), (0., 0.));
        assert_eq!(Transform::from_str("scale(2) rotate(").apply(1., 1.), (2., 2.));
    }
}

fn parse_one_transform(s: &str) -> Option<Transform> {
    let (name, args_str) = s.split_once('(')?;
    let name = name.trim();
    let args = parse_floats(args_str);

    match name {
        "matrix" if args.len() >= 6 => Some(Transform([
            args[0], args[1], args[2], args[3], args[4], args[5],
        ])),
        "translate" if !args.is_empty() => {
            let tx = args[0];
            let ty = if args.len() >= 2 { args[1] } else { 0.0 };
            Some(Transform([1.0, 0.0, 0.0, 1.0, tx, ty]))
        }
        "scale" if !args.is_empty() => {
            let sx = args[0];
            let sy = if args.len() >= 2 { args[1] } else { sx };
            Some(Transform([sx, 0.0, 0.0, sy, 0.0, 0.0]))
        }
        "rotate" if !args.is_empty() => {
            let angle = args[0].to_radians();
            let (sin, cos) = (libm_sin(angle), libm_cos(angle));
            if args.len() >= 3 {
                let cx = args[1];
                let cy = args[2];
                // rotate around (cx,cy)
                Some(Transform([
                    cos, sin, -sin, cos,
                    cx - cos * cx + sin * cy,
                    cy - sin * cx - cos * cy,
                ]))
            } else {
                Some(Transform([cos, sin, -sin, cos, 0.0, 0.0]))
            }
        }
        "skewX" if !args.is_empty() => {
            let t = libm_tan(args[0].to_radians());
            Some(Transform([1.0, 0.0, t, 1.0, 0.0, 0.0]))
        }
        "skewY" if !args.is_empty() => {
            let t = libm_tan(args[0].to_radians());
            Some(Transform([1.0, t, 0.0, 1.0, 0.0, 0.0]))
        }
        _ => None,
    }
}

// ── Paint / Style ────────────────────────────────────────────────────

/// How a shape surface is painted.
#[derive(Clone)]
pub enum Paint {
    /// Transparent / not painted.
    None,
    /// Solid ARGB8888 colour.
    Color(u32),
    /// Reference to a gradient or pattern defined in `<defs>`.
    Url(String),
}

/// CSS fill-rule.
#[derive(Clone, Copy, PartialEq)]
pub enum FillRule {
    NonZero,
    EvenOdd,
}

/// SVG stroke-linecap.
#[derive(Clone, Copy)]
pub enum LineCap {
    Butt,
    Round,
    Square,
}

/// SVG stroke-linejoin.
#[derive(Clone, Copy)]
pub enum LineJoin {
    Miter,
    Round,
    Bevel,
}

/// Resolved style for a single SVG element.
#[derive(Clone)]
pub struct Style {
    pub fill: Paint,
    pub fill_opacity: f32,
    pub fill_rule: FillRule,
    pub stroke: Paint,
    pub stroke_width: f32,
    pub stroke_opacity: f32,
    pub stroke_linecap: LineCap,
    pub stroke_linejoin: LineJoin,
    pub stroke_miterlimit: f32,
    /// Lengths of dashes and gaps by turns, or nothing for a solid line.
    pub stroke_dash: Vec<f32>,
    pub stroke_dashoffset: f32,
    /// Counts instead of `fill_rule` inside a clip path.
    pub clip_rule: FillRule,
    /// Names of the clip path and the mask. They are not inherited.
    pub clip: Option<String>,
    pub mask: Option<String>,
    pub opacity: f32,
    pub display: bool,
}

impl Default for Style {
    fn default() -> Self {
        Style {
            fill: Paint::Color(0xFF000000),
            fill_opacity: 1.0,
            fill_rule: FillRule::NonZero,
            stroke: Paint::None,
            stroke_width: 1.0,
            stroke_opacity: 1.0,
            stroke_linecap: LineCap::Butt,
            stroke_linejoin: LineJoin::Miter,
            stroke_miterlimit: 4.0,
            stroke_dash: Vec::new(),
            stroke_dashoffset: 0.0,
            clip_rule: FillRule::NonZero,
            clip: None,
            mask: None,
            opacity: 1.0,
            display: true,
        }
    }
}

// ── Path commands ────────────────────────────────────────────────────

/// A single SVG path drawing command.
#[derive(Clone)]
pub enum PathCmd {
    MoveTo(f32, f32),
    LineTo(f32, f32),
    CubicTo(f32, f32, f32, f32, f32, f32),   // cp1x,cp1y, cp2x,cp2y, x,y
    QuadTo(f32, f32, f32, f32),               // cpx,cpy, x,y
    ArcTo {
        rx: f32, ry: f32, x_rot: f32,
        large: bool, sweep: bool,
        x: f32, y: f32,
    },
    ClosePath,
}

// ── Gradient types ───────────────────────────────────────────────────

/// Gradient stop: (offset in [0,1], ARGB colour).
pub type GradientStop = (f32, u32);

/// Gradient coordinate space.
#[derive(Clone, Copy, PartialEq)]
pub enum GradientUnits {
    /// Coordinates relative to the object bounding box (0..1).
    ObjectBoundingBox,
    /// Coordinates in user (SVG canvas) space.
    UserSpace,
}

/// How gradient colours extend beyond their defined range.
#[derive(Clone, Copy)]
pub enum Spread {
    Pad,
    Reflect,
    Repeat,
}

/// SVG linear gradient definition.
#[derive(Clone)]
pub struct LinearGradient {
    pub x1: f32, pub y1: f32,
    pub x2: f32, pub y2: f32,
    pub units: GradientUnits,
    pub stops: Vec<GradientStop>,
    pub xform: Transform,
    pub spread: Spread,
}

/// SVG radial gradient definition.
#[derive(Clone)]
pub struct RadialGradient {
    pub cx: f32, pub cy: f32, pub r: f32,
    pub fx: f32, pub fy: f32,
    pub units: GradientUnits,
    pub stops: Vec<GradientStop>,
    pub xform: Transform,
    pub spread: Spread,
}

/// A definition stored in `<defs>`.
#[derive(Clone)]
pub enum Def {
    LinearGradient(LinearGradient),
    RadialGradient(RadialGradient),
}

// ── SVG Document elements ────────────────────────────────────────────

/// A renderable SVG element.
#[derive(Clone)]
pub enum Element {
    Path {
        cmds: Vec<PathCmd>,
        style: Style,
        transform: Transform,
    },
    Rect {
        x: f32, y: f32, w: f32, h: f32,
        rx: f32, ry: f32,
        style: Style,
        transform: Transform,
    },
    Circle {
        cx: f32, cy: f32, r: f32,
        style: Style,
        transform: Transform,
    },
    Ellipse {
        cx: f32, cy: f32, rx: f32, ry: f32,
        style: Style,
        transform: Transform,
    },
    Line {
        x1: f32, y1: f32, x2: f32, y2: f32,
        style: Style,
        transform: Transform,
    },
    Polyline {
        pts: Vec<(f32, f32)>,
        style: Style,
        transform: Transform,
    },
    Polygon {
        pts: Vec<(f32, f32)>,
        style: Style,
        transform: Transform,
    },
    Group {
        elements: Vec<Element>,
        transform: Transform,
        opacity: f32,
        clip: Option<String>,
        mask: Option<String>,
    },
}

impl Element {
    /// Style and transform of a shape.
    pub fn look(&mut self) -> Option<(&mut Style, &mut Transform)> {
        match self {
            Element::Path { style, transform, .. } | Element::Rect { style, transform, .. }
            | Element::Circle { style, transform, .. } | Element::Ellipse { style, transform, .. }
            | Element::Line { style, transform, .. } | Element::Polyline { style, transform, .. }
            | Element::Polygon { style, transform, .. } => Some((style, transform)),
            Element::Group { .. } => None,
        }
    }
}

/// The content of a `<clipPath>` or `<mask>`.
#[derive(Clone)]
pub struct Stencil {
    pub elements: Vec<Element>,
    /// The content is measured in shares of the box of what it is used for.
    pub in_box: bool,
    pub transform: Transform,
    /// A stencil may be cut itself.
    pub clip: Option<String>,
    pub mask: Option<String>,
    /// Only of masks.
    pub region: Option<MaskRegion>,
}

#[derive(Clone, Copy)]
pub struct MaskRegion {
    /// Position and size.
    pub area: [f32; 4],
    pub in_box: bool,
    /// The brightness counts, not only the opacity.
    pub luminance: bool,
}

/// `preserveAspectRatio` (SVG 2, 8.7).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fit {
    /// The share of the free space on the left and at the top, or None to stretch.
    pub align: Option<(f32, f32)>,
    /// Cover the viewport instead of staying inside.
    pub slice: bool,
}

impl Fit {
    pub fn parse(text: Option<&str>) -> Fit {
        let mut fit = Fit { align: Some((0.5, 0.5)), slice: false };
        for word in text.unwrap_or("").split_ascii_whitespace() {
            let share = |min: &str, max: &str| if word.contains(min) { 0.0 } else if word.contains(max) { 1.0 } else { 0.5 };
            match word {
                "none" => fit.align = None,
                "slice" => fit.slice = true,
                _ if word.starts_with('x') => fit.align = Some((share("xMin", "xMax"), share("YMin", "YMax"))),
                _ => {}
            }
        }
        fit
    }

    /// The transform that brings the view box into a viewport of this size.
    pub fn transform(&self, [x, y, w, h]: [f32; 4], width: f32, height: f32) -> Transform {
        let (mut sx, mut sy) = (width / w, height / h);
        let (mut left, mut top) = (0.0, 0.0);
        if let Some((across, down)) = self.align {
            sx = if self.slice { sx.max(sy) } else { sx.min(sy) };
            sy = sx;
            (left, top) = ((width - w * sx) * across, (height - h * sy) * down);
        }
        Transform([sx, 0.0, 0.0, sy, left - x * sx, top - y * sy])
    }
}


/// Top-level parsed SVG document.
pub struct SvgDoc {
    /// Declared width in pixels (after unit conversion).
    pub width: f32,
    /// Declared height in pixels.
    pub height: f32,
    /// Optional `viewBox="x y w h"`.
    pub view_box: Option<[f32; 4]>,
    /// How the view box is placed in the picture.
    pub fit: Fit,
    pub stencils: BTreeMap<String, Stencil>,
    /// Root-level elements.
    pub elements: Vec<Element>,
    /// Named definitions (gradients, etc.) from `<defs>`.
    pub defs: BTreeMap<String, Def>,
}

// ── Utility: parse a whitespace/comma-separated list of floats ───────

/// Parse a whitespace/comma-separated list of f32 values.
/// Reads up to the first error, as SVG asks for lists of numbers.
pub fn parse_floats(s: &str) -> Vec<f32> {
    number_list(s).0
}

/// The numbers before the first error and whether the whole text was a list.
pub fn number_list(s: &str) -> (Vec<f32>, bool) {
    let mut out = Vec::new();
    let mut pos = 0;
    let bytes = s.as_bytes();
    while pos < bytes.len() {
        // skip separators
        while pos < bytes.len()
            && matches!(bytes[pos], b' ' | b'\t' | b'\n' | b'\r' | b',')
        {
            pos += 1;
        }
        if pos >= bytes.len() {
            break;
        }
        // try to parse a number
        let start = pos;
        // optional sign
        if pos < bytes.len() && matches!(bytes[pos], b'+' | b'-') {
            pos += 1;
        }
        let mut seen_dot = false;
        while pos < bytes.len() {
            let b = bytes[pos];
            if b.is_ascii_digit() {
                pos += 1;
            } else if b == b'.' && !seen_dot {
                seen_dot = true;
                pos += 1;
            } else {
                break;
            }
        }
        // optional exponent
        if pos < bytes.len() && matches!(bytes[pos], b'e' | b'E') {
            pos += 1;
            if pos < bytes.len() && matches!(bytes[pos], b'+' | b'-') {
                pos += 1;
            }
            while pos < bytes.len() && bytes[pos].is_ascii_digit() {
                pos += 1;
            }
        }
        match s.get(start..pos).and_then(|number| number.parse::<f32>().ok()) {
            Some(number) => out.push(number),
            None => return (out, false),
        }
    }
    (out, true)
}

// ── Minimal libm shims (no_std compatible) ───────────────────────────

/// sin(x) via Taylor series — sufficient for transforms.
pub fn libm_sin(x: f32) -> f32 {
    // Reduce to [-pi, pi]
    let pi = core::f32::consts::PI;
    let mut x = x % (2.0 * pi);
    if x > pi { x -= 2.0 * pi; }
    if x < -pi { x += 2.0 * pi; }
    // Fold into [-π/2, π/2] so a quarter turn preserves a zero
    // cosine and stroke endpoints don't drift during a rotation.
    let half_pi = core::f32::consts::FRAC_PI_2;
    if x > half_pi { x = pi - x; }
    if x < -half_pi { x = -pi - x; }
    // Terms through x¹¹ keep diameter arcs from drifting off center.
    let x2 = x * x;
    let tail = 1.0 - x2 / 72.0 * (1.0 - x2 / 110.0);
    x * (1.0 - x2 / 6.0 * (1.0 - x2 / 20.0 * (1.0 - x2 / 42.0 * tail)))
}

/// cos(x) = sin(x + π/2).
pub fn libm_cos(x: f32) -> f32 {
    libm_sin(x + core::f32::consts::FRAC_PI_2)
}

/// tan(x) = sin(x)/cos(x).
pub fn libm_tan(x: f32) -> f32 {
    let s = libm_sin(x);
    let c = libm_cos(x);
    if c.abs() < 1e-10 { 1e10 } else { s / c }
}

/// sqrt(x) via Newton-Raphson.
pub fn libm_sqrt(x: f32) -> f32 {
    if x <= 0.0 { return 0.0; }
    if !x.is_finite() { return x; }
    // Halve the unbiased exponent before Newton refinement. Starting at
    // x loses precision for both tiny radii and large transform factors.
    if x < f32::MIN_POSITIVE {
        return libm_sqrt(x * 16777216.0) / 4096.0;
    }
    let mut g = f32::from_bits((x.to_bits() >> 1) + (127 << 22));
    for _ in 0..3 {
        g = 0.5 * (g + x / g);
    }
    g
}

/// Clamp `x` to `[0.0, 1.0]` (no_std replacement for `f32::clamp`).
#[inline(always)]
pub fn clamp01(x: f32) -> f32 {
    if x < 0.0 { 0.0 } else if x > 1.0 { 1.0 } else { x }
}

/// floor(x) — largest integer ≤ x.
pub fn libm_floor(x: f32) -> f32 {
    let i = x as i32;
    let f = i as f32;
    if x < f { f - 1.0 } else { f }
}

/// ceil(x) — smallest integer ≥ x.
pub fn libm_ceil(x: f32) -> f32 {
    let i = x as i32;
    let f = i as f32;
    if x > f { f + 1.0 } else { f }
}

/// acos(x) via acos(x) = atan2(sqrt(1−x²), x).
pub fn libm_acos(x: f32) -> f32 {
    // Clamp to valid domain.
    let x = if x < -1.0 { -1.0 } else if x > 1.0 { 1.0 } else { x };
    libm_atan2(libm_sqrt(1.0 - x * x), x)
}

/// atan2(y, x) using polynomial approximation.
pub fn libm_atan2(y: f32, x: f32) -> f32 {
    let pi = core::f32::consts::PI;
    if x == 0.0 {
        if y > 0.0 { return pi / 2.0; }
        if y < 0.0 { return -pi / 2.0; }
        return 0.0;
    }
    // Reduce to the first octant. The direct y/x approximation loses
    // almost a quarter turn on near-vertical radii.
    let (a, b) = (x.abs(), y.abs());
    let r = a.min(b) / a.max(b);
    let z = r * r;
    let mut angle = r * (0.999866 + z * (-0.3302995 + z * (0.180141
        + z * (-0.085133 + z * 0.0208351))));
    if b > a { angle = core::f32::consts::FRAC_PI_2 - angle; }
    if x < 0.0 { angle = pi - angle; }
    if y < 0.0 { -angle } else { angle }
}
