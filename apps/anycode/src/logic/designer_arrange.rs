//! Where the controls of a form are: held sides, docking, moving into other
//! containers, lining up and the guides shown while dragging.

use alloc::string::String;
use alloc::vec::Vec;

use super::designer::{
    is_addable_container_kind, is_paged_kind, normalized_layout_value, paged_content_height, parse_box_edges,
    parse_boolish, DesignerControl, DesignerControlKind as Kind, DesignerDocument,
};

pub const LEFT: u32 = 1;
pub const TOP: u32 = 2;
pub const RIGHT: u32 = 4;
pub const BOTTOM: u32 = 8;
const SIDES: [(u32, &str); 4] = [(LEFT, "Left"), (TOP, "Top"), (RIGHT, "Right"), (BOTTOM, "Bottom")];

/// "Left, Top" as bits. Anything unknown is left out.
pub fn parse_sides(text: &str) -> u32 {
    text.split(',').fold(0, |sum, part| {
        let side = SIDES.iter().find(|(_, name)| name.eq_ignore_ascii_case(part.trim()));
        sum | side.map_or(0, |(bit, _)| *bit)
    })
}

pub fn side_names(sides: u32) -> impl Iterator<Item = &'static str> {
    SIDES.iter().filter(move |(bit, _)| sides & bit != 0).map(|(_, name)| *name)
}

pub fn sides_text(sides: u32) -> String {
    let names: Vec<&str> = side_names(sides).collect();
    if names.is_empty() { String::from("None") } else { names.join(", ") }
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub fn right(&self) -> i32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> i32 {
        self.y + self.h
    }
    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }
    pub fn touches(&self, other: &Rect) -> bool {
        self.x < other.right() && other.x < self.right() && self.y < other.bottom() && other.y < self.bottom()
    }
    /// The rectangle between two corners, in any order.
    pub fn between(a: (i32, i32), b: (i32, i32)) -> Self {
        Self { x: a.0.min(b.0), y: a.1.min(b.1), w: (a.0 - b.0).abs(), h: (a.1 - b.1).abs() }
    }
    pub fn around(all: &[Rect]) -> Option<Self> {
        all.iter().copied().reduce(|a, b| {
            let (x, y) = (a.x.min(b.x), a.y.min(b.y));
            Self { x, y, w: a.right().max(b.right()) - x, h: a.bottom().max(b.bottom()) - y }
        })
    }
}

/// The same rule as in anyUI: held on both sides it grows, on the far one it
/// moves along, on none it stays in the middle.
pub fn anchored(r: Rect, sides: u32, old: (u32, u32), new: (u32, u32)) -> Rect {
    let axis = |at: i32, len: i32, old: u32, new: u32, near: u32, far: u32| {
        let more = new as i32 - old as i32;
        match (sides & near != 0, sides & far != 0) {
            (true, true) => (at, (len + more).max(1)),
            (true, false) => (at, len),
            (false, true) => (at + more, len),
            (false, false) => (at + more / 2, len),
        }
    };
    let (x, w) = axis(r.x, r.w, old.0, new.0, LEFT, RIGHT);
    let (y, h) = axis(r.y, r.h, old.1, new.1, TOP, BOTTOM);
    Rect { x, y, w, h }
}

/// Height above the area an opened expander gives its content.
pub fn header(control: &DesignerControl) -> i32 {
    if control.kind == Kind::Expander { 32 } else { 0 }
}

/// These containers give their content its place themselves.
pub fn places_content(kind: &Kind) -> bool {
    matches!(kind, Kind::FlowPanel | Kind::StackPanel | Kind::SplitView | Kind::TableLayout)
}

/// Where a new control hides none of the others: below them, else in a gap,
/// else a little beside the ones that lie in the corner already.
pub fn free_place(room: (i32, i32), taken: &[Rect], size: (i32, i32)) -> (i32, i32) {
    let bottom = taken.iter().map(Rect::bottom).max().unwrap_or(0);
    if bottom + 16 + size.1 <= room.1 {
        return (16, bottom + 16);
    }
    let free = |x: i32, y: i32| {
        let wanted = Rect { x: x - 8, y: y - 8, w: size.0 + 16, h: size.1 + 16 };
        !taken.iter().any(|r| r.touches(&wanted))
    };
    let last = |room: i32, size: i32| (room - size - 8).max(0);
    for y in (16..=last(room.1, size.1)).step_by(8) {
        if let Some(x) = (16..=last(room.0, size.0)).step_by(8).find(|x| free(*x, y)) {
            return (x, y);
        }
    }
    let corner = (2..32).map(|n| n * 8).find(|at| !taken.iter().any(|r| (r.x, r.y) == (*at, *at)));
    let corner = corner.unwrap_or(16);
    (corner, corner)
}

