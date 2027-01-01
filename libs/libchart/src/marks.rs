//! The values themselves: bars, lines, areas, points and pies.
use crate::{layout::{Field, SMALL}, pen::{turn, Hold, Pen, Room}, Data, Series};
use alloc::vec::Vec;
use libsheet::chart::{Chart, Kind, Stack};

/// Bars are never thicker, in 1/96 inch.
const THICK: f64 = 36.0;
/// More points than this on one line are drawn as their highest and lowest ones.
const POINTS: usize = 2000;

/// Where each value begins and ends when they stand on each other. For 100 percent, parts
/// of the sum of all amounts at the same place.
fn piles(chart: &Chart, data: &Data) -> Vec<Vec<Option<(f64, f64)>>> {
    let count = data.count();
    let (mut up, mut down) = (alloc::vec![0.0; count], alloc::vec![0.0; count]);
    let whole: Vec<f64> = (0..count).map(|n| data.series.iter().filter_map(|s| s.values.get(n).copied().flatten()).map(libm::fabs).sum()).collect();
    data.series.iter().map(|series| (0..count).map(|n| {
        let mut value = series.values.get(n).copied().flatten()?;
        if chart.stack == Stack::Full {
            value = if whole[n] > 0.0 { value / whole[n] } else { 0.0 };
        }
        let base: &mut f64 = if value < 0.0 { &mut down[n] } else { &mut up[n] };
        let from = *base;
        *base += value;
        Some((from, *base))
    }).collect()).collect()
}

/// The lowest and highest end of all marks.
pub fn reach(chart: &Chart, data: &Data) -> (f64, f64) {
    let ends = |list: &mut dyn Iterator<Item = f64>| list.fold(None, |e: Option<(f64, f64)>, v| Some(e.map_or((v, v), |e| (e.0.min(v), e.1.max(v)))));
    let found = if is_piled(chart) {
        ends(&mut piles(chart, data).into_iter().flatten().flatten().flat_map(|p| [p.0, p.1]))
    } else {
        ends(&mut data.series.iter().flat_map(|s| s.values.iter().flatten().copied()))
    };
    found.unwrap_or((0.0, 1.0))
}

fn is_piled(chart: &Chart) -> bool {
    chart.stack != Stack::Beside && !matches!(chart.kind, Kind::Scatter { .. } | Kind::Net { .. })
}

pub fn draw(pen: &mut Pen, chart: &Chart, data: &Data, field: &Field) {
    match chart.kind {
        Kind::Columns | Kind::Bars => bars(pen, chart, data, field),
        Kind::Lines | Kind::Areas => lines(pen, chart, data, field),
        Kind::Scatter { lines } => scatter(pen, data, field, lines, chart.labels),
        Kind::Pie | Kind::Ring | Kind::Net { .. } => {}
    }
}

pub fn colour(pen: &Pen, nth: usize, series: &Series) -> u32 {
    series.colour.unwrap_or(pen.colours.of(nth))
}

