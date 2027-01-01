//! Title, legend and axes. What is left belongs to the values.
use crate::{marks, net, pen::{Hold, Pen, Room}, scale::Scale, Colours, Data, Measure, Shape};
use alloc::{string::String, vec::Vec};
use libsheet::chart::{Axis, Chart, Kind, Legend, Stack};

/// In 1/96 inch.
pub const SMALL: f64 = 11.0;
const TITLE: f64 = 15.0;
/// Names longer than this part of the chart end with dots.
const NAMES: f64 = 0.35;

pub fn draw(chart: &Chart, data: &Data, size: (f64, f64), one: f64, colours: &Colours, measure: &dyn Measure) -> Vec<Shape> {
    let mut pen = Pen { out: Vec::new(), one, colours, measure };
    let edge = 12.0 * one;
    let mut room = Room { left: edge, top: edge, right: size.0 - edge, bottom: size.1 - edge };
    if room.width() < 20.0 * one || room.height() < 20.0 * one {
        return pen.out;
    }
    if let Some(title) = &data.title {
        let text = pen.short(title, room.width(), TITLE, true);
        pen.styled(&text, [(room.left + room.right) / 2.0, room.top + 8.0 * one], Hold::Middle, TITLE, colours.ink, true);
        room.top += 26.0 * one;
    }
    let pie = matches!(chart.kind, Kind::Pie | Kind::Ring);
    legend(&mut pen, chart, data, &mut room, pie);
    if room.width() < 20.0 * one || room.height() < 20.0 * one || data.count() == 0 {
        return pen.out;
    }
    if pie {
        marks::pie(&mut pen, chart, data, room);
    } else if let Kind::Net { filled } = chart.kind {
        net::draw(&mut pen, chart, data, room, filled);
    } else {
        with_axes(&mut pen, chart, data, room);
    }
    pen.out
}

/// Colour and name of each series, or of each part of a pie.
fn legend(pen: &mut Pen, chart: &Chart, data: &Data, room: &mut Room, pie: bool) {
    let one = pen.one;
    let names: Vec<(String, u32)> = if pie {
        (0..data.count().min(100)).map(|n| (data.category(n), pen.colours.of(n))).collect()
    } else {
        let name = |n: usize, name: &str| if name.is_empty() { alloc::format!("{}", n + 1) } else { name.into() };
        data.series.iter().enumerate().take(100).map(|(n, s)| (name(n, &s.name), s.colour.unwrap_or(pen.colours.of(n)))).collect()
    };
    if chart.legend == Legend::None || names.is_empty() {
        return;
    }
    let (key, gap, row) = (16.0 * one, 14.0 * one, 18.0 * one);
    let one_name = |pen: &mut Pen, x: f64, y: f64, name: &str, colour: u32| {
        let half = 5.0 * one;
        pen.bar(Room { left: x, top: y - half, right: x + 2.0 * half, bottom: y + half }, 0, colour);
        pen.text(name, [x + key, y], Hold::Left, SMALL, pen.colours.quiet);
    };
    if matches!(chart.legend, Legend::Right | Legend::Left) {
        let most = room.width() * NAMES - key;
        let names: Vec<(String, u32)> = names.into_iter().map(|(n, c)| (pen.short(&n, most, SMALL, false), c)).collect();
        let width = names.iter().map(|n| pen.width(&n.0, SMALL)).fold(0.0, f64::max) + key;
        let rows = ((room.height() / row) as usize).min(names.len());
        let left = if chart.legend == Legend::Right { room.right - width } else { room.left };
        let top = room.top + (room.height() - rows as f64 * row) / 2.0;
        for (n, (name, colour)) in names.iter().take(rows).enumerate() {
            one_name(pen, left, top + (n as f64 + 0.5) * row, name, *colour);
        }
        if chart.legend == Legend::Right { room.right = left - gap } else { room.left = left + width + gap }
        return;
    }
    // In lines, each in the middle
    let mut lines: Vec<(f64, Vec<(String, u32)>)> = Vec::new();
    for (name, colour) in names {
        let name = pen.short(&name, room.width() - key, SMALL, false);
        let width = pen.width(&name, SMALL) + key;
        match lines.last_mut() {
            Some(line) if line.0 + gap + width <= room.width() => {
                line.0 += gap + width;
                line.1.push((name, colour));
            }
            _ => lines.push((width, Vec::from([(name, colour)]))),
        }
    }
    lines.truncate(((room.height() / 3.0 / row) as usize).max(1));
    let height = lines.len() as f64 * row;
    let top = if chart.legend == Legend::Top { room.top } else { room.bottom - height };
    for (n, (width, names)) in lines.iter().enumerate() {
        let mut x = room.left + (room.width() - width) / 2.0;
        for (name, colour) in names {
            one_name(pen, x, top + (n as f64 + 0.5) * row, name, *colour);
            x += pen.width(name, SMALL) + key + gap;
        }
    }
    if chart.legend == Legend::Top { room.top += height + 8.0 * one } else { room.bottom -= height + 8.0 * one }
}