fn docks(control: &DesignerControl) -> &'static str {
    normalized_layout_value(&control.property_value("Dock"))
}

impl DesignerControl {
    pub fn rect(&self) -> Rect {
        Rect { x: self.x, y: self.y, w: self.width as i32, h: self.height as i32 }
    }

    fn set_rect(&mut self, r: Rect) {
        self.x = r.x;
        self.y = r.y;
        self.width = r.w.max(1) as u32;
        self.height = r.h.max(1) as u32;
    }

    pub fn is_docked(&self) -> bool {
        docks(self) != "none"
    }
}

impl DesignerDocument {
    pub fn control(&self, name: &str) -> Option<&DesignerControl> {
        self.controls.iter().find(|control| control.name == name)
    }

    /// The container a control is really in; without one it is on the form.
    pub fn container_of(&self, control: &DesignerControl) -> Option<&DesignerControl> {
        let parent = self.control(control.parent_name()?)?;
        (is_addable_container_kind(&parent.kind) || is_paged_kind(&parent.kind)).then_some(parent)
    }

    /// Whether the user may put the control somewhere by hand.
    pub fn is_free(&self, name: &str) -> bool {
        let Some(control) = self.control(name) else { return false };
        !control.is_docked() && !self.container_of(control).is_some_and(|p| places_content(&p.kind))
    }

    /// Whether a container further up decides where this control really is.
    pub fn placed_by_container(&self, name: &str) -> bool {
        let mut next = self.control(name);
        for _ in 0..16 {
            let Some(parent) = next.and_then(|control| self.container_of(control)) else { return false };
            if places_content(&parent.kind) {
                return true;
            }
            next = Some(parent);
        }
        false
    }

    pub fn is_inside(&self, name: &str, outer: &str) -> bool {
        let mut next = self.control(name);
        for _ in 0..16 {
            let Some(parent) = next.and_then(|control| self.container_of(control)) else { return false };
            if parent.name == outer {
                return true;
            }
            next = Some(parent);
        }
        false
    }

    /// The given controls without those whose container is also given.
    pub fn outermost(&self, names: &[String]) -> Vec<String> {
        let inside = |name: &String| names.iter().any(|outer| outer != name && self.is_inside(name, outer));
        names.iter().filter(|name| !inside(name)).cloned().collect()
    }

    pub fn resize_form(&mut self, width: u32, height: u32) {
        let old = (self.width, self.height);
        self.width = width;
        self.height = height;
        self.follow(None, old, (width, height));
        self.settle();
    }

    /// A container got another size; what it holds follows.
    pub(super) fn content_resized(&mut self, name: &str, old: (u32, u32)) {
        self.content_followed(name, old);
        self.settle();
    }

    fn content_followed(&mut self, name: &str, old: (u32, u32)) {
        let Some(control) = self.control(name) else { return };
        let new = (control.width, control.height);
        let (old, new) = if is_paged_kind(&control.kind) {
            // Pages have a height of their own.
            let page = paged_content_height(control);
            ((old.0, page), (new.0, page))
        } else {
            (old, new)
        };
        if old != new {
            self.follow(Some(name), old, new);
        }
    }

    fn follow(&mut self, container: Option<&str>, old: (u32, u32), new: (u32, u32)) {
        for name in self.children(container) {
            let Some(control) = self.controls.iter_mut().find(|c| c.name == name) else { continue };
            if control.is_docked() {
                continue;
            }
            let before = (control.width, control.height);
            let mut place = anchored(control.rect(), control.sides(), old, new);
            if is_paged_kind(&control.kind) && place.h != control.height as i32 {
                // The pages grow, the bar above them does not.
                let page = paged_content_height(control) as i32 + place.h - control.height as i32;
                control.set_custom_property("PageHeight", &alloc::format!("{}", page.max(1)));
                place.h = control.height as i32;
            }
            control.set_rect(place);
            self.content_followed(&name, before);
        }
    }

