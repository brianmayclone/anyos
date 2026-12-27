//! Gradients (CSS Images 4, section 3): parsing, and placing on a box.
mod first_spelling;

use super::font_size::FontSize;
use alloc::vec::Vec;

use super::engine::{split_comma_respecting_parens, split_transform_component_list};
use super::lengths::{resolve_fine_length, viewport};
use crate::css::{ln_approx, powf_approx, srgb_to_oklab, oklab_to_srgb, CssValue, Property};

/// Positions on the gradient line run from 0 to `LINE`.
pub const LINE: i32 = 10000;

/// Pixels plus a share (0 to 1) of the reference length.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GradientLength {
    px: f32,
    share: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum StopColor {
    Rgb(u32),
    Current,
    /// The position where the neighbours are mixed in equal parts.
    Hint,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Stop {
    color: StopColor,
    at: Option<GradientLength>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Shape {
    Angle(f32),
    /// Towards a corner: right, bottom.
    Corner(bool, bool),
    Radial { circle: bool, size: Size, center: [GradientLength; 2] },
    Conic { from: f32, center: [GradientLength; 2] },
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Size {
    Side { far: bool },
    Corner { far: bool },
    Explicit([GradientLength; 2]),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Gradient {
    shape: Shape,
    stops: Vec<Stop>,
    repeating: bool,
    /// Colors mix in Oklab rather than in sRGB.
    oklab: bool,
}

/// A stop with its final color and position.
#[derive(Clone, Debug, PartialEq)]
pub struct GradientStop {
    pub color: u32,
    pub position: i32,
}

/// Geometry in pixels of the box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PlacedShape {
    Linear { angle: f32 },
    Radial { center: [i32; 2], radii: [i32; 2] },
    Conic { from: f32, center: [i32; 2] },
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlacedGradient {
    pub shape: PlacedShape,
    pub stops: Vec<GradientStop>,
}

fn length(text: &str, font_size: FontSize) -> Option<GradientLength> {
    if !text.starts_with(|c: char| c.is_ascii_digit() || matches!(c, '+' | '-' | '.'))
        && !text.ends_with(')')
    {
        return None;
    }
    let mut value = crate::css::parse_value(&Property::Width, text);
    if let CssValue::ViewportMath(raw) = &value {
        let basis = crate::css::MathBasis { viewport: viewport(), font_size, root_font_size: FontSize::MEDIUM };
        value = crate::css::resolve_math(raw, basis);
    }
    match value {
        CssValue::Percentage(percent) => Some(GradientLength { px: 0.0, share: percent as f32 / 10000.0 }),
        CssValue::Calc(px, percent) =>
            Some(GradientLength { px: px as f32 / 100.0, share: percent as f32 / 10000.0 }),
        CssValue::Length(..) =>
            Some(GradientLength { px: resolve_fine_length(&value, font_size, FontSize::MEDIUM)? as f32 / 100.0, share: 0.0 }),
        _ => None,
    }
}

fn angle(text: &str) -> Option<f32> {
    for (unit, degrees) in [("deg", 1.0), ("grad", 0.9), ("rad", 180.0 / core::f32::consts::PI), ("turn", 360.0)] {
        if let Some(value) = text.strip_suffix(unit).and_then(|value| value.parse::<f32>().ok()) {
            return value.is_finite().then_some(value * degrees);
        }
    }
    None
}

fn position(words: &[&str], font_size: FontSize) -> Option<[GradientLength; 2]> {
    const MIDDLE: GradientLength = GradientLength { px: 0.0, share: 0.5 };
    let mut out = [None; 2];
    let mut index = 0;
    while index < words.len() {
        let edge = match words[index] {
            "left" => Some((0, 0.0)),
            "right" => Some((0, 1.0)),
            "top" => Some((1, 0.0)),
            "bottom" => Some((1, 1.0)),
            _ => None,
        };
        if let Some((axis, share)) = edge {
            let mut at = GradientLength { px: 0.0, share };
            // `right 10px` counts from that edge.
            let offset = words.get(index + 1).filter(|_| words.len() > 2).and_then(|word| length(word, font_size));
            if let Some(offset) = offset {
                let sign = 1.0 - 2.0 * share;
                at = GradientLength { px: sign * offset.px, share: share + sign * offset.share };
                index += 1;
            }
            out[axis] = Some(at);
        } else if words[index] != "center" {
            let axis = usize::from(out[0].is_some() || index > 0 && words[index - 1] == "center");
            out[axis] = Some(length(words[index], font_size)?);
        }
        index += 1;
    }
    Some(out.map(|at| at.unwrap_or(MIDDLE)))
}

impl Gradient {
    /// `text` is the whole function in lower case.
    pub fn parse(text: &str, font_size: FontSize) -> Option<Self> {
        if text.starts_with("-webkit-gradient(") {
            return Self::parse(&first_spelling::translated(text)?, font_size);
        }
        let (name, inner) = text.strip_suffix(')')?.split_once('(')?;
        let (repeating, kind) = match name.strip_prefix("repeating-") {
            Some(kind) => (true, kind),
            None => (false, name),
        };
        // The older spelling counts angles from the right against the clock
        // and names the side it starts from (Compatibility, section 3.2).
        let old = name.strip_prefix("-webkit-").and_then(|name| match name {
            "linear-gradient" => Some(false),
            "repeating-linear-gradient" => Some(true),
            _ => None,
        });
        let (repeating, kind) = old.map_or((repeating, kind), |repeating| (repeating, "linear-gradient"));
        let parts = split_comma_respecting_parens(inner);
        let conic = kind == "conic-gradient";
        let mut words = split_transform_component_list(parts.first()?);
        let mut oklab = false;
        let mut prelude = false;
        if let Some(at) = words.iter().position(|&word| word == "in") {
            oklab = words.get(at + 1).is_some_and(|space| space.starts_with("ok"));
            let end = if words.get(at + 3) == Some(&"hue") { at + 4 } else { at + 2 };
            words.drain(at..end.min(words.len()));
            prelude = true;
        }
        let middle = position(&[], font_size)?;
        let (before, center) = match words.iter().position(|&word| word == "at") {
            Some(at) if kind != "linear-gradient" => {
                prelude = true;
                (&words[..at], position(&words[at + 1..], font_size)?)
            }
            _ => (&words[..], middle),
        };
        let shape = match kind {
            "linear-gradient" if old.is_some() => {
                let has = |side| before.contains(&side);
                prelude = true;
                match before {
                    [turn] if angle(turn).is_some() => Shape::Angle((450.0 - angle(turn)? % 360.0) % 360.0),
                    ["top"] => Shape::Angle(180.0),
                    ["right"] => Shape::Angle(270.0),
                    ["bottom"] => Shape::Angle(0.0),
                    ["left"] => Shape::Angle(90.0),
                    [_, _] if has("left") != has("right") && has("top") != has("bottom") => Shape::Corner(has("left"), has("top")),
                    ["to", ..] => return None,
                    _ => {
                        prelude = false;
                        Shape::Angle(180.0)
                    }
                }
            }
            "linear-gradient" => match before {
                [turn] if angle(turn).is_some() => {
                    prelude = true;
                    Shape::Angle(angle(turn)?)
                }
                ["to", sides @ ..] => {
                    prelude = true;
                    match sides {
                        ["top"] => Shape::Angle(0.0),
                        ["right"] => Shape::Angle(90.0),
                        ["bottom"] => Shape::Angle(180.0),
                        ["left"] => Shape::Angle(270.0),
                        [a, b] => {
                            let has = |side| *a == side || *b == side;
                            if has("left") == has("right") || has("top") == has("bottom") {
                                return None;
                            }
                            Shape::Corner(has("right"), has("bottom"))
                        }
                        _ => return None,
                    }
                }
                _ => Shape::Angle(180.0),
            },
            "radial-gradient" => {
                let (mut circle, mut size, mut lengths) = (None, None, Vec::new());
                let known = before.iter().all(|&word| {
                    match word {
                        "circle" => circle = Some(true),
                        "ellipse" => circle = Some(false),
                        "closest-side" => size = Some(Size::Side { far: false }),
                        "farthest-side" => size = Some(Size::Side { far: true }),
                        "closest-corner" => size = Some(Size::Corner { far: false }),
                        "farthest-corner" => size = Some(Size::Corner { far: true }),
                        _ => match length(word, font_size) {
                            Some(length) => lengths.push(length),
                            None => return false,
                        },
                    }
                    true
                });
                if known && !before.is_empty() {
                    prelude = true;
                    size = match lengths[..] {
                        [] => size,
                        [one] => Some(Size::Explicit([one; 2])),
                        [x, y] => Some(Size::Explicit([x, y])),
                        _ => return None,
                    };
                }
                Shape::Radial {
                    circle: circle.unwrap_or(lengths.len() == 1),
                    size: size.unwrap_or(Size::Corner { far: true }),
                    center,
                }
            }
            "conic-gradient" => {
                let from = match before {
                    ["from", turn] => {
                        prelude = true;
                        angle(turn)?
                    }
                    _ => 0.0,
                };
                Shape::Conic { from, center }
            }
            _ => return None,
        };

        let mut stops: Vec<Stop> = Vec::new();
        for part in &parts[usize::from(prelude)..] {
            let mut color = None;
            let mut places = [None; 2];
            let mut count = 0;
            for word in split_transform_component_list(part) {
                let at = match angle(word) {
                    Some(turn) if conic => Some(GradientLength { px: 0.0, share: turn / 360.0 }),
                    _ => length(word, font_size),
                };
                if at.is_some() && count < 2 {
                    places[count] = at;
                    count += 1;
                } else if color.is_none() {
                    color = Some(if word == "currentcolor" {
                        StopColor::Current
                    } else {
                        StopColor::Rgb(crate::css::try_parse_color_pub(word)
                            .or_else(|| crate::css::named_color_pub(word))?)
                    });
                } else {
                    return None;
                }
            }
            match color {
                Some(color) => {
                    stops.push(Stop { color, at: places[0] });
                    if places[1].is_some() {
                        stops.push(Stop { color, at: places[1] });
                    }
                }
                // Hints stand between two colors.
                None if count == 1 && stops.last().is_some_and(|stop| stop.color != StopColor::Hint) =>
                    stops.push(Stop { color: StopColor::Hint, at: places[0] }),
                None => return None,
            }
        }
        if stops.is_empty() || stops.last().is_some_and(|stop| stop.color == StopColor::Hint) {
            return None;
        }
        Some(Self { shape, stops, repeating, oklab })
    }

    /// Settle colors and positions for a box of this size.
    pub fn place(&self, w: i32, h: i32, current: u32) -> PlacedGradient {
        let (width, height) = (w.max(1) as f32, h.max(1) as f32);
        let at = |center: [GradientLength; 2]| [
            center[0].px + center[0].share * width,
            center[1].px + center[1].share * height,
        ];
        let (mut shape, length, reach) = match self.shape {
            Shape::Angle(angle) => {
                let length = crate::renderer::gradient_axis(angle, w, h).2;
                (PlacedShape::Linear { angle }, length, 1.0)
            }
            Shape::Corner(right, bottom) => {
                // The middle of the line crosses the two other corners.
                let steep = atan2_degrees(height, width);
                let angle = match (right, bottom) {
                    (true, false) => steep,
                    (true, true) => 180.0 - steep,
                    (false, true) => 180.0 + steep,
                    (false, false) => 360.0 - steep,
                };
                let length = crate::renderer::gradient_axis(angle, w, h).2;
                (PlacedShape::Linear { angle }, length, 1.0)
            }
            Shape::Radial { circle, size, center } => {
                let [x, y] = at(center);
                let near = [x.abs().min((width - x).abs()), y.abs().min((height - y).abs())];
                let far = [x.abs().max((width - x).abs()), y.abs().max((height - y).abs())];
                const DIAGONAL: f32 = core::f32::consts::SQRT_2;
                let radii = match size {
                    Size::Explicit([rx, ry]) => {
                        let rx = rx.px + rx.share * width;
                        [rx, if circle { rx } else { ry.px + ry.share * height }]
                    }
                    Size::Side { far: wide } => {
                        let side = if wide { far } else { near };
                        match (circle, wide) {
                            (true, true) => [side[0].max(side[1]); 2],
                            (true, false) => [side[0].min(side[1]); 2],
                            _ => side,
                        }
                    }
                    Size::Corner { far: wide } => {
                        let side = if wide { far } else { near };
                        if circle {
                            [hypot(side[0], side[1]); 2]
                        } else {
                            [side[0] * DIAGONAL, side[1] * DIAGONAL]
                        }
                    }
                }.map(|radius| radius.max(0.01));
                // How far the box reaches in units of the radii.
                let reach = hypot(far[0] / radii[0], far[1] / radii[1]);
                let shape = PlacedShape::Radial {
                    center: [round(x), round(y)],
                    radii: radii.map(|radius| round(radius).max(1)),
                };
                (shape, radii[0], reach)
            }
            Shape::Conic { from, center } => {
                let [x, y] = at(center);
                (PlacedShape::Conic { from, center: [round(x), round(y)] }, 1.0, 1.0)
            }
        };

        // Positions as shares of the gradient line.
        let mut line: Vec<(StopColor, f32)> = Vec::with_capacity(self.stops.len());
        let count = self.stops.len();
        let known: Vec<Option<f32>> = self.stops.iter().enumerate().map(|(index, stop)| match stop.at {
            Some(at) => Some(at.px / length.max(0.01) + at.share),
            None if index == 0 => Some(0.0),
            None if index + 1 == count => Some(1.0),
            None => None,
        }).collect();
        // Every position is at least that of the ones before it.
        let mut settled = known;
        let mut greatest = f32::MIN;
        for place in settled.iter_mut().flatten() {
            greatest = greatest.max(*place);
            *place = greatest;
        }
        for index in 0..count {
            let place = settled[index].unwrap_or_else(|| {
                let before = line[index - 1].1;
                let next = (index..count).find(|&next| settled[next].is_some()).unwrap_or(count - 1);
                before + (settled[next].unwrap_or(1.0) - before) / (next - index + 1) as f32
            });
            line.push((self.stops[index].color, place));
        }
        let rgb = |color: StopColor| match color {
            StopColor::Rgb(color) => color,
            _ => current,
        };
        let mut colors: Vec<(u32, f32)> = Vec::with_capacity(count);
        for index in 0..count {
            let (color, place) = line[index];
            if color != StopColor::Hint {
                if let Some(&(before, start)) = colors.last().filter(|_| self.oklab && line[index - 1].0 != StopColor::Hint) {
                    let color = rgb(color);
                    if before != color && place > start {
                        for step in 1..8 {
                            let share = step as f32 / 8.0;
                            colors.push((mix(before, color, share, true), start + (place - start) * share));
                        }
                    }
                }
                colors.push((rgb(color), place));
                continue;
            }
            let (Some(&(before, start)), Some(&(after, end))) = (colors.last(), line.get(index + 1)) else { continue };
            let after = rgb(after);
            let middle = (place - start) / (end - start).max(1e-6);
            if middle <= 0.0 {
                colors.push((after, place));
            } else if middle >= 1.0 {
                colors.push((before, place));
            } else {
                // The weight follows a power curve through one half at the hint.
                let power = ln_approx(0.5) / ln_approx(middle as f64);
                for step in 1..12 {
                    let share = step as f32 / 12.0;
                    let weight = powf_approx(share as f64, power) as f32;
                    colors.push((mix(before, after, weight, self.oklab), start + (end - start) * share));
                }
            }
        }

        let (first, last) = (colors[0].1, colors[colors.len() - 1].1);
        let mut end = reach.max(1.0);
        if self.repeating {
            let period = last - first;
            if period * length < 0.05 || period <= 0.0 {
                let color = colors[colors.len() - 1].0;
                colors = alloc::vec![(color, 0.0)];
            } else {
                let from = floor(-first / period);
                let to = floor((end - first) / period) + 1;
                let room = 4096 / colors.len() as i32;
                let single = core::mem::take(&mut colors);
                for turn in from..to.min(from.saturating_add(room)) {
                    colors.extend(single.iter().map(|&(color, place)| (color, place + turn as f32 * period)));
                }
            }
        } else {
            end = last.clamp(1.0, end);
        }
        // Rays longer than the radius still need their colors.
        if let PlacedShape::Radial { radii, .. } = &mut shape {
            if end > 1.0 {
                *radii = radii.map(|radius| round(radius as f32 * end).max(1));
                colors.iter_mut().for_each(|(_, place)| *place /= end);
            }
        }
        let stops = colors.into_iter().map(|(color, place)| GradientStop {
            color,
            position: round((place * LINE as f32).clamp(-1e8, 1e8)),
        }).collect();
        PlacedGradient { shape, stops }
    }

    /// The color at a share of the line, for text runs.
    pub fn sample(&self, at: i32, current: u32) -> u32 {
        crate::renderer::interpolate_gradient_color(&self.place(1000, 1000, current).stops, at)
    }
}

fn round(value: f32) -> i32 {
    (if value < 0.0 { value - 0.5 } else { value + 0.5 }) as i32
}

fn floor(value: f32) -> i32 {
    let whole = value as i32;
    whole - i32::from((whole as f32) > value)
}

fn hypot(x: f32, y: f32) -> f32 {
    let square = x * x + y * y;
    if square <= 0.0 {
        return 0.0;
    }
    // Halve the exponent for a first guess, then Newton's method.
    let mut root = f32::from_bits((square.to_bits() >> 1) + 0x1fbd_1df5);
    for _ in 0..3 {
        root = 0.5 * (root + square / root);
    }
    root
}

/// Angle of a vector in degrees, 0 to 360.
pub fn atan2_degrees(y: f32, x: f32) -> f32 {
    let (ax, ay) = (x.abs(), y.abs());
    if ax == 0.0 && ay == 0.0 {
        return 0.0;
    }
    let ratio = ax.min(ay) / ax.max(ay);
    let square = ratio * ratio;
    // Minimax polynomial, off by at most 0.01 degrees.
    let radians = ratio * (0.999_866 + square * (-0.330_299_5 + square * (0.180_141 + square * (-0.085_156_4 + square * 0.020_845_1))));
    let base = radians * 180.0 / core::f32::consts::PI;
    let base = if ay > ax { 90.0 - base } else { base };
    match (x >= 0.0, y >= 0.0) {
        (true, true) => base,
        (false, true) => 180.0 - base,
        (false, false) => 180.0 + base,
        (true, false) => 360.0 - base,
    }
}

/// Mix with premultiplied alpha.
fn mix(from: u32, to: u32, share: f32, oklab: bool) -> u32 {
    let alpha = |color: u32| (color >> 24) as f64 / 255.0;
    let share = share as f64;
    let (near, far) = (alpha(from) * (1.0 - share), alpha(to) * share);
    let total = near + far;
    if total <= 0.0 {
        return 0;
    }
    let parts = |color: u32| [16, 8, 0].map(|shift| ((color >> shift) & 255) as f64 / 255.0);
    let (mut a, mut b) = (parts(from), parts(to));
    if oklab {
        (a, b) = (srgb_to_oklab(a), srgb_to_oklab(b));
    }
    let made: [f64; 3] = core::array::from_fn(|index| (a[index] * near + b[index] * far) / total);
    let byte = |value: f64| (value * 255.0 + 0.5).clamp(0.0, 255.0) as u32;
    let (r, g, b) = if oklab { oklab_to_srgb(made[0], made[1], made[2]) } else { (byte(made[0]), byte(made[1]), byte(made[2])) };
    byte(total) << 24 | r << 16 | g << 8 | b
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stops(css: &str, w: i32, h: i32) -> Vec<(u32, i32)> {
        let placed = Gradient::parse(css, FontSize::MEDIUM).unwrap().place(w, h, 0xff123456);
        placed.stops.iter().map(|stop| (stop.color, stop.position)).collect()
    }

    #[test]
    fn stops_take_two_places_lengths_and_the_current_color() {
        const RED: u32 = 0xffff0000;
        const BLUE: u32 = 0xff0000ff;
        assert_eq!(stops("linear-gradient(red 25%, blue 0 75%, red 0)", 10, 10),
            [(RED, 2500), (BLUE, 2500), (BLUE, 7500), (RED, 7500)]);
        assert_eq!(stops("linear-gradient(90deg, red 0 calc(100% - 20px), currentcolor 100%)", 200, 10),
            [(RED, 0), (RED, 9000), (0xff123456, 10000)]);
        assert_eq!(stops("linear-gradient(red, blue 1em, red, blue)", 10, 160),
            [(RED, 0), (BLUE, 1000), (RED, 5500), (BLUE, 10000)]);
        assert_eq!(stops("repeating-linear-gradient(90deg, red 0 10px, blue 0 20px)", 40, 10).len(), 12);
        for wrong in ["linear-gradient(red, 20%)", "linear-gradient(to top bottom, red, blue)", "linear-gradient(red 1px 2px 3px, blue)"] {
            assert!(Gradient::parse(wrong, FontSize::MEDIUM).is_none(), "{wrong}");
        }
    }

    #[test]
    fn the_older_spelling_starts_from_the_named_side() {
        let place = |css: &str| Gradient::parse(css, FontSize::MEDIUM).map(|gradient| gradient.place(20, 10, 0xFF000000));
        for (old, new) in [("top", "to bottom"), ("left", "to right"), ("top left", "to bottom right"), ("315deg", "135deg"),
            ("0deg", "90deg"), ("90deg", "0deg"), ("red", "red")] {
            let (old, new) = (format!("-webkit-linear-gradient({old}, red, blue)"), format!("linear-gradient({new}, red, blue)"));
            let same = place(&old).is_some_and(|old| old == place(&new).unwrap());
            assert!(same, "{old}");
        }
        assert!(place("-webkit-linear-gradient(to top, red, blue)").is_none());
        assert!(place("-webkit-repeating-linear-gradient(top, red, blue 2px)").is_some());
    }

    #[test]
    fn radial_sizes_and_corners_follow_the_box() {
        let shape = |css: &str| Gradient::parse(css, FontSize::MEDIUM).unwrap().place(200, 100, 0).shape;
        let radial = |center, radii| PlacedShape::Radial { center, radii };
        assert_eq!(shape("radial-gradient(red, blue)"), radial([100, 50], [141, 71]));
        assert_eq!(shape("radial-gradient(circle, red, blue)"), radial([100, 50], [112, 112]));
        assert_eq!(shape("radial-gradient(circle closest-side at 20px 50%, red, blue)"), radial([20, 50], [20, 20]));
        assert_eq!(shape("radial-gradient(30px 10px at right 10px top, red, blue)"), radial([190, 0], [30, 10]));
        assert_eq!(shape("radial-gradient(30px at center, red, blue)"), radial([100, 50], [30, 30]));
        let PlacedShape::Linear { angle } = shape("linear-gradient(to top right, red, blue)") else { panic!() };
        assert!((angle - 26.57).abs() < 0.05, "{angle}");
    }

    #[test]
    fn transparent_ends_keep_their_hue() {
        assert_eq!(mix(0xffff0000, 0, 0.5, false), 0x80ff0000);
        assert_eq!(mix(0xffffffff, 0xff000000, 0.0, true), 0xffffffff);
        assert_eq!(crate::renderer::interpolate_gradient_color(
            &[GradientStop { color: 0xffff0000, position: 0 }, GradientStop { color: 0, position: 10000 }], 5000) & 0xffffff, 0xff0000);
    }
}