fn bars(pen: &mut Pen, chart: &Chart, data: &Data, field: &Field) {
    let one = pen.one;
    let piled = is_piled(chart);
    let length = if field.lying { field.room.height() } else { field.room.width() };
    let slot = length / field.count as f64;
    let beside = if piled { 1 } else { data.series.len() };
    let gap = if slot / beside as f64 > 8.0 * one { 2.0 * one } else { 0.0 };
    let thick = (slot * 0.7 / beside as f64).min(THICK * one).max(0.5);
    let group = thick * beside as f64;
    let ends = if piled { piles(chart, data) } else {
        data.series.iter().map(|s| s.values.iter().map(|v| v.map(|v| (field.zero(), v))).collect()).collect()
    };
    let mut labels = Vec::new();
    for (nth, (series, ends)) in data.series.iter().zip(&ends).enumerate() {
        let colour = colour(pen, nth, series);
        for (n, end) in ends.iter().enumerate() {
            let Some((from, to)) = *end else { continue };
            let (a, b) = (field.point(field.middle(n), from), field.point(field.middle(n), to));
            let place = if piled { 0.0 } else { nth as f64 * thick } - group / 2.0;
            let room = if field.lying {
                // Upwards like the places
                Room { left: a[0].min(b[0]), right: a[0].max(b[0]), top: a[1] - place - thick + gap / 2.0, bottom: a[1] - place - gap / 2.0 }
            } else {
                Room { left: a[0] + place + gap / 2.0, right: a[0] + place + thick - gap / 2.0, top: a[1].min(b[1]), bottom: a[1].max(b[1]) }
            };
            let below = to < from;
            if piled {
                // A thin gap between the parts of a pile
                let mut room = room;
                let part = if field.lying { room.width() } else { room.height() };
                let space = one.min(part / 3.0);
                match (field.lying, below) {
                    (false, false) => room.top += space,
                    (false, true) => room.bottom -= space,
                    (true, false) => room.right -= space,
                    (true, true) => room.left += space,
                }
                pen.rect(room, colour);
            } else {
                pen.bar(room, match (field.lying, below) { (false, false) => 0, (true, false) => 1, (false, true) => 2, (true, true) => 3 }, colour);
            }
            if chart.labels {
                labels.push((room, below, series.values[n].unwrap_or(0.0), nth, colour));
            }
        }
    }
    // Over all bars, and only where they have room
    for (room, below, value, nth, colour) in labels {
        let text = data.number(value, &data.series[nth].format);
        let (width, middle) = (pen.width(&text, SMALL), [(room.left + room.right) / 2.0, (room.top + room.bottom) / 2.0]);
        if piled {
            if width + 4.0 * one <= room.width() && 14.0 * one <= room.height() {
                pen.text(&text, middle, Hold::Middle, SMALL, on(colour));
            }
        } else if field.lying {
            if room.height() >= 10.0 * one {
                let (at, hold) = if below { (room.left - 4.0 * one, Hold::Right) } else { (room.right + 4.0 * one, Hold::Left) };
                // Inside where the chart ends
                if !below && at + width > field.room.right + 8.0 * one { pen.text(&text, [room.right - 4.0 * one, middle[1]], Hold::Right, SMALL, on(colour)) } else { pen.text(&text, [at, middle[1]], hold, SMALL, pen.colours.ink) }
            }
        } else if width <= room.width() + if beside == 1 { slot - room.width() } else { gap } {
            pen.text(&text, [middle[0], if below { room.bottom + 8.0 * one } else { room.top - 8.0 * one }], Hold::Middle, SMALL, pen.colours.ink);
        }
    }
}

/// White or nearly black on a colour.
fn on(colour: u32) -> u32 {
    let bright = (colour >> 16 & 255) * 299 + (colour >> 8 & 255) * 587 + (colour & 255) * 114;
    if bright > 150_000 { 0x0b0b0b } else { 0xffffff }
}

/// The parts of a line between gaps: number of the place, begin and end.
fn runs(ends: &[Option<(f64, f64)>]) -> Vec<Vec<(usize, f64, f64)>> {
    let mut runs = Vec::from([Vec::new()]);
    for (n, end) in ends.iter().enumerate() {
        match end {
            Some((from, to)) => runs.last_mut().unwrap().push((n, *from, *to)),
            None if runs.last().unwrap().is_empty() => {}
            None => runs.push(Vec::new()),
        }
    }
    runs.retain(|r| !r.is_empty());
    runs
}

/// The highest and lowest points of each short piece, in their order.
fn fewer(points: Vec<(usize, f64, f64)>) -> Vec<(usize, f64, f64)> {
    if points.len() <= POINTS {
        return points;
    }
    let mut out = Vec::new();
    for piece in points.chunks(points.len().div_ceil(POINTS / 2)) {
        let least = piece.iter().min_by(|a, b| a.2.total_cmp(&b.2)).unwrap();
        let most = piece.iter().max_by(|a, b| a.2.total_cmp(&b.2)).unwrap();
        let (first, second) = if least.0 < most.0 { (least, most) } else { (most, least) };
        out.push(*first);
        if first.0 != second.0 {
            out.push(*second);
        }
    }
    out
}