    pub fn children(&self, container: Option<&str>) -> Vec<String> {
        let inside = |c: &&DesignerControl| self.container_of(c).map(|p| p.name.as_str()) == container;
        self.controls.iter().filter(inside).map(|c| c.name.clone()).collect()
    }

    /// Give docked controls the place anyUI will give them.
    pub fn settle(&mut self) {
        self.settle_in(None, 0);
    }

    fn settle_in(&mut self, container: Option<&str>, depth: u32) {
        if depth > 16 {
            return;
        }
        let children = self.children(container);
        let (width, height, inset, title) = match container.and_then(|name| self.control(name)) {
            Some(c) if places_content(&c.kind) || is_paged_kind(&c.kind) => (0, 0, (0, 0, 0, 0), 0),
            Some(c) => {
                let title = if c.kind == Kind::GroupBox && !c.text.is_empty() { 24 } else { 0 };
                let inset = parse_box_edges(&c.property_value("Padding"));
                (c.width as i32, c.height as i32 - header(c), inset, title)
            }
            None => (self.width as i32, self.height as i32, (0, 0, 0, 0), 0),
        };
        let (mut left, mut top) = (inset.0, inset.1 + title);
        let (mut right, mut bottom) = (width - inset.2, height - inset.3);
        for name in children {
            let Some(control) = self.controls.iter_mut().find(|c| c.name == name) else { continue };
            let before = (control.width, control.height);
            let hidden = parse_boolish(&control.property_value("Visible")) == Some(false);
            if width > 0 && !hidden {
                let (ml, mt, mr, mb) = parse_box_edges(&control.property_value("Margin"));
                let Rect { x, y, w, h } = control.rect();
                let (wide, high) = (right - left - ml - mr, bottom - top - mt - mb);
                let place = match docks(control) {
                    "top" => {
                        let at = Rect { x: left + ml, y: top + mt, w: wide, h };
                        top += h + mt + mb;
                        at
                    }
                    "bottom" => {
                        let at = Rect { x: left + ml, y: bottom - h - mb, w: wide, h };
                        bottom -= h + mt + mb;
                        at
                    }
                    "left" => {
                        let at = Rect { x: left + ml, y: top + mt, w, h: high };
                        left += w + ml + mr;
                        at
                    }
                    "right" => {
                        let at = Rect { x: right - w - mr, y: top + mt, w, h: high };
                        right -= w + ml + mr;
                        at
                    }
                    "fill" => Rect { x: left + ml, y: top + mt, w: wide, h: high },
                    _ => Rect { x, y, w, h },
                };
                control.set_rect(place);
            }
            self.content_followed(&name, before);
            self.settle_in(Some(&name), depth + 1);
        }
    }

    /// Remove controls together with what is inside them.
    pub fn remove_controls(&mut self, names: &[String]) {
        let gone: Vec<String> = self
            .controls
            .iter()
            .filter(|c| names.iter().any(|name| *name == c.name || self.is_inside(&c.name, name)))
            .map(|c| c.name.clone())
            .collect();
        self.controls.retain(|c| !gone.contains(&c.name));
        self.settle();
    }

    /// The controls and their content, ready to be pasted.
    pub fn copies(&self, names: &[String]) -> Vec<DesignerControl> {
        let taken = |c: &&DesignerControl| names.iter().any(|name| *name == c.name || self.is_inside(&c.name, name));
        self.controls.iter().filter(taken).cloned().collect()
    }

    /// Adds copies under new names, returns the names of the outermost ones.
    /// Those keep their container when the form still has it.
    pub fn paste(&mut self, copies: &[DesignerControl], offset: i32) -> Vec<String> {
        let mut names: Vec<(String, String)> = Vec::new();
        let mut outer = Vec::new();
        for copy in copies {
            let name = self.next_control_name(super::designer::default_control_base_name(copy.kind.as_str()));
            let mut control = copy.clone();
            control.name = name.clone();
            // The original's functions belong to the original.
            control.properties.retain(|property| !property.name.starts_with("On"));
            let parent = copy.parent_name().map(String::from);
            match parent.as_ref().and_then(|p| names.iter().find(|(old, _)| old == p)) {
                Some((_, new)) => control.set_parent_name(Some(new)),
                None => {
                    let parent = parent.filter(|p| self.control(p).is_some());
                    control.set_parent_name(parent.as_deref());
                    let (x, y, w, h) = self.fit_bounds_to_container(
                        parent.as_deref(),
                        copy.x + offset,
                        copy.y + offset,
                        copy.width,
                        copy.height,
                    );
                    control.set_rect(Rect { x, y, w: w as i32, h: h as i32 });
                    outer.push(name.clone());
                }
            }
            names.push((copy.name.clone(), name));
            self.controls.push(control);
        }
        self.settle();
        outer
    }

