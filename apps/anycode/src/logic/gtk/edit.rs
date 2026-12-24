//! Putting widgets into a window, moving and copying them.
use alloc::string::String;
use alloc::vec::Vec;
use alloc::{format, vec};

use super::catalog::{self, Class};
use super::document::{holds_one, holds_widgets, Document, Path};
use super::layout;
use super::xml::{Element, Node};
use crate::logic::designer_arrange::Rect;

/// Where something lands.
#[derive(Clone, PartialEq, Debug)]
pub struct Spot {
    pub parent: Path,
    /// Number of the child it goes in front of.
    pub index: usize,
    /// Column and row if the parent is a grid.
    pub cell: Option<(i32, i32)>,
    /// What the designer marks; a thin one is a line.
    pub mark: Rect,
}

type Places = [(Path, Rect)];

fn rect(places: &Places, path: &[usize]) -> Option<Rect> {
    places.iter().find(|(p, _)| p == path).map(|(_, r)| *r)
}

fn is_grid(doc: &Document, path: &[usize]) -> bool {
    doc.class(path) == "GtkGrid"
}

fn room_in(doc: &Document, path: &[usize], moving: Option<&[usize]>) -> bool {
    let class = doc.class(path);
    let taken = || doc.children(path).iter().any(|child| Some(child.as_slice()) != moving);
    holds_widgets(&class) && !(holds_one(&class) && taken())
}

/// The first free cell in this column from this row on.
fn free_cell(doc: &Document, grid: &[usize], (column, row): (i32, i32), moving: Option<&[usize]>) -> (i32, i32) {
    let children = doc.children(grid).into_iter().filter(|child| Some(child.as_slice()) != moving);
    let taken: Vec<_> = children.map(|child| layout::cell(doc, &child)).collect();
    let free = |row: &i32| {
        !taken.iter().any(|(c, r, w, h)| (*c..c + w).contains(&column) && (*r..r + h).contains(row))
    };
    (column, (row..).find(free).unwrap_or(row))
}

fn cell_rect(doc: &Document, places: &Places, grid: &[usize], (column, row): (i32, i32)) -> Rect {
    let whole = rect(places, grid).unwrap_or(Rect { x: 0, y: 0, w: layout::EMPTY, h: layout::EMPTY });
    let children = doc.children(grid);
    if children.is_empty() {
        return whole;
    }
    let (mut x, mut y) = ((whole.right() - 2, whole.right() + 2), (whole.bottom() - 2, whole.bottom() + 2));
    for child in &children {
        let Some(r) = rect(places, child) else { continue };
        let (c, l, w, h) = layout::cell(doc, child);
        if c == column && w == 1 {
            x = (r.x, r.right());
        }
        if l == row && h == 1 {
            y = (r.y, r.bottom());
        }
    }
    Rect { x: x.0, y: y.0, w: x.1 - x.0, h: y.1 - y.0 }
}

fn mark(doc: &Document, places: &Places, parent: &[usize], index: usize) -> Rect {
    let whole = rect(places, parent).unwrap_or(Rect { x: 0, y: 0, w: 1, h: 1 });
    let shown: Vec<(usize, Rect)> =
        doc.children(parent).iter().enumerate().filter_map(|(i, child)| Some((i, rect(places, child)?))).collect();
    if holds_one(&doc.class(parent)) || shown.is_empty() {
        return whole;
    }
    let across = doc.class(parent) == "GtkHeaderBar" || doc.class(parent) == "GtkBox" && !layout::is_vertical(doc, parent);
    let before = shown.iter().rev().find(|(i, _)| *i < index).map(|(_, r)| *r);
    let after = shown.iter().find(|(i, _)| *i >= index).map(|(_, r)| *r);
    let at = |end: fn(&Rect) -> i32, start: fn(&Rect) -> i32| match (before, after) {
        (Some(a), Some(b)) => (end(&a) + start(&b)) / 2,
        (Some(a), None) => end(&a) + 2,
        (None, Some(b)) => start(&b) - 2,
        (None, None) => 0,
    };
    if across {
        Rect { x: at(|r| r.right(), |r| r.x) - 1, w: 2, ..whole }
    } else {
        Rect { y: at(|r| r.bottom(), |r| r.y) - 1, h: 2, ..whole }
    }
}

