//! Where GTK puts the widgets of a window. The sizes of single widgets are
//! close to those of GTK's own theme; the rules for boxes, grids, expanding,
//! alignment and margins are GTK's.
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use super::document::{Document, Path};
use crate::logic::designer_arrange::Rect;

#[derive(Clone, Copy, PartialEq)]
enum Axis {
    Across,
    Down,
}
use Axis::{Across, Down};

impl Axis {
    fn pick<T>(self, across: T, down: T) -> T {
        if self == Across { across } else { down }
    }
}

const WINDOW: (i32, i32) = (200, 200);
pub const EMPTY: i32 = 36;
/// Files can name any number; more is no window.
const MAX: i32 = 8192;
const MAX_CELLS: i32 = 256;

fn text_width(text: &str) -> i32 {
    let longest = text.lines().map(|line| line.chars().count()).max().unwrap_or(0);
    (longest.min(1000) as i32) * 15 / 2
}

pub fn is_vertical(doc: &Document, path: &[usize]) -> bool {
    doc.property(path, "orientation").is_some_and(|o| o == "vertical")
}

fn visible(doc: &Document, path: &[usize]) -> bool {
    doc.flag(path, "visible") != Some(false)
}

fn shown(doc: &Document, path: &[usize]) -> Vec<Path> {
    doc.children(path).into_iter().filter(|child| visible(doc, child)).collect()
}

fn margins(doc: &Document, path: &[usize], axis: Axis) -> (i32, i32) {
    let of = |name| doc.number(path, name).unwrap_or(0).clamp(0, MAX);
    axis.pick((of("margin-start"), of("margin-end")), (of("margin-top"), of("margin-bottom")))
}

/// A widget expands if it says so, else if something inside does.
fn expands(doc: &Document, path: &[usize], axis: Axis) -> bool {
    let own = doc.flag(path, axis.pick("hexpand", "vexpand"));
    own.unwrap_or_else(|| shown(doc, path).iter().any(|child| expands(doc, child, axis)))
}

fn spacing(doc: &Document, path: &[usize], name: &str) -> i32 {
    doc.number(path, name).unwrap_or(0).clamp(0, MAX)
}

/// Column, row, width and height in cells.
pub fn cell(doc: &Document, path: &[usize]) -> (i32, i32, i32, i32) {
    let of = |name| doc.layout(path, name);
    let place = |v: Option<i32>| v.unwrap_or(0).clamp(0, MAX_CELLS - 1);
    let span = |v: Option<i32>| v.unwrap_or(1).clamp(1, MAX_CELLS);
    (place(of("column")), place(of("row")), span(of("column-span")), span(of("row-span")))
}

struct Track {
    size: i32,
    expand: bool,
}

/// The columns or rows of a grid at their natural size.
fn tracks(doc: &Document, path: &[usize], axis: Axis) -> Vec<Track> {
    let gap = spacing(doc, path, axis.pick("column-spacing", "row-spacing"));
    let mut tracks: Vec<Track> = Vec::new();
    let mut children: Vec<(usize, usize, Path)> = Vec::new();
    for child in shown(doc, path) {
        let (column, row, width, height) = cell(doc, &child);
        let (at, span) = axis.pick((column, width), (row, height));
        children.push((at as usize, span as usize, child));
    }
    // Those in one track first, the others share out what is missing.
    children.sort_by_key(|(_, span, _)| *span);
    for (at, span, child) in children {
        while tracks.len() < at + span {
            tracks.push(Track { size: 0, expand: false });
        }
        let own = &mut tracks[at..at + span];
        let have: i32 = own.iter().map(|t| t.size).sum::<i32>() + gap * (span as i32 - 1);
        let missing = (outer(doc, &child, axis) - have).max(0);
        share(own, missing, |_| true);
        if expands(doc, &child, axis) && !own.iter().any(|t| t.expand) {
            own.iter_mut().for_each(|t| t.expand = true);
        }
    }
    if doc.flag(path, axis.pick("column-homogeneous", "row-homogeneous")) == Some(true) {
        let largest = tracks.iter().map(|t| t.size).max().unwrap_or(0);
        tracks.iter_mut().for_each(|t| t.size = largest);
    }
    tracks
}

