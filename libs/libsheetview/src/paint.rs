//! Paints a sheet: cells, then the selection, then the headings around them.
use crate::{borders, frame::{brightness, mix, Box2, Face, Frame}, select::Selection, text, view::{Part, View}};
use alloc::{borrow::ToOwned, format, string::String, sync::Arc, vec::Vec};
use libsheet::{place::column_name, rules::Found, style::{Across, Borders, Down, Styles, Underline}, Area, At, Sheet, Style, Value};

/// What a cell says.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shown {
    pub text: String,
    /// From the number format, such as red for negative numbers
    pub colour: Option<u32>,
    pub number: bool,
    /// The result comes from the file and was not calculated
    pub frozen: bool,
}

/// The program puts values into words and knows the formats that follow them.
pub trait Source {
    fn shown(&self, at: At) -> Shown;
    fn look(&self, _at: At) -> Option<Found> {
        None
    }
}

/// Colours of the window.
#[derive(Clone, Copy, Debug)]
pub struct Colours {
    pub paper: u32,
    pub ink: u32,
    pub quiet: u32,
    pub grid: u32,
    pub head: u32,
    /// Headings of what is selected
    pub head_chosen: u32,
    pub accent: u32,
}

#[derive(Clone, Default)]
pub struct Extras {
    pub selection: Option<Selection>,
    /// Cells that were copied, with a moving line around them
    pub copied: Option<Area>,
    /// Cells that a formula names, while it is typed
    pub named: Vec<(Area, u32)>,
    /// Where the fill handle is pulled to
    pub filling: Option<Area>,
    /// This cell is written in a field of its own
    pub written: Option<At>,
    /// The values of the charts, in the order of the sheet
    pub charts: Arc<Vec<libchart::Data>>,
    /// The pictures, in the order of the sheet. Without one only its frame is shown
    pub pictures: Arc<Vec<Option<Arc<crate::Bitmap>>>>,
    /// The chart that is selected, and where it is while it is pulled
    pub chart: Option<(usize, Option<Box2>)>,
    /// The same for the selected picture
    pub picture: Option<(usize, Option<Box2>)>,
    /// The new edge of a column (`true`) or row while it is pulled
    pub guide: Option<(bool, i32)>,
}

pub fn paint(frame: &mut Frame, view: &View, sheet: &Sheet, styles: &Styles, source: &dyn Source, colours: &Colours, extras: &Extras) {
    frame.fill(frame.all(), colours.paper);
    let parts = view.parts();
    for part in &parts {
        cells(frame, view, sheet, styles, source, colours, extras, part);
        marks(frame, view, sheet, colours, extras, part);
        crate::pictures::paint(frame, view, sheet, colours, extras, part);
        crate::charts::paint(frame, view, sheet, colours, extras, part);
    }
    let (x, y) = view.frozen_end();
    let one = view.point();
    let edge = mix(colours.paper, colours.ink, 110);
    if view.frozen.1 > 0 {
        frame.fill(Box2::new(x - one, view.head.1, x, view.size.1), edge);
    }
    if view.frozen.0 > 0 {
        frame.fill(Box2::new(view.head.0, y - one, view.size.0, y), edge);
    }
    if view.head.0 > 0 {
        headings(frame, view, colours, extras, &parts);
    }
    if let Some((upright, place)) = extras.guide {
        let line = if upright { Box2::new(place - one, 0, place, view.size.1) } else { Box2::new(0, place - one, view.size.0, place) };
        frame.fill(line, colours.accent);
    }
}

struct Place<'a> {
    at: At,
    style: &'a Style,
    look: Option<Found>,
    area: Box2,
}

impl Place<'_> {
    fn fill(&self) -> Option<u32> {
        self.look.as_ref().and_then(|l| l.look.fill).or(self.style.fill).map(|c| c.rgb)
    }
}