/// Where a widget goes that is dropped at this point of the window.
pub fn spot(doc: &Document, places: &Places, x: i32, y: i32, moving: Option<&[usize]>) -> Option<Spot> {
    let top = &places.first()?.0;
    let (x, y, (parent, index)) = match layout::target(doc, places, x, y, moving) {
        Some(found) => (x, y, found),
        None => {
            // Beside the content means its nearest edge.
            let content = doc.children(top).into_iter().find(|child| room_in(doc, child, moving))?;
            let r = rect(places, &content)?;
            let (x, y) = (x.clamp(r.x, r.right() - 1), y.clamp(r.y, r.bottom() - 1));
            (x, y, layout::target(doc, places, x, y, moving)?)
        }
    };
    if is_grid(doc, &parent) {
        let cell = free_cell(doc, &parent, layout::cell_at(doc, places, &parent, x, y), moving);
        let mark = cell_rect(doc, places, &parent, cell);
        return Some(Spot { index: doc.children(&parent).len(), parent, cell: Some(cell), mark });
    }
    let mark = mark(doc, places, &parent, index);
    Some(Spot { parent, index, cell: None, mark })
}

/// Without a point: into the selected container, else behind the selected
/// widget, else into the first container with room.
pub fn spot_beside(doc: &Document, selected: &[usize]) -> Option<Spot> {
    let around = (1..=selected.len()).rev().map(|n| selected[..n].to_vec());
    let parent = around.chain(doc.walk(selected.get(..1)?)).find(|path| room_in(doc, path, None))?;
    let beside = selected.get(parent.len()).filter(|_| selected.starts_with(&parent));
    let index = beside.map_or(doc.children(&parent).len(), |i| i + 1);
    let cell = is_grid(doc, &parent).then(|| {
        let start = match beside {
            Some(i) => {
                let (column, row, _, height) = layout::cell(doc, &[&parent[..], &[*i]].concat());
                (column, row + height)
            }
            None => (0, 0),
        };
        free_cell(doc, &parent, start, None)
    });
    Some(Spot { parent, index, cell, mark: Rect { x: 0, y: 0, w: 0, h: 0 } })
}

fn settle(doc: &mut Document, path: &[usize], cell: Option<(i32, i32)>) {
    match cell {
        Some((column, row)) => {
            doc.set_layout(path, "column", column);
            doc.set_layout(path, "row", row);
        }
        // Only grids know columns and rows.
        None => doc.clear_layout(path),
    }
}

pub fn add_new(doc: &mut Document, spot: &Spot, class: &Class) -> Option<Path> {
    let id = doc.free_id(class.name);
    let path = doc.add(&spot.parent, spot.index, Element::new("object").with("class", class.name).with("id", &id))?;
    class.start.iter().for_each(|(name, value)| doc.set_property(&path, name, Some(value)));
    settle(doc, &path, spot.cell);
    Some(path)
}

/// Puts a copy in. Names that are in use get a new number.
pub fn add_copy(doc: &mut Document, spot: &Spot, widget: &Element) -> Option<Path> {
    let mut widget = widget.clone();
    let mut names = Vec::new();
    new_names(doc, &widget, &mut names);
    rename(&mut widget, &names);
    let path = doc.add(&spot.parent, spot.index, widget)?;
    settle(doc, &path, spot.cell);
    Some(path)
}

pub fn move_to(doc: &mut Document, from: &[usize], spot: &Spot) -> Option<Path> {
    let same = from.split_last().is_some_and(|(_, parent)| parent == spot.parent);
    let path = if same && spot.cell.is_some() { from.to_vec() } else { doc.move_to(from, &spot.parent, spot.index)? };
    settle(doc, &path, spot.cell);
    Some(path)
}

/// One place on with an arrow key: another cell, or past a neighbour.
pub fn nudge(doc: &mut Document, path: &[usize], dx: i32, dy: i32) -> Option<Path> {
    let (own, parent) = path.split_last().filter(|(_, parent)| !parent.is_empty())?;
    if is_grid(doc, parent) {
        let (column, row, _, _) = layout::cell(doc, path);
        let (column, row) = (column + dx, row + dy);
        if column < 0 || row < 0 {
            return None;
        }
        settle(doc, path, Some((column, row)));
        return Some(path.to_vec());
    }
    let across = matches!(doc.class(parent).as_str(), "GtkBox" | "GtkHeaderBar") && !layout::is_vertical(doc, parent);
    let step = if across { dx } else { dy };
    if step == 0 || step < 0 && *own == 0 || step > 0 && *own + 1 >= doc.children(parent).len() {
        return None;
    }
    doc.move_to(path, parent, if step > 0 { own + 2 } else { own - 1 })
}