fn share(tracks: &mut [Track], extra: i32, takes: impl Fn(&Track) -> bool) {
    let count = tracks.iter().filter(|t| takes(t)).count() as i32;
    let mut left = extra;
    for (i, track) in tracks.iter_mut().filter(|t| takes(t)).enumerate() {
        let part = left / (count - i as i32);
        track.size += part;
        left -= part;
    }
}

/// The natural size of a widget without its margins.
fn natural(doc: &Document, path: &[usize], axis: Axis) -> i32 {
    let class = doc.class(path);
    let children = shown(doc, path);
    let text = |name| doc.property(path, name).unwrap_or_default();
    let largest = || children.iter().map(|c| outer(doc, c, axis)).max().unwrap_or(EMPTY);
    let along = |vertical: bool| (axis == Down) == vertical;
    let size = match class.as_str() {
        "GtkBox" => {
            if children.is_empty() {
                EMPTY
            } else if along(is_vertical(doc, path)) {
                let sizes = children.iter().map(|c| outer(doc, c, axis));
                let sum = if doc.flag(path, "homogeneous") == Some(true) { largest() * children.len() as i32 } else { sizes.sum() };
                sum + spacing(doc, path, "spacing") * (children.len() as i32 - 1)
            } else {
                largest()
            }
        }
        "GtkGrid" => {
            let tracks = tracks(doc, path, axis);
            let gaps = spacing(doc, path, axis.pick("column-spacing", "row-spacing")) * (tracks.len() as i32 - 1).max(0);
            if tracks.is_empty() { EMPTY } else { tracks.iter().map(|t| t.size).sum::<i32>() + gaps }
        }
        "GtkFrame" => axis.pick(largest().max(text_width(&text("label"))) + 2, largest() + 2 + frame_title(doc, path)),
        "GtkScrolledWindow" => {
            doc.number(path, axis.pick("min-content-width", "min-content-height")).unwrap_or(-1).max(46)
        }
        "GtkHeaderBar" => axis.pick(children.iter().map(|c| outer(doc, c, Across) + 6).sum::<i32>() + 90, 46),
        "GtkSeparator" => 1,
        "GtkLabel" => {
            let label = text("label");
            axis.pick(text_width(&label), 17 * label.lines().count().max(1) as i32)
        }
        "GtkImage" => doc.number(path, "pixel-size").filter(|v| *v > 0).unwrap_or(16),
        "GtkButton" | "GtkToggleButton" => {
            let inner = children.first().map(|_| largest());
            axis.pick(inner.unwrap_or_else(|| text_width(&text("label"))).max(16) + 20, inner.unwrap_or(24).max(24) + 10)
        }
        "GtkCheckButton" => axis.pick(text_width(&text("label")) + 24, 24),
        "GtkSwitch" => axis.pick(48, 26),
        "GtkEntry" | "GtkSearchEntry" => axis.pick(171, 34),
        "GtkSpinButton" => axis.pick(130, 34),
        "GtkDropDown" => axis.pick(60, 34),
        "GtkProgressBar" | "GtkLevelBar" => axis.pick(150, if doc.flag(path, "show-text") == Some(true) { 24 } else { 6 }),
        "GtkScale" => if along(is_vertical(doc, path)) { 100 } else { 34 },
        "GtkSpinner" => 16,
        "GtkTextView" => axis.pick(12, 20),
        "GtkListBox" => if children.is_empty() { EMPTY } else { axis.pick(largest() + 4, children.iter().map(|c| outer(doc, c, Down) + 4).sum()) },
        _ if children.is_empty() => axis.pick(text_width(&class).max(EMPTY) + 16, EMPTY),
        _ => axis.pick(largest(), children.iter().map(|c| outer(doc, c, Down)).sum()),
    };
    let asked = doc.number(path, axis.pick("width-request", "height-request")).unwrap_or(-1);
    size.max(asked).clamp(1, MAX)
}

fn frame_title(doc: &Document, path: &[usize]) -> i32 {
    if doc.property(path, "label").unwrap_or_default().is_empty() { 0 } else { 21 }
}

fn outer(doc: &Document, path: &[usize], axis: Axis) -> i32 {
    let (before, after) = margins(doc, path, axis);
    natural(doc, path, axis) + before + after
}

pub fn is_window(class: &str) -> bool {
    class != "GtkScrolledWindow" && (class.ends_with("Window") || class.ends_with("Dialog"))
}