    /// Put a control into another container, `at` is its place there.
    pub fn move_into(&mut self, name: &str, container: Option<&str>, page: Option<u32>, at: (i32, i32)) {
        let Some(index) = self.controls.iter().position(|c| c.name == name) else { return };
        if container.is_some_and(|c| c == name || self.is_inside(c, name)) {
            return;
        }
        // Behind its container in the list, as code and drawing follow it.
        let mut moved = self.copies(&[String::from(name)]);
        moved.sort_by_key(|c| c.name != name);
        self.controls.retain(|c| !moved.iter().any(|m| m.name == c.name));
        let top = &mut moved[0];
        top.set_parent_name(container);
        top.set_page_index(page);
        let (x, y, w, h) = self.fit_bounds_to_container(container, at.0, at.1, top.width, top.height);
        top.set_rect(Rect { x, y, w: w as i32, h: h as i32 });
        let before = container.and_then(|c| self.controls.iter().position(|o| o.name == c)).map_or(0, |i| i + 1);
        let place = index.min(self.controls.len()).max(before);
        // On top of what is already there.
        let place = if place < self.controls.len() { self.controls.len() } else { place };
        self.controls.splice(place..place, moved);
        self.settle();
    }

    /// Draw the controls in front of or behind their neighbours. The order
    /// also decides which docked control gets its edge first.
    pub fn reorder(&mut self, names: &[String], to_front: bool) {
        let (mut moved, mut rest): (Vec<_>, Vec<_>) =
            self.controls.drain(..).partition(|c| names.contains(&c.name));
        if to_front {
            rest.append(&mut moved);
        } else {
            // Containers stay in front of what is inside them.
            let parents: Vec<String> = moved.iter().filter_map(|c| c.parent_name().map(String::from)).collect();
            let place = rest.iter().rposition(|c| parents.contains(&c.name)).map_or(0, |i| i + 1);
            rest.splice(place..place, moved);
        }
        self.controls = rest;
        self.settle();
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Align {
    Left,
    Center,
    Right,
    Top,
    Middle,
    Bottom,
    SameWidth,
    SameHeight,
    SpreadAcross,
    SpreadDown,
}

/// Lines up rectangles; the last one, selected last, is the model.
pub fn align(all: &mut [Rect], how: Align) {
    let Some(model) = all.last().copied() else { return };
    match how {
        Align::Left => all.iter_mut().for_each(|r| r.x = model.x),
        Align::Center => all.iter_mut().for_each(|r| r.x = model.x + (model.w - r.w) / 2),
        Align::Right => all.iter_mut().for_each(|r| r.x = model.right() - r.w),
        Align::Top => all.iter_mut().for_each(|r| r.y = model.y),
        Align::Middle => all.iter_mut().for_each(|r| r.y = model.y + (model.h - r.h) / 2),
        Align::Bottom => all.iter_mut().for_each(|r| r.y = model.bottom() - r.h),
        Align::SameWidth => all.iter_mut().for_each(|r| r.w = model.w),
        Align::SameHeight => all.iter_mut().for_each(|r| r.h = model.h),
        Align::SpreadAcross => spread(all, |r| (r.x, r.w), |r, x| r.x = x),
        Align::SpreadDown => spread(all, |r| (r.y, r.h), |r, y| r.y = y),
    }
}

/// The outer ones stay, the ones between get equal gaps.
fn spread(all: &mut [Rect], get: impl Fn(&Rect) -> (i32, i32), set: impl Fn(&mut Rect, i32)) {
    let mut order: Vec<usize> = (0..all.len()).collect();
    order.sort_by_key(|&i| get(&all[i]).0);
    let (Some(&first), Some(&last)) = (order.first(), order.last()) else { return };
    let gaps = all.len() as i32 - 1;
    if gaps < 2 {
        return;
    }
    let start = get(&all[first]).0;
    let end = get(&all[last]).0 + get(&all[last]).1;
    let free = end - start - all.iter().map(|r| get(r).1).sum::<i32>();
    let mut used = 0;
    for (i, &index) in order.iter().enumerate() {
        let at = start + used + free * i as i32 / gaps;
        used += get(&all[index]).1;
        set(&mut all[index], at);
    }
}

/// A line that shows what a dragged control lines up with.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Guide {
    pub upright: bool,
    pub at: i32,
    pub from: i32,
    pub to: i32,
}

/// Closer than this, a control jumps to the line.
const NEAR: i32 = 5;
/// Usual distance to the container's edge.
const EDGE: i32 = 16;
/// Usual distance to a neighbour.
const GAP: i32 = 8;
const GRID: i32 = 8;

/// Edges of the dragged control that may jump.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Edges {
    pub left: bool,
    pub right: bool,
    pub top: bool,
    pub bottom: bool,
}