#[allow(clippy::too_many_arguments)]
fn cells(frame: &mut Frame, view: &View, sheet: &Sheet, styles: &Styles, source: &dyn Source, colours: &Colours, extras: &Extras, part: &Part) {
    let one = view.point();
    let clip = part.clip;
    let merged: Vec<Area> = sheet.merged.iter().copied().filter(|m| m.common(&part.area).is_some()).collect();
    let mut places: Vec<Place> = Vec::new();
    let place = |at: At| {
        let id = sheet.style(at);
        Place { at, style: styles.get(id), look: source.look(at), area: view.place(merged.iter().copied().find(|m| m.first == at).unwrap_or(Area::cell(at))) }
    };
    for row in part.area.first.row..=part.area.last.row {
        if view.down.size(row) == 0 {
            continue;
        }
        for column in part.area.first.column..=part.area.last.column {
            let at = At::new(row, column);
            if view.across.size(column) > 0 && !merged.iter().any(|m| m.contains(at)) {
                places.push(place(at));
            }
        }
    }
    // Their first cell may lie outside of the window
    places.extend(merged.iter().map(|m| place(m.first)));

    if sheet.grid {
        for row in part.area.first.row..=part.area.last.row {
            let bottom = view.place(Area::cell(At::new(row, part.area.first.column))).bottom;
            frame.fill(Box2::new(clip.left, bottom - one, clip.right, bottom).common(&clip), colours.grid);
        }
        for column in part.area.first.column..=part.area.last.column {
            let right = view.place(Area::cell(At::new(part.area.first.row, column))).right;
            frame.fill(Box2::new(right - one, clip.top, right, clip.bottom).common(&clip), colours.grid);
        }
    }
    for place in &places {
        let filled = place.fill();
        if filled.is_some() || place.area.width() > 0 && merged.iter().any(|m| m.first == place.at) {
            // Over the grid before the cell, so that filled cells touch
            let b = place.area;
            let area = if filled.is_some() { Box2::new(b.left - one, b.top - one, b.right, b.bottom) } else { Box2::new(b.left, b.top, b.right - one, b.bottom - one) };
            frame.fill(area.common(&clip), filled.unwrap_or(colours.paper));
        }
        if let Some(bar) = place.look.as_ref().and_then(|l| l.bar) {
            let b = place.area;
            let length = ((b.width() - 3 * one) as f64 * bar.length) as i32;
            // Not so strong that the number is lost on it
            let colour = mix(filled.unwrap_or(colours.paper), bar.colour.rgb, 150);
            frame.fill(Box2::new(b.left + one, b.top + one, b.left + one + length, b.bottom - 2 * one).common(&clip), colour);
        }
    }
    // Texts that begin beside the window and reach into it
    let mut beside: Vec<Place> = Vec::new();
    // Not from the frozen cells into scrolled ones, or the other way round
    let under = |at: At| view.scroll.0 != 0 && (at.column < view.frozen.1) != (part.area.first.column < view.frozen.1);
    for row in part.area.first.row..=part.area.last.row {
        let Some(cells) = sheet.row(row).filter(|_| view.down.size(row) > 0) else { continue };
        let blank = |c: &&(u32, libsheet::Cell)| !c.1.is_blank() && view.across.size(c.0) > 0;
        let before = part.area.first.column.checked_sub(1).and_then(|last| cells.between(0, last).iter().rfind(blank));
        let after = cells.between(part.area.last.column + 1, u32::MAX).iter().find(blank);
        beside.extend(before.into_iter().chain(after).map(|c| At::new(row, c.0)).filter(|&at| sheet.merged_at(at).is_none() && !under(at)).map(place));
    }
    for place in places.iter().chain(&beside) {
        if extras.written != Some(place.at) && sheet.cell(place.at).is_some_and(|c| !c.is_blank()) {
            words(frame, view, sheet, source, colours, place, clip);
        }
    }
    let usual = |fill: Option<u32>| fill.map_or(colours.ink, |f| readable(f, colours));
    for place in &places {
        let own = place.look.as_ref().and_then(|l| l.look.borders);
        let borders = place.style.borders;
        if borders != Borders::default() {
            borders::draw(frame, view, place.area, clip, &borders, usual(None), colours.paper);
        }
        if let Some(own) = own {
            borders::draw(frame, view, place.area, clip, &own, usual(None), colours.paper);
        }
    }
}

