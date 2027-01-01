//! Nets: every place has its own line from the middle, the first one goes up, the others follow
//! to the right.
use crate::{layout::SMALL, marks::{colour, reach}, pen::{turn, Hold, Pen, Room}, scale::Scale, Data};
use alloc::{string::String, vec::Vec};
use libsheet::chart::Chart;

/// With more places the lines from the middle would be a filled circle.
const SPOKES: usize = 60;
/// Names longer than this part of the chart end with dots.
const NAMES: f64 = 0.25;

pub fn draw(pen: &mut Pen, chart: &Chart, data: &Data, room: Room, filled: bool) {
    let (one, count) = (pen.one, data.count());
    let names: Vec<String> = if chart.across.hidden { Vec::new() } else { (0..count.min(1000)).map(|n| data.category(n)).collect() };
    let widest = names.iter().map(|n| pen.width(n, SMALL)).fold(0.0, f64::max).min(room.width() * NAMES);
    let around = if names.is_empty() { (0.0, 4.0 * one) } else { (widest + 12.0 * one, 24.0 * one) };
    let radius = (room.width() / 2.0 - around.0).min(room.height() / 2.0 - around.1);
    if radius < 10.0 * one {
        return;
    }
    let at = [(room.left + room.right) / 2.0, (room.top + room.bottom) / 2.0];
    let (low, high) = reach(chart, data);
    let steps = ((radius / one / 24.0) as usize).clamp(2, 6);
    // Zero is in the middle, or the sizes would say something else than the numbers
    let Some(scale) = Scale::new(low, high, true, chart.up.least, chart.up.most, steps) else { return };
    let part = |n: usize| n as f64 / count as f64;
    let place = |n: usize, value: f64| turn(at, radius * scale.part(value), part(n));

    let (hair, grid) = (one.max(1.0), pen.colours.grid);
    let corners = if (3..=SPOKES).contains(&count) { count } else { SPOKES };
    if chart.up.grid {
        for value in scale.lines().into_iter().filter(|v| scale.part(*v) > 0.0) {
            let ring: Vec<[f64; 2]> = (0..=corners).map(|n| turn(at, radius * scale.part(value), n as f64 / corners as f64)).collect();
            pen.line(&ring, hair, grid);
        }
    }
    if count <= SPOKES {
        (0..count).for_each(|n| pen.line(&[at, turn(at, radius, part(n))], hair, grid));
    }
    // Only as many names as have room, one below the other at the sides
    let arc = core::f64::consts::TAU * radius / count as f64;
    for (n, name) in names.iter().enumerate().step_by((libm::ceil(16.0 * one / arc) as usize).max(1)) {
        let side = turn([0.0, 0.0], 1.0, part(n))[0];
        // Above and below, half of the height of the text is in the way
        let [x, y] = turn(at, radius + if libm::fabs(side) > 0.1 { 10.0 } else { 16.0 } * one, part(n));
        let (hold, most) = match side {
            s if s > 0.1 => (Hold::Left, room.right - x),
            s if s < -0.1 => (Hold::Right, x - room.left),
            _ => (Hold::Middle, room.width()),
        };
        let text = pen.short(name, most, SMALL, false);
        pen.text(&text, [x, y], hold, SMALL, pen.colours.quiet);
    }

    for (nth, series) in data.series.iter().enumerate() {
        let colour = colour(pen, nth, series);
        let points: Vec<Option<[f64; 2]>> = (0..count).map(|n| Some(place(n, series.values.get(n).copied().flatten()?))).collect();
        if filled {
            // Without a value the area goes back to the middle
            pen.fill(points.iter().map(|p| p.unwrap_or(at)).collect(), colour, 70);
        }
        for run in rounds(&points) {
            pen.line(&run, 2.0 * one, colour);
        }
        if count <= 31 && !filled {
            for point in points.iter().flatten() {
                pen.circle(*point, 4.5 * one, pen.colours.paper);
                pen.circle(*point, 3.0 * one, colour);
            }
        }
    }

    // The numbers lie over the lines, as they are in the middle of the chart
    if !chart.up.hidden {
        let usual = data.series.first().map_or("General", |s| &s.format);
        let format = chart.up.format.as_deref().filter(|f| !f.is_empty()).unwrap_or(usual);
        for value in scale.lines() {
            let text = data.number(value, format);
            pen.text(&text, [at[0] - 6.0 * one, at[1] - radius * scale.part(value)], Hold::Right, SMALL, pen.colours.quiet);
        }
    }
    if chart.labels && count <= 31 {
        for series in &data.series {
            for (n, value) in series.values.iter().enumerate().filter_map(|(n, v)| Some((n, (*v)?))) {
                let far = turn(at, radius * scale.part(value) + 12.0 * one, part(n));
                let text = data.number(value, &series.format);
                pen.text(&text, far, Hold::Middle, SMALL, pen.colours.ink);
            }
        }
    }
}

/// The lines between places that both have a value, also from the last one to the first.
fn rounds(points: &[Option<[f64; 2]>]) -> Vec<Vec<[f64; 2]>> {
    match points.iter().position(Option::is_none) {
        None if points.len() > 2 => {
            // Two more, so that the first corner is as round as the others
            let all = points.iter().chain(&points[..2]).flatten().copied().collect();
            Vec::from([all])
        }
        None => Vec::from([points.iter().flatten().copied().collect()]),
        Some(gap) => {
            let turned: Vec<Option<[f64; 2]>> = points[gap..].iter().chain(&points[..gap]).copied().collect();
            turned.split(Option::is_none).map(|run| run.iter().flatten().copied().collect::<Vec<_>>()).filter(|run| run.len() > 1).collect()
        }
    }
}