impl Edges {
    pub const ALL: Self = Self { left: true, right: true, top: true, bottom: true };
}

/// How far to push `moving` so that its edges or middle meet those of its
/// neighbours or of the container (width, height), and the lines to show.
pub fn snap(moving: Rect, neighbours: &[Rect], room: (i32, i32), edges: Edges) -> (i32, i32, Vec<Guide>) {
    let mut guides = Vec::new();
    let turn = |r: &Rect| Rect { x: r.y, y: r.x, w: r.h, h: r.w };
    let dx = snap_axis(moving, neighbours.to_vec(), room, (edges.left, edges.right), true, &mut guides);
    let turned = neighbours.iter().map(turn).collect();
    let dy = snap_axis(turn(&moving), turned, (room.1, room.0), (edges.top, edges.bottom), false, &mut guides);
    // The lines were measured before the other direction moved.
    (dx, dy, guides)
}

fn snap_axis(
    moving: Rect,
    neighbours: Vec<Rect>,
    room: (i32, i32),
    (near, far): (bool, bool),
    upright: bool,
    guides: &mut Vec<Guide>,
) -> i32 {
    let middle = |r: &Rect| r.x + r.w / 2;
    // (own position, line, neighbour that gave the line)
    let mut meets: Vec<(i32, i32, Option<Rect>)> = Vec::new();
    let whole = near && far;
    if near {
        meets.push((moving.x, EDGE, None));
    }
    if far {
        meets.push((moving.right(), room.0 - EDGE, None));
    }
    if whole {
        meets.push((middle(&moving), room.0 / 2, None));
    }
    for other in &neighbours {
        let beside = moving.y < other.bottom() && other.y < moving.bottom();
        if near {
            meets.push((moving.x, other.x, Some(*other)));
            meets.push((moving.x, other.right(), Some(*other)));
            if beside {
                meets.push((moving.x, other.right() + GAP, Some(*other)));
            }
        }
        if far {
            meets.push((moving.right(), other.right(), Some(*other)));
            meets.push((moving.right(), other.x, Some(*other)));
            if beside {
                meets.push((moving.right(), other.x - GAP, Some(*other)));
            }
        }
        if whole {
            meets.push((middle(&moving), middle(other), Some(*other)));
        }
    }
    let best = meets.iter().map(|(own, line, _)| line - own).min_by_key(|d| d.abs());
    let Some(push) = best.filter(|d| d.abs() <= NEAR) else {
        // Nothing near: the grid keeps the numbers tidy.
        let own = if near { moving.x } else { moving.right() };
        return if near || far { (own + GRID / 2).div_euclid(GRID) * GRID - own } else { 0 };
    };
    for (own, line, other) in meets {
        if line - own != push || guides.iter().any(|g| g.upright == upright && g.at == line && other.is_none()) {
            continue;
        }
        let (from, to) = match other {
            Some(other) => (moving.y.min(other.y), moving.bottom().max(other.bottom())),
            None => (0, room.1),
        };
        match guides.iter_mut().find(|g| g.upright == upright && g.at == line) {
            Some(guide) => {
                guide.from = guide.from.min(from);
                guide.to = guide.to.max(to);
            }
            None => guides.push(Guide { upright, at: line, from, to }),
        }
    }
    push
}

#[cfg(test)]
mod tests {
    use super::*;

    fn form() -> DesignerDocument {
        let mut doc = DesignerDocument::default_form("Main");
        doc.controls.clear();
        doc
    }

    fn rect(x: i32, y: i32, w: i32, h: i32) -> Rect {
        Rect { x, y, w, h }
    }