/// Black or white, whatever can be read on a colour.
fn readable(on: u32, colours: &Colours) -> u32 {
    if on == colours.paper & 0xff_ffff {
        colours.ink
    } else if brightness(on) > 140 {
        0x1a1a1a
    } else {
        0xf5f5f5
    }
}

fn words(frame: &mut Frame, view: &View, sheet: &Sheet, source: &dyn Source, colours: &Colours, place: &Place, clip: Box2) {
    let mut shown = source.shown(place.at);
    if shown.text.is_empty() {
        return;
    }
    let mut style = place.style.to_owned();
    if let Some(Found { look, .. }) = &place.look {
        style.font.bold = look.bold.unwrap_or(style.font.bold);
        style.font.italic = look.italic.unwrap_or(style.font.italic);
        style.font.strike = look.strike.unwrap_or(style.font.strike);
        style.font.underline = look.underline.map_or(style.font.underline, |on| if on { Underline::Single } else { Underline::None });
        style.font.colour = look.colour.or(style.font.colour);
    }
    let ground = place.fill().unwrap_or(colours.paper & 0xff_ffff);
    let mut ink = shown.colour.or(style.font.colour.map(|c| c.rgb)).unwrap_or(readable(ground, colours));
    // Black letters of a file on the dark ground of the window
    if place.fill().is_none() && brightness(ink).abs_diff(brightness(ground)) < 60 && brightness(colours.paper) < 128 {
        ink = readable(ground, colours);
    }
    let value = sheet.value(place.at);
    let across = match style.align.across {
        Across::General if shown.number => Across::Right,
        Across::General if matches!(value, Value::Bool(_) | Value::Error(_)) => Across::Centre,
        Across::General | Across::Justify => Across::Left,
        other => other,
    };
    let cell = place.area;
    let gap = view.gap();
    let indent = style.align.indent as i32 * view.pixels(12700 * 7);
    let (before, behind) = (gap + if across == Across::Right { 0 } else { indent }, gap + if across == Across::Right { indent } else { 0 });
    // The button of a filter stands at the right
    let button = sheet.filter.as_ref().filter(|f| f.area.first.row == place.at.row && f.area.contains(place.at)).map_or(0, |_| cell.right - view.filter_button(place.at).left);
    let behind = behind + button;
    let room = cell.width() - before - behind;
    let letters = frame.letters;
    let mut face = view.face(&style, 100);
    let height = letters.height(face);
    let inside = Box2::new(cell.left, cell.top, cell.right - view.point(), cell.bottom - view.point());

    let wraps = style.align.wrap && !shown.number;
    let lines: Vec<&str> = if wraps { text::lines(letters, face, &shown.text, room) } else { Vec::new() };
    if lines.len() > 1 {
        let all = height * lines.len() as i32;
        let mut top = down(style.align.down, inside, all, view.point());
        // The first line counts most when there is no room for all
        top = top.max(inside.top);
        for line in lines {
            if top >= inside.bottom {
                break;
            }
            let width = letters.width(face, line);
            let left = left_of(across, cell, before, behind, width);
            letters_with_lines(frame, view, (left, top), inside.common(&clip), ink, face, &style, line, width);
            top += height;
        }
        return;
    }
    if shown.text.contains(['\n', '\r']) {
        shown.text = shown.text.replace("\r\n", " ").replace(['\n', '\r'], " ");
    }
    let mut width = letters.width(face, &shown.text);
    if width > room && style.align.shrink && width > 0 {
        face = view.face(&style, (room.max(1) * 100 / width).max(20) as u32);
        width = letters.width(face, &shown.text);
    }
    // Columns were made for the font of the file. The one here may be a bit wider, then
    // the letters become smaller before a number turns into `###`
    if width > room && shown.number && width * 85 <= room * 100 {
        for percent in (84..=(room * 100 / width) as u32).rev() {
            face = view.face(&style, percent);
            width = letters.width(face, &shown.text);
            if width <= room {
                break;
            }
        }
    }
    let mut span = inside;
    if width > room {
        if shown.number {
            // Without decimals, and then a bit smaller, like whole numbers
            let small = view.face(&style, 85);
            let less = |face| narrow(&shown.text, value, &style.format, |t| letters.width(face, t) <= room);
            shown.text = if let Some(text) = less(face) {
                text
            } else if let Some(text) = less(small) {
                face = small;
                text
            } else {
                "#".repeat((room / letters.width(face, "#").max(1)).max(1) as usize)
            };
            width = letters.width(face, &shown.text);
        } else if !style.align.wrap && matches!(value, Value::Text(_)) && sheet.merged_at(place.at).is_none() {
            span = overflow(view, sheet, place.at, across, inside, width - room, clip);
        }
    }
    let across = if button > 0 && width > room { Across::Left } else { across };
    let left = left_of(across, cell, before, behind, width);
    let top = down(style.align.down, inside, letters.height(face), view.point());
    if sheet.grid && span != inside {
        clear_grid(frame, view, sheet, place.at, (left, left + width), span, clip, colours);
    }
    letters_with_lines(frame, view, (left, top), span.common(&clip), ink, face, &style, &shown.text, width);
    if shown.frozen {
        // A small corner: this result was not calculated here
        let side = view.pixels(12700 * 4);
        for row in 0..side {
            frame.fill(Box2::new(inside.right - side + row, inside.top + row, inside.right, inside.top + row + 1).common(&clip), colours.quiet);
        }
    }
}