fn new_names(doc: &Document, e: &Element, names: &mut Vec<(String, String)>) {
    if let Some(old) = e.attribute("id") {
        let stem = old.trim_end_matches(|c: char| c.is_ascii_digit());
        let stem = if stem.is_empty() { "widget" } else { stem };
        let used = |id: &String| doc.has_id(id) || names.iter().any(|(_, new)| new == id);
        let new = if used(&old) { (1..).map(|n| format!("{stem}{n}")).find(|id| !used(id)) } else { None };
        let new = new.unwrap_or_else(|| old.clone());
        names.push((old, new));
    }
    e.elements().for_each(|e| new_names(doc, e, names));
}

fn rename(e: &mut Element, names: &[(String, String)]) {
    /// Properties which name another object of the file.
    const LINKS: [&str; 6] = ["group", "mnemonic-widget", "adjustment", "model", "buffer", "popover"];
    let new = |old: &str| names.iter().find(|(name, _)| name == old).map(|(_, new)| new.clone());
    if let Some(id) = e.attribute("id").and_then(|id| new(&id)) {
        e.set_attribute("id", &id);
    }
    let link = e.name == "property" && e.elements().next().is_none();
    if link && e.attribute("name").is_some_and(|name| LINKS.contains(&name.replace('_', "-").as_str())) {
        if let Some(id) = new(e.text().trim()) {
            e.set_text(&id);
        }
    }
    e.children.iter_mut().filter_map(Node::element_mut).for_each(|e| rename(e, names));
}

/// The signals the events page shows: those of the class, then others the
/// file connects. Each with its function.
pub fn signals(doc: &Document, path: &[usize]) -> Vec<(String, String)> {
    let bound = doc.signals(path);
    let known = catalog::find(&doc.class(path)).map_or(&[][..], |class| class.signals);
    let handler = |name: &str| bound.iter().find(|(n, _)| n == name).map(|(_, h)| h.clone()).unwrap_or_default();
    let mut all: Vec<_> = known.iter().map(|name| (String::from(*name), handler(name))).collect();
    all.extend(bound.iter().filter(|(name, _)| !known.contains(&name.as_str())).cloned());
    all
}

/// The window's own class if the program has one.
pub fn window_class(doc: &Document, top: &[usize]) -> Option<String> {
    doc.widget(top).filter(|e| e.name == "template")?.attribute("class")
}