/// The title bar of a window, and what is below it.
fn window_parts(doc: &Document, top: &[usize]) -> (Option<Path>, Vec<Path>) {
    let mut content = shown(doc, top);
    let bar = content.iter().position(|c| doc.slot(c).as_deref() == Some("titlebar"));
    (bar.map(|i| content.remove(i)), content)
}

/// The size of the window's content.
pub fn window_size(doc: &Document, top: &[usize]) -> (i32, i32) {
    if !is_window(&doc.class(top)) {
        return (outer(doc, top, Across), outer(doc, top, Down));
    }
    let (bar, content) = window_parts(doc, top);
    let side = |axis: Axis| {
        let content = content.iter().map(|c| outer(doc, c, axis)).max().unwrap_or(axis.pick(WINDOW.0, WINDOW.1));
        let bar = bar.as_ref().map_or(0, |c| outer(doc, c, axis));
        let content = axis.pick(content.max(bar), content + bar);
        let asked = doc.number(top, axis.pick("default-width", "default-height")).unwrap_or(-1);
        content.max(asked).clamp(1, MAX)
    };
    (side(Across), side(Down))
}

/// Every visible widget and its place in the window, outer ones first.
pub fn place(doc: &Document, top: &[usize]) -> Vec<(Path, Rect)> {
    let (w, h) = window_size(doc, top);
    let whole = Rect { x: 0, y: 0, w, h };
    let mut out = vec![];
    if !is_window(&doc.class(top)) {
        put(doc, top, whole, &mut out);
        return out;
    }
    out.push((top.to_vec(), whole));
    let (bar, content) = window_parts(doc, top);
    let bar_h = bar.as_ref().map_or(0, |bar| outer(doc, bar, Down));
    for bar in &bar {
        put(doc, bar, Rect { h: bar_h, ..whole }, &mut out);
    }
    for child in &content {
        put(doc, child, Rect { y: bar_h, h: (h - bar_h).max(1), ..whole }, &mut out);
    }
    out
}

/// One direction of the room a widget gets: margins off, then its alignment.
fn align(doc: &Document, path: &[usize], axis: Axis, start: i32, room: i32) -> (i32, i32) {
    let (before, after) = margins(doc, path, axis);
    let room = (room - before - after).max(1);
    let start = start + before;
    let size = natural(doc, path, axis).min(room);
    match doc.property(path, axis.pick("halign", "valign")).as_deref() {
        Some("start" | "baseline") => (start, size),
        Some("center") => (start + (room - size) / 2, size),
        Some("end") => (start + room - size, size),
        _ => (start, room),
    }
}