fn left_of(across: Across, cell: Box2, before: i32, behind: i32, width: i32) -> i32 {
    match across {
        Across::Right => cell.right - behind - width,
        Across::Centre => cell.left + before + (cell.width() - before - behind - width) / 2,
        _ => cell.left + before,
    }
}
fn down(down: Down, inside: Box2, height: i32, one: i32) -> i32 {
    match down {
        Down::Top => inside.top,
        Down::Middle => inside.top + (inside.height() - height) / 2,
        Down::Bottom => inside.bottom - height - one / 2,
    }
}

#[allow(clippy::too_many_arguments)]
fn letters_with_lines(frame: &mut Frame, view: &View, at: (i32, i32), clip: Box2, ink: u32, face: Face, style: &Style, text: &str, width: i32) {
    frame.text(at, clip, ink, face, text);
    let foot = at.1 + frame.letters.ascent(face);
    let one = view.point().max(face.size as i32 / 1600);
    let mut line = |y: i32| frame.fill(Box2::new(at.0, y, at.0 + width, y + one).common(&clip), ink);
    if style.font.underline != Underline::None {
        line(foot + one);
    }
    if style.font.underline == Underline::Double {
        line(foot + 3 * one);
    }
    if style.font.strike {
        line(foot - face.size as i32 * 27 / 10_000);
    }
}

/// A number without a format loses decimals before it becomes `###`. It is rounded,
/// never cut.
fn narrow(text: &str, value: &Value, format: &Arc<str>, fits: impl Fn(&str) -> bool) -> Option<String> {
    let Value::Number(number) = value else { return None };
    if !format.eq_ignore_ascii_case("General") || text.contains(['E', 'e']) {
        return None;
    }
    let at = text.find([',', '.'])?;
    let decimals = text.len() - at - 1;
    (0..decimals.min(17)).rev().map(|places| {
        let rounded = format!("{number:.places$}");
        let rounded = if places > 0 { rounded.trim_end_matches('0').trim_end_matches('.') } else { &rounded };
        rounded.replace('.', &text[at..at + 1])
    }).find(|t| fits(t) && t != "-0" && (t != "0" || *number == 0.0))
}