fn lines(pen: &mut Pen, chart: &Chart, data: &Data, field: &Field) {
    let one = pen.one;
    let piled = is_piled(chart);
    let areas = chart.kind == Kind::Areas;
    let ends = if piled { piles(chart, data) } else {
        data.series.iter().map(|s| s.values.iter().map(|v| v.map(|v| (field.zero(), v))).collect()).collect()
    };
    let place = |(n, _, to): &(usize, f64, f64)| field.point(field.middle(*n), *to);
    for (nth, (series, ends)) in data.series.iter().zip(&ends).enumerate() {
        let colour = colour(pen, nth, series);
        for run in runs(ends) {
            let run = fewer(run);
            let points: Vec<[f64; 2]> = run.iter().map(place).collect();
            if areas {
                let mut around = points.clone();
                around.extend(run.iter().rev().map(|(n, from, _)| field.point(field.middle(*n), *from)));
                pen.fill(around, colour, if piled { 190 } else { 60 });
            }
            pen.line(&points, 2.0 * one, colour);
            // One value alone has no line, and few values are easier to find with points
            if points.len() == 1 || field.count <= 31 && !areas {
                for point in &points {
                    pen.circle(*point, 4.5 * one, pen.colours.paper);
                    pen.circle(*point, 3.0 * one, colour);
                }
            }
        }
    }
    if chart.labels && field.count <= 60 {
        for (series, ends) in data.series.iter().zip(&ends) {
            let format = series.format.clone();
            for (n, end) in ends.iter().enumerate() {
                if let (Some((_, to)), Some(value)) = (end, series.values.get(n).copied().flatten()) {
                    let at = field.point(field.middle(n), *to);
                    let text = data.number(value, &format);
                    if pen.width(&text, SMALL) <= field.room.width() / field.count as f64 {
                        pen.text(&text, [at[0], at[1] - 12.0 * one], Hold::Middle, SMALL, pen.colours.ink);
                    }
                }
            }
        }
    }
}

fn scatter(pen: &mut Pen, data: &Data, field: &Field, lines: bool, labels: bool) {
    let one = pen.one;
    let Some(across) = &field.across else { return };
    for (nth, series) in data.series.iter().enumerate() {
        let colour = colour(pen, nth, series);
        let place = |x: f64, y: f64| (across.holds(x) && field.values.holds(y)).then(|| (field.point(across.part(x), y), y));
        let points: Vec<Option<([f64; 2], f64)>> = series.across.iter().zip(&series.values).take(20_000).map(|(x, y)| place((*x)?, (*y)?)).collect();
        if lines {
            for run in points.split(|p| p.is_none()) {
                pen.line(&run.iter().flatten().map(|p| p.0).collect::<Vec<_>>(), 2.0 * one, colour);
            }
        }
        for (point, value) in points.iter().flatten() {
            pen.circle(*point, 5.0 * one, pen.colours.paper);
            pen.circle(*point, 4.0 * one, colour);
            if labels && points.len() <= 30 {
                pen.text(&data.number(*value, &series.format), [point[0], point[1] - 12.0 * one], Hold::Middle, SMALL, pen.colours.ink);
            }
        }
    }
}

/// The first series only. Amounts count, as a part below zero cannot be drawn.
pub fn pie(pen: &mut Pen, chart: &Chart, data: &Data, room: Room) {
    let one = pen.one;
    let Some(series) = data.series.first() else { return };
    let amounts: Vec<f64> = series.values.iter().map(|v| v.map_or(0.0, libm::fabs)).collect();
    let whole: f64 = amounts.iter().sum();
    if whole <= 0.0 || !whole.is_finite() {
        return;
    }
    let at = [(room.left + room.right) / 2.0, (room.top + room.bottom) / 2.0];
    let radius = room.width().min(room.height()) / 2.0;
    let hole = if chart.kind == Kind::Ring { radius * 0.6 } else { 0.0 };
    let mut from = 0.0;
    let mut edges = Vec::new();
    let mut words = Vec::new();
    for (n, amount) in amounts.iter().enumerate().filter(|a| *a.1 > 0.0) {
        let to = from + amount / whole;
        let colour = pen.colours.of(n);
        pen.wedge(at, radius, hole, from, to, colour);
        edges.push(from);
        words.push((from, to, colour));
        from = to;
    }
    if edges.len() > 1 {
        for edge in edges {
            pen.line(&[turn(at, hole, edge), turn(at, radius + one, edge)], 2.0 * one, pen.colours.paper);
        }
    }
    if chart.labels {
        for (from, to, colour) in words {
            let far = if hole > 0.0 { (hole + radius) / 2.0 } else { radius * 0.68 };
            let text = data.number(to - from, "0%");
            // As long as the arc at this place
            if (to - from) * far * core::f64::consts::TAU > pen.width(&text, SMALL) + 6.0 * one {
                pen.text(&text, turn(at, far, (from + to) / 2.0), Hold::Middle, SMALL, on(colour));
            }
        }
    }
}