fn put(doc: &Document, path: &[usize], room: Rect, out: &mut Vec<(Path, Rect)>) {
    let (x, w) = align(doc, path, Across, room.x, room.w);
    let (y, h) = align(doc, path, Down, room.y, room.h);
    let own = Rect { x, y, w, h };
    out.push((path.to_vec(), own));
    let children = shown(doc, path);
    match doc.class(path).as_str() {
        "GtkBox" => {
            let axis = if is_vertical(doc, path) { Down } else { Across };
            let gap = spacing(doc, path, "spacing");
            let mut parts: Vec<Track> =
                children.iter().map(|c| Track { size: outer(doc, c, axis), expand: expands(doc, c, axis) }).collect();
            let gaps = gap * (parts.len() as i32 - 1).max(0);
            if doc.flag(path, "homogeneous") == Some(true) {
                parts.iter_mut().for_each(|p| p.size = 0);
                share(&mut parts, (axis.pick(w, h) - gaps).max(0), |_| true);
            } else {
                let used = parts.iter().map(|p| p.size).sum::<i32>() + gaps;
                share(&mut parts, (axis.pick(w, h) - used).max(0), |p| p.expand);
            }
            let mut at = axis.pick(x, y);
            for (child, part) in children.iter().zip(&parts) {
                let room = axis.pick(Rect { x: at, w: part.size, ..own }, Rect { y: at, h: part.size, ..own });
                put(doc, child, room, out);
                at += part.size + gap;
            }
        }
        "GtkGrid" => {
            let lines = |axis: Axis, start: i32, room: i32| {
                let gap = spacing(doc, path, axis.pick("column-spacing", "row-spacing"));
                let mut tracks = tracks(doc, path, axis);
                let used = tracks.iter().map(|t| t.size).sum::<i32>() + gap * (tracks.len() as i32 - 1).max(0);
                let even = doc.flag(path, axis.pick("column-homogeneous", "row-homogeneous")) == Some(true);
                share(&mut tracks, (room - used).max(0), |t| t.expand || even);
                let mut at = start;
                let places: Vec<(i32, i32)> = tracks
                    .iter()
                    .map(|t| {
                        let place = (at, at + t.size);
                        at += t.size + gap;
                        place
                    })
                    .collect();
                places
            };
            let (columns, rows) = (lines(Across, x, w), lines(Down, y, h));
            for child in &children {
                let (column, row, width, height) = cell(doc, child);
                let (left, top) = (columns[column as usize].0, rows[row as usize].0);
                let (right, bottom) = (columns[(column + width - 1) as usize].1, rows[(row + height - 1) as usize].1);
                put(doc, child, Rect { x: left, y: top, w: right - left, h: bottom - top }, out);
            }
        }
        "GtkHeaderBar" => {
            // The window's own button is at the right end.
            let (mut left, mut right) = (x + 6, x + w - 40);
            for child in &children {
                let size = outer(doc, child, Across);
                let at = match doc.slot(child).as_deref() {
                    Some("title") => x + (w - size) / 2,
                    Some("end") => {
                        right -= size + 6;
                        right + 6
                    }
                    _ => {
                        left += size + 6;
                        left - size - 6
                    }
                };
                put(doc, child, Rect { x: at, w: size, y: y + 6, h: (h - 12).max(1) }, out);
            }
        }
        "GtkFrame" => {
            let title = frame_title(doc, path);
            let inside = Rect { x: x + 1, y: y + title + 1, w: (w - 2).max(1), h: (h - title - 2).max(1) };
            children.iter().for_each(|child| put(doc, child, inside, out));
        }
        class if super::document::holds_one(class) || matches!(class, "GtkButton" | "GtkToggleButton") => {
            children.iter().for_each(|child| put(doc, child, own, out));
        }
        // Lists, and containers the designer does not know: one below the other.
        _ => {
            let mut at = y;
            for child in &children {
                let size = outer(doc, child, Down);
                put(doc, child, Rect { x, y: at, w, h: size }, out);
                at += size;
            }
        }
    }
}

/// Where a widget goes that is dropped at this point: container and number of
/// the child it goes in front of.
pub fn target(doc: &Document, places: &[(Path, Rect)], x: i32, y: i32, moving: Option<&[usize]>) -> Option<(Path, usize)> {
    let free = |path: &Path| {
        let class = doc.class(path);
        let count = doc.children(path).iter().filter(|child| Some(child.as_slice()) != moving).count();
        super::document::holds_widgets(&class) && !(super::document::holds_one(&class) && count > 0)
    };
    let outside = |path: &Path| !moving.is_some_and(|m| path.starts_with(m));
    let (parent, _) = places.iter().rev().find(|(path, r)| r.contains(x, y) && outside(path) && free(path))?;
    let across = matches!(doc.class(parent).as_str(), "GtkBox" | "GtkHeaderBar") && !is_vertical(doc, parent);
    let down = !across;
    let children = doc.children(parent);
    let before = |child: &Path| {
        let place = places.iter().find(|(path, _)| path == child).map(|(_, r)| *r);
        place.is_some_and(|r| if down { y < r.y + r.h / 2 } else { x < r.x + r.w / 2 })
    };
    let index = children.iter().position(before).unwrap_or(children.len());
    Some((parent.clone(), index))
}