/// No line of the grid goes through a text that covers other cells.
#[allow(clippy::too_many_arguments)]
fn clear_grid(frame: &mut Frame, view: &View, _sheet: &Sheet, at: At, (left, right): (i32, i32), span: Box2, clip: Box2, colours: &Colours) {
    let one = view.point();
    let mut column = at.column;
    // To the first cell that the text covers
    while column > 0 && view.place(Area::cell(At::new(at.row, column))).left > span.left {
        column -= 1;
    }
    while column < view.across.count() {
        let edge = view.place(Area::cell(At::new(at.row, column))).right;
        if edge > right || edge >= span.right {
            break;
        }
        if edge > left && view.across.size(column) > 0 {
            let line = Box2::new(edge - one, span.top, edge, span.bottom).common(&clip);
            // Not where a colour or a border is
            let plain = !line.is_empty() && frame.shows(line.left, line.top, colours.grid);
            if plain {
                frame.fill(line, colours.paper);
            }
        }
        column += 1;
    }
}

/// A long text covers empty cells beside it.
fn overflow(view: &View, sheet: &Sheet, at: At, across: Across, inside: Box2, more: i32, clip: Box2) -> Box2 {
    let free = |column: u32| {
        let at = At::new(at.row, column);
        sheet.cell(at).is_none_or(|c| c.is_blank()) && sheet.merged_at(at).is_none()
    };
    let (need_left, need_right) = match across {
        Across::Right => (more, 0),
        Across::Centre => (more / 2 + 1, more / 2 + 1),
        _ => (0, more),
    };
    let mut span = inside;
    let mut column = at.column;
    while span.right - inside.right < need_right && span.right < clip.right && column + 1 < view.across.count() && free(column + 1) {
        column += 1;
        span.right += view.across.size(column);
    }
    column = at.column;
    while inside.left - span.left < need_left && span.left > clip.left && column > 0 && free(column - 1) {
        column -= 1;
        span.left -= view.across.size(column);
    }
    span
}

fn marks(frame: &mut Frame, view: &View, sheet: &Sheet, colours: &Colours, extras: &Extras, part: &Part) {
    let one = view.point();
    let clip = part.clip;
    if let Some(filter) = &sheet.filter {
        for column in filter.area.first.column..=filter.area.last.column.min(part.area.last.column) {
            let at = At::new(filter.area.first.row, column);
            if part.area.contains(at) && view.across.size(column) > 0 {
                filter_button(frame, view.filter_button(at), clip, colours, filter.tests.contains_key(&(column - filter.area.first.column)), one);
            }
        }
    }
    for (area, colour) in extras.named.iter().filter(|n| view.shows(part, n.0)) {
        let b = line_box(view, *area, one);
        frame.tint(b.common(&clip), *colour, 28);
        frame.outline(b, clip, one, *colour);
    }
    if let Some(selection) = extras.selection.as_ref().filter(|_| extras.chart.is_none() && extras.picture.is_none()) {
        let active = sheet.merged_at(selection.active).unwrap_or(Area::cell(selection.active));
        let several = selection.areas.len() > 1 || selection.last() != active;
        if several {
            for area in selection.areas.iter().filter(|a| view.shows(part, **a)) {
                let b = line_box(view, *area, one).common(&clip);
                // The active cell stays bright
                let hole = line_box(view, active, one);
                if area.covers(&active) && !hole.common(&b).is_empty() {
                    let h = hole.common(&b);
                    for rest in [Box2::new(b.left, b.top, b.right, h.top), Box2::new(b.left, h.bottom, b.right, b.bottom), Box2::new(b.left, h.top, h.left, h.bottom), Box2::new(h.right, h.top, b.right, h.bottom)] {
                        frame.tint(rest, colours.accent, 36);
                    }
                } else {
                    frame.tint(b, colours.accent, 36);
                }
            }
        }
        for area in selection.areas.iter().filter(|a| view.shows(part, **a)) {
            let last = *area == selection.last();
            frame.outline(line_box(view, *area, one).grown(if last { one } else { 0 }), clip, if last { 2 * one } else { one }, colours.accent);
        }
        if extras.written.is_none() && selection.areas.len() == 1 && part.area.contains(selection.last().last) {
            let handle = view.handle(selection.last());
            frame.fill(handle.grown(one).common(&clip), colours.paper);
            frame.fill(handle.common(&clip), colours.accent);
        }
    }
    if let Some(area) = extras.filling.filter(|a| view.shows(part, *a)) {
        frame.outline(line_box(view, area, one), clip, one, colours.accent);
    }
    if let Some(area) = extras.copied.filter(|a| view.shows(part, *a)) {
        frame.dashes(line_box(view, area, one).grown(one), clip, 2 * one, colours.accent);
    }
}