/// How values and places become points of the chart.
pub struct Field {
    pub room: Room,
    pub values: Scale,
    /// For scatter charts, the others have places beside each other
    pub across: Option<Scale>,
    /// Bars that lie: the values go to the right
    pub lying: bool,
    pub count: usize,
}

impl Field {
    /// `along` from 0 to 1 over all places, `value` as in the cells.
    pub fn point(&self, along: f64, value: f64) -> [f64; 2] {
        let (r, part) = (&self.room, self.values.part(value));
        if self.lying {
            // The first place is at the bottom, beside the corner of the axes
            [r.left + r.width() * part, r.bottom - r.height() * along]
        } else {
            [r.left + r.width() * along, r.bottom - r.height() * part]
        }
    }
    /// The middle of a place.
    pub fn middle(&self, nth: usize) -> f64 {
        (nth as f64 + 0.5) / self.count as f64
    }
    pub fn zero(&self) -> f64 {
        0f64.clamp(self.values.low, self.values.high)
    }
}

fn with_axes(pen: &mut Pen, chart: &Chart, data: &Data, mut room: Room) {
    let one = pen.one;
    let lying = chart.kind == Kind::Bars;
    let scatter = matches!(chart.kind, Kind::Scatter { .. });
    let count = data.count();
    let full = chart.stack == Stack::Full && !scatter;
    // The titles of the axes: that of the upright one above it, so nobody turns the head
    let (below, beside) = if lying { (&chart.up, &chart.across) } else { (&chart.across, &chart.up) };
    if let Some(title) = beside.title.as_ref().filter(|t| !t.is_empty()) {
        let text = pen.short(title, room.width(), SMALL, false);
        pen.text(&text, [room.left, room.top + 6.0 * one], Hold::Left, SMALL, pen.colours.quiet);
        room.top += 20.0 * one;
    }
    if let Some(title) = below.title.as_ref().filter(|t| !t.is_empty()) {
        let text = pen.short(title, room.width(), SMALL, false);
        pen.text(&text, [(room.left + room.right) / 2.0, room.bottom - 6.0 * one], Hold::Middle, SMALL, pen.colours.quiet);
        room.bottom -= 18.0 * one;
    }

    let (low, high) = marks::reach(chart, data);
    let based = matches!(chart.kind, Kind::Columns | Kind::Bars | Kind::Areas);
    let steps = if lying { room.width() / one / 80.0 } else { room.height() / one / 40.0 } as usize;
    let Some(values) = Scale::new(low, high, based, chart.up.least, chart.up.most, steps.clamp(2, 10)) else { return };
    let across = if scatter {
        let ends = data.series.iter().flat_map(|s| s.across.iter().flatten().copied()).fold(None, |e: Option<(f64, f64)>, v| Some(e.map_or((v, v), |e| (e.0.min(v), e.1.max(v)))));
        let Some((low, high)) = ends else { return };
        let Some(scale) = Scale::new(low, high, false, chart.across.least, chart.across.most, ((room.width() / one / 80.0) as usize).clamp(2, 10)) else { return };
        Some(scale)
    } else {
        None
    };
    let own = |axis: &Axis, usual: &str| axis.format.clone().filter(|f| !f.is_empty()).unwrap_or_else(|| usual.into());
    let format = if full { String::from("0%") } else { own(&chart.up, data.series.first().map_or("General", |s| &s.format)) };
    let lines: Vec<(f64, String)> = values.lines().into_iter().map(|v| (v, data.number(v, &format))).collect();
    let numbers: Vec<(f64, String)> = across.map_or(Vec::new(), |s| s.lines().into_iter().map(|v| (v, data.number(v, &own(&chart.across, &data.across_format)))).collect());

    // Room for the words beside and below
    let widest = |pen: &Pen, list: &mut dyn Iterator<Item = &str>| list.map(|t| pen.width(t, SMALL)).fold(0.0, f64::max);
    let names: Vec<String> = if scatter { Vec::new() } else { (0..count.min(10_000)).map(|n| data.category(n)).collect() };
    let (show_values, show_names) = (!chart.up.hidden, !chart.across.hidden);
    let left = if lying {
        if show_names { widest(pen, &mut names.iter().map(|n| &**n)).min(room.width() * NAMES) } else { 0.0 }
    } else if show_values {
        widest(pen, &mut lines.iter().map(|l| &*l.1))
    } else {
        0.0
    };
    let name_room = left;
    if left > 0.0 {
        room.left += left + 8.0 * one;
    }
    if if lying { show_values } else { show_names } {
        room.bottom -= 20.0 * one;
    }
    // Half of the highest number
    room.top += 6.0 * one;
    if lying || scatter {
        room.right -= lines.last().filter(|_| lying).or(numbers.last()).map_or(0.0, |l| pen.width(&l.1, SMALL) / 2.0);
    }
    if room.width() < 10.0 * one || room.height() < 10.0 * one {
        return;
    }
    let field = Field { room, values, across, lying, count };

    let hair = one.max(1.0);
    for (value, text) in &lines {
        let at = field.point(0.0, *value);
        let r = &field.room;
        if chart.up.grid {
            let line = if lying { Room { left: at[0], top: r.top, right: at[0] + hair, bottom: r.bottom } } else { Room { left: r.left, top: at[1], right: r.right, bottom: at[1] + hair } };
            pen.rect(line, pen.colours.grid);
        }
        if show_values {
            if lying { pen.text(text, [at[0], r.bottom + 12.0 * one], Hold::Middle, SMALL, pen.colours.quiet) } else { pen.text(text, [r.left - 8.0 * one, at[1]], Hold::Right, SMALL, pen.colours.quiet) }
        }
    }
    if let Some(scale) = &field.across {
        for (value, text) in &numbers {
            let x = field.room.left + field.room.width() * scale.part(*value);
            if chart.across.grid {
                pen.rect(Room { left: x, top: field.room.top, right: x + hair, bottom: field.room.bottom }, pen.colours.grid);
            }
            if show_names {
                pen.text(text, [x, field.room.bottom + 12.0 * one], Hold::Middle, SMALL, pen.colours.quiet);
            }
        }
    } else if show_names {
        place_names(pen, &field, &names, name_room);
    }
    marks::draw(pen, chart, data, &field);
    // The line at zero lies over the bars that begin there
    let zero = field.point(0.0, field.zero());
    let line = if lying { Room { left: zero[0], top: field.room.top, right: zero[0] + hair, bottom: field.room.bottom } } else { Room { left: field.room.left, top: zero[1], right: field.room.right, bottom: zero[1] + hair } };
    pen.rect(line, pen.colours.quiet);
}

/// Names of the places. When they have no room, only every second, fifth, ... is there.
fn place_names(pen: &mut Pen, field: &Field, names: &[String], room: f64) {
    let one = pen.one;
    let slot = if field.lying { field.room.height() } else { field.room.width() } / field.count as f64;
    let widest = names.iter().map(|n| pen.width(n, SMALL)).fold(0.0, f64::max);
    let (every, most) = if field.lying {
        (libm::ceil(16.0 * one / slot), room)
    } else if widest + 6.0 * one <= slot || slot >= 48.0 * one {
        (1.0, slot - 6.0 * one)
    } else {
        let wide = widest.min(90.0 * one);
        (libm::ceil((wide + 8.0 * one) / slot), wide)
    };
    for (n, name) in names.iter().enumerate().step_by((every as usize).max(1)) {
        let at = field.point(field.middle(n), field.values.low);
        let text = pen.short(name, most, SMALL, false);
        if field.lying {
            pen.text(&text, [field.room.left - 8.0 * one, at[1]], Hold::Right, SMALL, pen.colours.quiet);
        } else {
            pen.text(&text, [at[0], field.room.bottom + 12.0 * one], Hold::Middle, SMALL, pen.colours.quiet);
        }
    }
}
