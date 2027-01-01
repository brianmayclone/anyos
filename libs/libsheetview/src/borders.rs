//! Lines around cells.
use crate::{frame::{brightness, Box2, Frame}, view::View};
use libsheet::style::{Border, Borders, Stroke};

/// How wide a line is, in points of 1/4.
fn thickness(view: &View, stroke: Stroke) -> i32 {
    let point = view.point();
    match stroke {
        Stroke::Hair | Stroke::Thin | Stroke::Dotted | Stroke::Dashed => point,
        Stroke::Medium => point * 2,
        Stroke::Thick | Stroke::Double => point * 3,
    }
}

/// `cell` is the place of the cell, its lines lie on its right and bottom edge and on
/// those of the cells before it, just like the grid.
pub fn draw(frame: &mut Frame, view: &View, cell: Box2, clip: Box2, borders: &Borders, usual: u32, paper: u32) {
    let one = view.point();
    let Box2 { left, top, right, bottom } = cell;
    if let Some(b) = borders.left {
        line(frame, view, b, left - one, (top - one, bottom), true, clip, usual, paper);
    }
    if let Some(b) = borders.right {
        line(frame, view, b, right - one, (top - one, bottom), true, clip, usual, paper);
    }
    if let Some(b) = borders.top {
        line(frame, view, b, top - one, (left - one, right), false, clip, usual, paper);
    }
    if let Some(b) = borders.bottom {
        line(frame, view, b, bottom - one, (left - one, right), false, clip, usual, paper);
    }
}

#[allow(clippy::too_many_arguments)]
fn line(frame: &mut Frame, view: &View, border: Border, at: i32, along: (i32, i32), upright: bool, clip: Box2, usual: u32, paper: u32) {
    let thick = thickness(view, border.stroke);
    let one = view.point();
    // Black lines of a file on the dark ground of the window
    let lost = |c: u32| brightness(paper) < 128 && brightness(c).abs_diff(brightness(paper)) < 60;
    let colour = border.colour.map(|c| c.rgb).filter(|c| !lost(*c)).unwrap_or(usual);
    let start = at - (thick - one) / 2;
    let mut part = |from: i32, to: i32, a: i32, b: i32| {
        let area = if upright { Box2::new(from, a, to, b) } else { Box2::new(a, from, b, to) };
        frame.fill(area.common(&clip), colour);
    };
    match border.stroke {
        Stroke::Double => {
            part(start, start + one, along.0, along.1);
            part(start + 2 * one, start + 3 * one, along.0, along.1);
        }
        Stroke::Dotted | Stroke::Dashed | Stroke::Hair => {
            let (ink, gap) = if border.stroke == Stroke::Dashed { (4 * one, 2 * one) } else { (one, one) };
            // Cells next to each other continue the same pattern
            let mut a = along.0 - along.0.rem_euclid(ink + gap);
            while a < along.1 {
                part(start, start + thick, a.max(along.0), (a + ink).min(along.1));
                a += ink + gap;
            }
        }
        _ => part(start, start + thick, along.0, along.1),
    }
}
