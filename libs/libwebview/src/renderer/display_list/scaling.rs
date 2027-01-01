use super::*;
use crate::renderer::types::{BorderSides, DrawTransform};

/// The part of a transform that enlarges. Shapes, texts and images are drawn
/// in their final size, which keeps them sharp, and only then turned.
/// Everything else is drawn as it is and transformed as a picture.
#[derive(Clone, Copy)]
pub(super) struct Scaling {
    x: f32,
    y: f32,
    tx: f32,
    ty: f32,
}

/// Halves go up, also those that a turn made a little smaller.
fn round(value: f32) -> i32 {
    raster::floor_f32(value + 0.501)
}

impl Scaling {
    pub(super) fn of(transform: &DrawTransform) -> Option<Self> {
        let DrawTransform { x: [x, turned_x], y: [turned_y, y], tx, ty } = *transform;
        (x > 0.0 && y > 0.0 && turned_x.abs().max(turned_y.abs()) < 0.0005).then_some(Self { x, y, tx, ty })
    }

    /// Take the enlargement out of a transform that also turns or mirrors.
    /// None if there is none, or if the axes do not stay at right angles.
    pub(super) fn split(transform: &DrawTransform) -> Option<Self> {
        let length = |[a, b]: [f32; 2]| libjs::vm::native_math::sqrt_f64((a * a + b * b) as f64) as f32;
        let (x, y) = (length(transform.x), length(transform.y));
        let across = transform.x[0] * transform.y[0] + transform.x[1] * transform.y[1];
        let enlarges = (x - 1.0).abs().max((y - 1.0).abs()) > 0.0005;
        (enlarges && x > 0.0 && y > 0.0 && across.abs() < 0.0005 * x * y).then_some(Self { x, y, tx: 0.0, ty: 0.0 })
    }

    /// What is left of the transform for a drawing that began at `from` and
    /// now begins at `to`.
    pub(super) fn rest(self, transform: DrawTransform, from: (i32, i32), to: (i32, i32)) -> DrawTransform {
        let x = transform.x.map(|part| part / self.x);
        let y = transform.y.map(|part| part / self.y);
        let (px, py) = transform.map(from.0 as f32, from.1 as f32);
        let (qx, qy) = (to.0 as f32, to.1 as f32);
        DrawTransform { x, y, tx: px - qx * x[0] - qy * y[0], ty: py - qx * x[1] - qy * y[1] }
    }

    /// Circles stay circles.
    fn even(self) -> bool {
        (self.x - self.y).abs() < 0.0005
    }

    pub(super) fn rect(self, (x, y, w, h): (i32, i32, i32, i32)) -> (i32, i32, i32, i32) {
        let span = |start: i32, size: i32, scale: f32, shift: f32| {
            let from = round(start as f32 * scale + shift);
            let to = round(start.saturating_add(size) as f32 * scale + shift);
            (from, to.saturating_sub(from).max(i32::from(size > 0)))
        };
        let ((x, w), (y, h)) = (span(x, w, self.x, self.tx), span(y, h, self.y, self.ty));
        (x, y, w, h)
    }

    /// None if the corners would not be circles any more.
    pub(super) fn radii(self, radii: [i32; 4]) -> Option<[i32; 4]> {
        (self.even() || radii == [0; 4]).then(|| radii.map(|radius| round(radius as f32 * self.x)))
    }

    /// Lines never disappear.
    fn line(width: i32, scale: f32) -> i32 {
        if width <= 0 { width } else { round(width as f32 * scale).max(1) }
    }

    fn widths(self, [top, right, bottom, left]: [i32; 4]) -> [i32; 4] {
        [Self::line(top, self.y), Self::line(right, self.x), Self::line(bottom, self.y), Self::line(left, self.x)]
    }

    pub(super) fn layer(self, layer: &mut MaskLayer) {
        layer.clip_rect = self.rect(layer.clip_rect);
        layer.origin_rect = self.rect(layer.origin_rect);
        layer.scale = [round(layer.scale[0] as f32 * self.x), round(layer.scale[1] as f32 * self.y)];
    }

    /// Enlarge the drawing itself. False if nothing was done because that is
    /// not possible.
    pub(super) fn apply(self, kind: &mut DrawKind) -> bool {
        match kind {
            DrawKind::Rect { .. } => {}
            DrawKind::RoundedRect { radii, .. } => {
                let Some(new) = self.radii(*radii) else { return false };
                *radii = new;
            }
            DrawKind::BackdropBlur { radius, radii } => {
                let Some(new) = self.radii(*radii) else { return false };
                *radii = new;
                *radius = round(*radius as f32 * self.x).clamp(1, 64);
            }
            DrawKind::RoundedBorder { radii, widths, .. } => {
                let Some(new) = self.radii(*radii) else { return false };
                *radii = new;
                *widths = self.widths(*widths);
            }
            DrawKind::BorderSides(sides) => {
                let BorderSides { widths, radii, dashes, .. } = &mut **sides;
                let Some(new) = self.radii(*radii) else { return false };
                *radii = new;
                *widths = self.widths(*widths);
                for (at, (dash, gap)) in dashes.iter_mut().enumerate() {
                    let along = if at % 2 == 0 { self.x } else { self.y };
                    (*dash, *gap) = (Self::line(*dash, along), Self::line(*gap, along));
                }
            }
            DrawKind::Triangle { p0, p1, p2, .. } => {
                for point in [p0, p1, p2] {
                    *point = (round(point.0 as f32 * self.x), round(point.1 as f32 * self.y));
                }
            }
            DrawKind::DashedLine { dash_len, gap_len, vertical, .. } => {
                let along = if *vertical { self.y } else { self.x };
                (*dash_len, *gap_len) = (Self::line(*dash_len, along), Self::line(*gap_len, along));
            }
            DrawKind::Text { font_size, letter_spacing, scale_x_percent, logical_dx, .. } => {
                if !self.even() {
                    let wide = round(*scale_x_percent as f32 * self.x / self.y);
                    if !(10..=400).contains(&wide) {
                        return false;
                    }
                    *scale_x_percent = wide;
                }
                *font_size = font_size.part(round(self.y * 1000.0), 1000);
                *letter_spacing = round(*letter_spacing as f32 * self.x);
                *logical_dx = round(*logical_dx as f32 * self.x);
            }
            DrawKind::Image {
                radii, intrinsic_scale, object_position_x, object_position_x_is_percent,
                object_position_y, object_position_y_is_percent, ..
            } => {
                let Some(new) = self.radii(*radii) else { return false };
                *radii = new;
                *intrinsic_scale = [
                    round(intrinsic_scale[0] as f32 * self.x), round(intrinsic_scale[1] as f32 * self.y),
                ];
                if !*object_position_x_is_percent {
                    *object_position_x = round(*object_position_x as f32 * self.x);
                }
                if !*object_position_y_is_percent {
                    *object_position_y = round(*object_position_y as f32 * self.y);
                }
            }
            DrawKind::Layer(layer) => self.layer(layer),
            DrawKind::Gradient(_) | DrawKind::Shadow(_) | DrawKind::TextShadow(_) | DrawKind::BorderImage(_) => return false,
        }
        true
    }
}