    #[test]
    fn new_controls_hide_none() {
        let r = |x, y, w, h| Rect { x, y, w, h };
        assert_eq!(free_place((200, 200), &[], (80, 30)), (16, 16));
        assert_eq!(free_place((200, 200), &[r(16, 16, 80, 30)], (80, 30)), (16, 62));
        // Nothing free below: the gap on the right.
        assert_eq!(free_place((200, 100), &[r(16, 16, 80, 80)], (80, 30)), (104, 16));
        // Nothing free at all.
        let full = r(0, 0, 200, 100);
        assert_eq!(free_place((200, 100), &[full], (80, 30)), (16, 16));
        assert_eq!(free_place((200, 100), &[full, r(16, 16, 80, 30)], (80, 30)), (24, 24));
    }

    #[test]
    fn sides_are_read_and_written() {
        assert_eq!(parse_sides("Left, top,Right"), LEFT | TOP | RIGHT);
        assert_eq!(sides_text(LEFT | BOTTOM), "Left, Bottom");
        assert_eq!(parse_sides(&sides_text(0)), 0);
    }

    #[test]
    fn a_growing_form_takes_held_controls_along() {
        let mut doc = form();
        let field = doc.add_control("TextField", 16, 16, None, None).unwrap();
        let button = doc.add_control("Button", 520, 380, None, None).unwrap();
        let group = doc.add_control("GroupBox", 16, 60, None, None).unwrap();
        let list = doc.add_control("ListBox", 10, 30, Some(&group), None).unwrap();
        doc.update_control_property(&field, "Anchor", "Left, Top, Right").unwrap();
        doc.update_control_property(&button, "Anchor", "Right, Bottom").unwrap();
        for name in [&group, &list] {
            doc.update_control_property(name, "Anchor", "Left, Top, Right, Bottom").unwrap();
        }
        let before = doc.to_designer_metadata();
        doc.resize_form(740, 470);
        assert_eq!(doc.control(&field).unwrap().rect(), rect(16, 16, 280, 30));
        assert_eq!(doc.control(&button).unwrap().rect(), rect(620, 430, 104, 30));
        assert_eq!(doc.control(&group).unwrap().rect(), rect(16, 60, 340, 190));
        assert_eq!(doc.control(&list).unwrap().rect(), rect(10, 30, 280, 80));
        doc.resize_form(640, 420);
        assert_eq!(doc.to_designer_metadata(), before);
    }

    #[test]
    fn docked_controls_share_the_form() {
        let mut doc = form();
        let bar = doc.add_control("Toolbar", 0, 0, None, None).unwrap();
        let body = doc.add_control("Panel", 0, 0, None, None).unwrap();
        doc.update_control_property(&bar, "Dock", "Top").unwrap();
        doc.update_control_property(&body, "Dock", "Fill").unwrap();
        assert_eq!(doc.control(&bar).unwrap().rect(), rect(0, 0, 640, 36));
        assert_eq!(doc.control(&body).unwrap().rect(), rect(0, 36, 640, 384));
        assert!(!doc.is_free(&bar));
    }

    #[test]
    fn containers_take_their_content_along() {
        let mut doc = form();
        let panel = doc.add_control("Panel", 40, 40, None, None).unwrap();
        let button = doc.add_control("Button", 8, 8, Some(&panel), None).unwrap();
        let copies = doc.copies(&[panel.clone()]);
        let pasted = doc.paste(&copies, 16);
        assert_eq!(pasted.len(), 1);
        assert_eq!(doc.children(Some(&pasted[0])).len(), 1);
        doc.remove_controls(&[panel.clone()]);
        assert!(doc.control(&button).is_none());
        assert_eq!(doc.controls.len(), 2);
        let inner = doc.children(Some(&pasted[0])).remove(0);
        doc.move_into(&inner, None, None, (300, 200));
        assert_eq!(doc.children(None).len(), 2);
        // A container cannot go into its own content.
        doc.move_into(&inner, Some(&pasted[0]), None, (4, 4));
        doc.move_into(&pasted[0], Some(&inner), None, (0, 0));
        assert_eq!(doc.children(Some(&pasted[0])), [inner]);
    }

    #[test]
    fn any_text_survives_saving() {
        let mut doc = form();
        let label = doc.add_control("Label", 24, 24, None, None).unwrap();
        doc.title = String::from("He said \"x=5\" \\ width=1");
        doc.update_control_property(&label, "Text", "x=9 y=\"3\"\nname=other").unwrap();
        let back = DesignerDocument::parse(&doc.to_designer_metadata());
        assert_eq!(back.title, doc.title);
        assert_eq!(back.control(&label).unwrap().text, doc.control(&label).unwrap().text);
        assert_eq!(back.control(&label).unwrap().x, 24);
        assert_eq!(back.to_designer_metadata(), doc.to_designer_metadata());
    }