fn line_box(view: &View, area: Area, one: i32) -> Box2 {
    let b = view.place(area);
    Box2::new(b.left - one, b.top - one, b.right, b.bottom)
}

fn filter_button(frame: &mut Frame, b: Box2, clip: Box2, colours: &Colours, active: bool, one: i32) {
    frame.fill(b.common(&clip), if active { colours.accent } else { colours.head });
    frame.outline(b, clip, one, colours.grid);
    let ink = if active { 0xffffff } else { colours.quiet };
    let half = b.width() / 4;
    let (x, y) = ((b.left + b.right) / 2, (b.top + b.bottom - half) / 2);
    for row in 0..=half {
        frame.fill(Box2::new(x - half + row, y + row, x + half - row + 1, y + row + 1).common(&clip), ink);
    }
}

fn headings(frame: &mut Frame, view: &View, colours: &Colours, extras: &Extras, parts: &[Part]) {
    let one = view.point();
    let (width, height) = view.head;
    let line = mix(colours.head, colours.ink, 40);
    frame.fill(Box2::new(0, 0, view.size.0, height), colours.head);
    frame.fill(Box2::new(0, 0, width, view.size.1), colours.head);
    let areas: &[Area] = extras.selection.as_ref().map_or(&[], |s| &s.areas);
    let (mut columns, mut rows) = (Vec::new(), Vec::new());
    for part in parts {
        let (c, r) = ((part.area.first.column, part.area.last.column, part.clip.left, part.clip.right), (part.area.first.row, part.area.last.row, part.clip.top, part.clip.bottom));
        if !columns.contains(&c) {
            columns.push(c);
        }
        if !rows.contains(&r) {
            rows.push(r);
        }
    }
    let mut one_head = |b: Box2, clip: Box2, name: &str, chosen: bool| {
        let clip = b.common(&clip);
        if chosen {
            frame.fill(clip, colours.head_chosen);
        }
        let face = view.head_face(chosen);
        let (w, h) = (frame.letters.width(face, name), frame.letters.height(face));
        let ink = if chosen { colours.ink } else { colours.quiet };
        frame.text((b.left + (b.width() - w) / 2, b.top + (b.height() - h) / 2), clip, ink, face, name);
    };
    for &(first, last, left, right) in &columns {
        for column in first..=last {
            let b = view.place(Area::cell(At::new(0, column)));
            if b.width() > 0 {
                let chosen = areas.iter().any(|a| (a.first.column..=a.last.column).contains(&column));
                one_head(Box2::new(b.left, 0, b.right - one, height - one), Box2::new(left, 0, right, height), &column_name(column), chosen);
            }
        }
    }
    for &(first, last, top, bottom) in &rows {
        for row in first..=last {
            let b = view.place(Area::cell(At::new(row, 0)));
            if b.height() > 0 {
                let chosen = areas.iter().any(|a| (a.first.row..=a.last.row).contains(&row));
                one_head(Box2::new(0, b.top, width - one, b.bottom - one), Box2::new(0, top, width, bottom), &format!("{}", row + 1), chosen);
            }
        }
    }
    frame.fill(Box2::new(0, height - one, view.size.0, height), line);
    frame.fill(Box2::new(width - one, 0, width, view.size.1), line);
}

impl View {
    /// The button of a filter lies in the title of its column.
    pub fn filter_button(&self, at: At) -> Box2 {
        let b = self.place(Area::cell(at));
        let side = self.pixels(12700 * 12).min(b.width()).min(b.height());
        let one = self.point();
        Box2::new(b.right - side - one, b.bottom - side - one, b.right - 2 * one, b.bottom - 2 * one)
    }
}