pub fn first_window(doc: &Document) -> Path {
    let tops = doc.tops();
    let window = tops.iter().find(|top| layout::is_window(&doc.class(top)));
    window.or(tops.first()).cloned().unwrap_or(vec![0])
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = r#"<interface>
  <object class="GtkWindow" id="w">
    <property name="child">
      <object class="GtkBox" id="box1">
        <property name="orientation">vertical</property>
        <property name="margin-top">20</property>
        <child>
          <object class="GtkButton" id="ok1">
            <property name="label">OK</property>
          </object>
        </child>
        <child>
          <object class="GtkGrid" id="grid1"/>
        </child>
      </object>
    </property>
  </object>
</interface>
"#;

    fn read() -> Document {
        Document::read(FILE).unwrap()
    }

    #[test]
    fn drops_beside_the_content_go_into_it() {
        let doc = read();
        let places = layout::place(&doc, &[0]);
        let spot = spot(&doc, &places, 3, 3, None).unwrap();
        assert_eq!((spot.parent, spot.index, spot.cell), (vec![0, 0], 0, None));
        assert_eq!(spot.mark.h, 2);
    }

    #[test]
    fn grids_fill_their_cells() {
        let mut doc = read();
        let label = catalog::find("GtkLabel").unwrap();
        for row in 0..2 {
            let spot = spot_beside(&doc, &[0, 0, 1]).unwrap();
            assert_eq!(spot.cell, Some((0, row)));
            add_new(&mut doc, &spot, label).unwrap();
        }
        let places = layout::place(&doc, &[0]);
        let first = rect(&places, &[0, 0, 1, 0]).unwrap();
        // Onto a taken cell: the next free one below.
        let below = spot(&doc, &places, first.x + 1, first.y + 1, None).unwrap();
        assert_eq!(below.cell, Some((0, 2)));
        assert_eq!(nudge(&mut doc, &[0, 0, 1, 0], 1, 0), Some(vec![0, 0, 1, 0]));
        assert_eq!(layout::cell(&doc, &[0, 0, 1, 0]).0, 1);
        assert!(nudge(&mut doc, &[0, 0, 1, 1], -1, 0).is_none());
        // Out of the grid nothing remains of the cell.
        let out = Spot { parent: vec![0, 0], index: 0, cell: None, mark: first };
        let path = move_to(&mut doc, &[0, 0, 1, 0], &out).unwrap();
        assert_eq!(doc.layout(&path, "column"), None);
        assert!(doc.write().matches("<layout>").count() == 1);
    }

    #[test]
    fn copies_get_names_of_their_own() {
        let mut doc = read();
        let widget = doc.widget(&[0, 0, 0]).unwrap().clone();
        let spot = spot_beside(&doc, &[0, 0, 0]).unwrap();
        let path = add_copy(&mut doc, &spot, &widget).unwrap();
        assert_eq!((path.clone(), doc.id(&path).as_deref()), (vec![0, 0, 1], Some("ok2")));
        // What was cut keeps its name.
        let cut = doc.remove(&path).unwrap();
        let path = add_copy(&mut doc, &spot, &cut).unwrap();
        assert_eq!(doc.id(&path).as_deref(), Some("ok2"));
        doc.remove(&path);
        assert_eq!(doc.write(), FILE);
    }

    #[test]
    fn arrows_pass_neighbours() {
        let mut doc = read();
        assert_eq!(nudge(&mut doc, &[0, 0, 0], 0, 1), Some(vec![0, 0, 1]));
        assert_eq!(doc.id(&[0, 0, 1]).as_deref(), Some("ok1"));
        assert!(nudge(&mut doc, &[0, 0, 1], 0, 1).is_none());
        assert_eq!(nudge(&mut doc, &[0, 0, 1], 0, -1), Some(vec![0, 0, 0]));
        assert_eq!(doc.write(), FILE);
    }

    #[test]
    fn values_inside_other_objects() {
        let mut doc = read();
        let spot = spot_beside(&doc, &[0, 0, 0]).unwrap();
        let path = add_new(&mut doc, &spot, catalog::find("GtkSpinButton").unwrap()).unwrap();
        assert_eq!(doc.property(&path, "adjustment/upper").as_deref(), Some("100"));
        doc.set_property(&path, "adjustment/upper", Some("7"));
        assert_eq!(doc.write().matches("GtkAdjustment").count(), 1);
        assert!(doc.children(&path).is_empty());
        let path = add_new(&mut doc, &spot, catalog::find("GtkDropDown").unwrap()).unwrap();
        doc.set_property(&path, "items", Some("Red|Blue & green"));
        assert_eq!(doc.property(&path, "items").as_deref(), Some("Red|Blue & green"));
        assert!(doc.write().contains("<item>Blue &amp; green</item>"));
        assert_eq!(Document::read(&doc.write()).unwrap().write(), doc.write());
    }

    #[test]
    fn known_and_other_signals() {
        let mut doc = read();
        doc.set_signal(&[0, 0, 0], "destroy", "gone", false);
        let all = signals(&doc, &[0, 0, 0]);
        assert_eq!(all, [("clicked".into(), String::new()), ("destroy".into(), "gone".into())]);
    }

    #[test]
    fn title_bars_stay_above_the_content() {
        let file = r#"<interface><object class="GtkWindow"><property name="titlebar"><object class="GtkHeaderBar">
<child><object class="GtkButton"/></child><child type="end"><object class="GtkButton"/></child></object></property>
<property name="child"><object class="GtkBox"/></property></object></interface>"#;
        let doc = Document::read(file).unwrap();
        let places = layout::place(&doc, &[0]);
        let bar = rect(&places, &[0, 0]).unwrap();
        assert_eq!((bar.y, bar.h), (0, 46));
        assert_eq!(rect(&places, &[0, 1]).unwrap().y, 46);
        assert!(rect(&places, &[0, 0, 0]).unwrap().x < rect(&places, &[0, 0, 1]).unwrap().x);
    }

    #[test]
    fn parts_without_a_window() {
        let file = r#"<interface><object class="GtkBox"><property name="orientation">vertical</property>
<child><object class="GtkEntry"/></child><child><object class="GtkEntry"/></child></object></interface>"#;
        let doc = Document::read(file).unwrap();
        let places = layout::place(&doc, &[0]);
        assert_eq!(places.len(), 3);
        assert_eq!((places[1].1.y, places[2].1.y), (0, 34));
    }
}