    #[test]
    fn a_new_name_keeps_functions_and_content() {
        let mut doc = form();
        let panel = doc.add_control("Panel", 40, 40, None, None).unwrap();
        let button = doc.add_control("Button", 8, 8, Some(&panel), None).unwrap();
        let handler = doc.control(&button).unwrap().bound_event("OnClick");
        doc.update_control_property(&panel, "Name", "side").unwrap();
        doc.update_control_property(&button, "Name", "save").unwrap();
        assert_eq!(doc.children(Some("side")), ["save"]);
        assert_eq!(doc.control("save").unwrap().bound_event("OnClick"), handler);
        assert!(doc.update_control_property("save", "Name", "Side").is_err());
        assert!(doc.update_control_property("save", "Name", "9 lives").is_err());
        assert!([doc.designer_rs(), doc.codebehind_rs()].iter().any(|code| code.contains(&handler)), "{handler}: {}{}", doc.designer_rs(), doc.codebehind_rs());
    }

    #[test]
    fn made_javascript_switches_pages() {
        let mut doc = form();
        let tabs = doc.add_control("TabBar", 16, 16, None, None).unwrap();
        let first = doc.add_control("Button", 8, 8, Some(&tabs), Some(0)).unwrap();
        let second = doc.add_control("Button", 8, 8, Some(&tabs), Some(1)).unwrap();
        let js = doc.designer_js();
        assert_ne!(first, second);
        assert!(js.contains(&alloc::format!("{tabs}.onActiveChanged(() => {{ {tabs}_show();")), "{js}");
        assert!(!js.contains(&alloc::format!("root.add({second});")), "{js}");
    }

    #[test]
    fn made_code_holds_the_sides() {
        let mut doc = form();
        let button = doc.add_control("Button", 520, 380, None, None).unwrap();
        assert!(!doc.designer_rs().contains("set_anchor"));
        doc.update_control_property(&button, "Anchor", "Right, Bottom").unwrap();
        assert!(doc.designer_rs().contains(".set_anchor(ui::ANCHOR_RIGHT | ui::ANCHOR_BOTTOM);"));
        assert!(doc.designer_js().contains(".setAnchor(ui.ANCHOR_RIGHT | ui.ANCHOR_BOTTOM);"));
    }

    #[test]
    fn lining_up_uses_the_last_selected_one() {
        let mut all = [rect(10, 0, 40, 20), rect(90, 30, 20, 20), rect(30, 60, 60, 30)];
        align(&mut all, Align::Right);
        assert_eq!(all.map(|r| r.right()), [90, 90, 90]);
        align(&mut all, Align::SpreadDown);
        assert_eq!(all.map(|r| r.y), [0, 30, 60]);
        let mut row = [rect(0, 0, 10, 10), rect(12, 0, 10, 10), rect(90, 0, 10, 10)];
        align(&mut row, Align::SpreadAcross);
        assert_eq!(row.map(|r| r.x), [0, 45, 90]);
    }

    #[test]
    fn dragging_meets_neighbours_edges_and_grid() {
        let other = rect(100, 40, 80, 30);
        // Three pixels off the neighbour's left edge.
        let (dx, _, guides) = snap(rect(103, 203, 60, 30), &[other], (640, 420), Edges::ALL);
        assert_eq!(dx, -3);
        assert!(guides.contains(&Guide { upright: true, at: 100, from: 40, to: 233 }));
        // The usual gap beside it, and the same top.
        let (dx, dy, _) = snap(rect(190, 42, 60, 30), &[other], (640, 420), Edges::ALL);
        assert_eq!((dx, dy), (-2, -2));
        // The margin of the form; far from everything the grid.
        let (dx, dy, _) = snap(rect(14, 301, 61, 33), &[other], (640, 420), Edges::ALL);
        assert_eq!((dx, dy), (2, 3));
        // Only the dragged edge moves.
        let right = Edges { left: false, right: true, top: false, bottom: false };
        let (dx, dy, _) = snap(rect(20, 203, 157, 30), &[other], (640, 420), right);
        assert_eq!((dx, dy), (3, 0));
    }
}