/// The cell of a grid at a point; behind the last one there is a new one.
pub fn cell_at(doc: &Document, places: &[(Path, Rect)], grid: &[usize], x: i32, y: i32) -> (i32, i32) {
    let place = |path: &Path| places.iter().find(|(p, _)| p == path).map(|(_, r)| *r);
    let (mut column, mut row) = (0, 0);
    for child in doc.children(grid) {
        let Some(r) = place(&child) else { continue };
        let (c, l, w, h) = cell(doc, &child);
        if x >= r.x {
            column = column.max(if x >= r.right() { c + w } else { c });
        }
        if y >= r.y {
            row = row.max(if y >= r.bottom() { l + h } else { l });
        }
    }
    (column.min(MAX_CELLS - 1), row.min(MAX_CELLS - 1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::format;

    fn doc(inner: &str) -> Document {
        let text = format!("<interface><object class='GtkWindow'><property name='default-width'>400</property><property name='default-height'>300</property><child>{inner}</child></object></interface>");
        Document::read(&text).unwrap()
    }

    fn object(class: &str, properties: &[(&str, &str)], rest: &str) -> String {
        let properties: String = properties.iter().map(|(n, v)| format!("<property name='{n}'>{v}</property>")).collect();
        format!("<object class='{class}'>{properties}{rest}</object>")
    }

    fn child(inner: String) -> String {
        format!("<child>{inner}</child>")
    }

    fn rects(doc: &Document) -> Vec<(i32, i32, i32, i32)> {
        place(doc, &[0]).iter().map(|(_, r)| (r.x, r.y, r.w, r.h)).collect()
    }

    #[test]
    fn a_box_shares_what_is_left() {
        let rest = [
            child(object("GtkEntry", &[], "")),
            child(object("GtkTextView", &[("vexpand", "true")], "")),
            child(object("GtkButton", &[("label", "OK"), ("halign", "end")], "")),
        ];
        let all = [("orientation", "vertical"), ("spacing", "10"), ("margin-top", "18"), ("margin-start", "18"), ("margin-end", "18"), ("margin-bottom", "18")];
        let doc = doc(&object("GtkBox", &all, &rest.concat()));
        assert_eq!(rects(&doc), [(0, 0, 400, 300), (18, 18, 364, 264), (18, 18, 364, 34), (18, 62, 364, 176), (346, 248, 36, 34)]);
    }

    #[test]
    fn expanding_is_passed_on() {
        let inner = object("GtkBox", &[], &child(object("GtkEntry", &[("hexpand", "true")], "")));
        let rest = [child(object("GtkLabel", &[("label", "ab")], "")), child(inner)].concat();
        assert_eq!(rects(&doc(&object("GtkBox", &[], &rest)))[2..], [(0, 0, 15, 300), (15, 0, 385, 300), (15, 0, 385, 300)]);
    }

    fn at(column: i32, row: i32, span: i32) -> String {
        format!("<layout><property name='column'>{column}</property><property name='row'>{row}</property><property name='column-span'>{span}</property></layout>")
    }

    fn grid() -> Document {
        let rest = [
            child(object("GtkLabel", &[("label", "Name")], &at(0, 0, 1))),
            child(object("GtkEntry", &[("hexpand", "true")], &at(1, 0, 1))),
            child(object("GtkEntry", &[], &at(0, 1, 2))),
        ];
        doc(&object("GtkGrid", &[("column-spacing", "10"), ("row-spacing", "6")], &rest.concat()))
    }

    #[test]
    fn a_grid_lines_up() {
        assert_eq!(rects(&grid())[2..], [(0, 0, 30, 34), (40, 0, 360, 34), (0, 40, 400, 34)]);
    }

    #[test]
    fn finds_the_place_for_a_new_widget() {
        let doc = grid();
        let places = place(&doc, &[0]);
        assert_eq!(target(&doc, &places, 200, 200, None).map(|t| t.0), Some(vec![0, 0]));
        assert_eq!(cell_at(&doc, &places, &[0, 0], 200, 200), (1, 2));
        assert_eq!(cell_at(&doc, &places, &[0, 0], 5, 5), (0, 0));
        let doc = super::tests::doc(&object("GtkBox", &[("orientation", "vertical")], &[child(object("GtkEntry", &[], "")), child(object("GtkEntry", &[], ""))].concat()));
        let places = place(&doc, &[0]);
        for (y, index) in [(5, 0), (30, 1), (50, 1), (60, 2), (250, 2)] {
            assert_eq!(target(&doc, &places, 50, y, None), Some((vec![0, 0], index)), "{y}");
        }
    }

    #[test]
    fn odd_numbers_do_no_harm() {
        let all = [("spacing", "-5"), ("margin-top", "2147483647"), ("width-request", "2147483647")];
        let inner = object("GtkGrid", &all, &child(object("GtkLabel", &[], &at(-3, 2147483647, 2147483647))));
        assert_eq!(rects(&doc(&inner)).len(), 3);
    }
}
