//! The widgets of an interface file. Everything the designer does not know
//! stays in the file as it is.
use alloc::string::String;
use alloc::vec::Vec;
use alloc::{format, vec};

use super::xml::{self, Element, Node};

/// Where a widget is: the numbers of the children on the way to it, starting
/// with the window's number in the file.
pub type Path = Vec<usize>;

#[derive(Clone, PartialEq, Debug)]
pub struct Document {
    nodes: Vec<Node>,
    /// What the file puts in front of each inner line.
    unit: String,
}

/// How far the tag of an element is indented.
#[derive(Clone, Copy)]
struct Indent<'a> {
    unit: &'a str,
    level: usize,
}

impl<'a> Indent<'a> {
    /// Each step to a widget adds `<child>` and `<object>`.
    fn of_widget(unit: &'a str, path: &[usize]) -> Self {
        Self { unit, level: path.len() * 2 - 1 }
    }

    fn inner(self) -> Self {
        Self { level: self.level + 1, ..self }
    }

    fn line(self) -> String {
        format!("\n{}", self.unit.repeat(self.level))
    }
}

/// An `<object>` or `<template>` which stands for a widget.
fn is_object(e: &Element) -> bool {
    matches!(e.name.as_str(), "object" | "template")
}

/// GTK 4 names a widget inside another in `<child>` or in a property.
fn held(node: &Node) -> Option<usize> {
    let e = node.element().filter(|e| matches!(e.name.as_str(), "child" | "property"))?;
    let index = e.children.iter().position(|n| n.element().is_some_and(is_object))?;
    // Adjustments, models and the like are no widgets.
    let class = class_of(e.children[index].element()?);
    let widget = e.name == "child" || matches!(e.attribute("name").as_deref(), Some("child" | "titlebar" | "start-child" | "end-child" | "label-widget"));
    (widget && !class.ends_with("Controller") && !class.starts_with("GtkGesture")).then_some(index)
}

fn class_of(e: &Element) -> String {
    e.attribute(if e.name == "template" { "parent" } else { "class" }).unwrap_or_default()
}

fn interface(nodes: &[Node]) -> Option<&Element> {
    nodes.iter().find_map(Node::element).filter(|e| e.name == "interface")
}

impl Document {
    /// None for files that are no interface of GTK 4. Those stay text.
    pub fn read(text: &str) -> Option<Self> {
        let nodes = xml::read(text)?;
        let root = interface(&nodes)?;
        let old = |e: &Element| {
            e.name == "requires"
                && e.attribute("lib").is_some_and(|lib| lib == "gtk+" || lib == "gtk")
                && !e.attribute("version").is_some_and(|v| v.starts_with('4'))
        };
        if root.elements().any(old) {
            return None;
        }
        let unit = match root.children.first() {
            Some(Node::Text(text)) if text.trim().is_empty() => text.rsplit('\n').next().unwrap_or(""),
            _ => "",
        };
        let unit = String::from(if unit.is_empty() { "  " } else { unit });
        Some(Self { nodes, unit })
    }

    pub fn write(&self) -> String {
        xml::write(&self.nodes)
    }

    fn root(&self) -> &Element {
        interface(&self.nodes).expect("checked by read")
    }

    fn root_mut(&mut self) -> &mut Element {
        self.nodes.iter_mut().find_map(Node::element_mut).expect("checked by read")
    }

    /// The windows and other widgets which stand for themselves.
    pub fn tops(&self) -> Vec<Path> {
        (0..self.root().elements().filter(|e| is_object(e)).count()).map(|i| vec![i]).collect()
    }

    pub fn widget(&self, path: &[usize]) -> Option<&Element> {
        let (first, rest) = path.split_first()?;
        let top = self.root().elements().filter(|e| is_object(e)).nth(*first)?;
        rest.iter().try_fold(top, |e, index| {
            let holder = e.children.iter().filter(|n| held(n).is_some()).nth(*index)?;
            holder.element()?.children[held(holder)?].element()
        })
    }

    fn widget_mut(&mut self, path: &[usize]) -> Option<&mut Element> {
        let (first, rest) = path.split_first()?;
        let top = self.root_mut().children.iter_mut().filter_map(Node::element_mut).filter(|e| is_object(e)).nth(*first)?;
        rest.iter().try_fold(top, |e, index| {
            let holder = e.children.iter_mut().filter(|n| held(n).is_some()).nth(*index)?;
            let inner = held(holder)?;
            holder.element_mut()?.children[inner].element_mut()
        })
    }

    pub fn children(&self, path: &[usize]) -> Vec<Path> {
        let count = self.widget(path).map_or(0, |e| e.children.iter().filter(|n| held(n).is_some()).count());
        (0..count).map(|i| [path, &[i]].concat()).collect()
    }

    /// The widget and all inside, outer ones first.
    pub fn walk(&self, path: &[usize]) -> Vec<Path> {
        let mut all = vec![path.to_vec()];
        for child in self.children(path) {
            all.extend(self.walk(&child));
        }
        all
    }

    pub fn class(&self, path: &[usize]) -> String {
        self.widget(path).map(class_of).unwrap_or_default()
    }

    pub fn id(&self, path: &[usize]) -> Option<String> {
        let e = self.widget(path)?;
        e.attribute(if e.name == "template" { "class" } else { "id" })
    }

    pub fn find(&self, id: &str) -> Option<Path> {
        let mut all = self.tops().into_iter().flat_map(|top| self.walk(&top));
        all.find(|path| self.id(path).as_deref() == Some(id))
    }

    /// The program finds widgets by this name, so each may stand only once.
    pub fn set_id(&mut self, path: &[usize], id: &str) -> Result<(), &'static str> {
        let known = id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
        if !known || id.starts_with(|c: char| c.is_ascii_digit()) {
            return Err("Names consist of letters, digits and underscores.");
        }
        if !id.is_empty() && self.has_id(id) && self.id(path).as_deref() != Some(id) {
            return Err("This name is already in use.");
        }
        let e = self.widget_mut(path).ok_or("The widget no longer exists.")?;
        match (e.name.as_str(), id) {
            ("template", _) => return Err("The class name belongs to the source code."),
            (_, "") => e.remove_attribute("id"),
            _ => e.set_attribute("id", id),
        }
        Ok(())
    }

    /// Also names of objects that are no widgets.
    pub(super) fn has_id(&self, id: &str) -> bool {
        fn inside(e: &Element, id: &str) -> bool {
            e.attribute("id").as_deref() == Some(id) || e.elements().any(|e| inside(e, id))
        }
        inside(self.root(), id)
    }

    pub fn free_id(&self, class: &str) -> String {
        let mut base = String::new();
        for c in class.strip_prefix("Gtk").unwrap_or(class).chars() {
            if c.is_ascii_uppercase() && !base.is_empty() {
                base.push('_');
            }
            base.push(c.to_ascii_lowercase());
        }
        (1..).map(|n| format!("{base}{n}")).find(|id| !self.has_id(id)).expect("endless")
    }

    /// `adjustment/upper` means a property of the object in a property;
    /// `items` are the entries of a drop-down, with `|` between them.
    pub fn property(&self, path: &[usize], name: &str) -> Option<String> {
        let e = self.widget(path)?;
        if name == "items" {
            let list = property(e, "model")?.elements().find(|e| is_object(e))?.elements().find(|e| e.name == "items")?;
            return Some(list.elements().map(Element::text).collect::<Vec<_>>().join("|"));
        }
        match name.split_once('/') {
            Some((holder, name)) => property(property(e, holder)?.elements().find(|e| is_object(e))?, name),
            None => property(e, name),
        }
        .map(Element::text)
    }

    pub fn flag(&self, path: &[usize], name: &str) -> Option<bool> {
        let value = self.property(path, name)?;
        Some(matches!(value.trim(), "1" | "true" | "True" | "TRUE" | "yes" | "Yes" | "YES" | "t" | "y"))
    }

    pub fn number(&self, path: &[usize], name: &str) -> Option<i32> {
        self.property(path, name)?.trim().parse().ok()
    }

    /// None takes the property out, GTK then uses its own value.
    pub fn set_property(&mut self, path: &[usize], name: &str, value: Option<&str>) {
        let unit = self.unit.clone();
        if let Some(e) = self.widget_mut(path) {
            let indent = Indent::of_widget(&unit, path);
            match name.split_once('/') {
                _ if name == "items" => set_entries(e, indent, value.unwrap_or("")),
                Some((holder, name)) => {
                    let object = inner_object(e, indent, holder, "GtkAdjustment");
                    set_property(object, indent.inner().inner(), name, value);
                }
                None => set_property(e, indent, name, value),
            }
        }
    }

    /// Place in a grid and the like: `<layout>` of the child.
    pub fn layout(&self, path: &[usize], name: &str) -> Option<i32> {
        let layout = self.widget(path)?.elements().find(|e| e.name == "layout")?;
        property(layout, name)?.text().trim().parse().ok()
    }

    pub fn set_layout(&mut self, path: &[usize], name: &str, value: i32) {
        let unit = self.unit.clone();
        let indent = Indent::of_widget(&unit, path);
        let Some(e) = self.widget_mut(path) else { return };
        if !e.elements().any(|e| e.name == "layout") {
            insert(e, indent, Element::new("layout"));
        }
        let layout = e.children.iter_mut().filter_map(Node::element_mut).find(|e| e.name == "layout");
        set_property(layout.expect("just added"), indent.inner(), name, Some(&format!("{value}")));
    }

    pub fn clear_layout(&mut self, path: &[usize]) {
        let Some(e) = self.widget_mut(path) else { return };
        if let Some(index) = e.children.iter().position(|n| n.element().is_some_and(|e| e.name == "layout")) {
            take(e, index);
        }
    }

    /// The special place a widget has in its parent, like `titlebar` or `end`.
    pub fn slot(&self, path: &[usize]) -> Option<String> {
        let (index, parent) = path.split_last()?;
        let holder = self.widget(parent)?.children.iter().filter(|n| held(n).is_some()).nth(*index)?.element()?;
        holder.attribute(if holder.name == "child" { "type" } else { "name" })
    }

    /// Signal and the name of its function.
    pub fn signals(&self, path: &[usize]) -> Vec<(String, String)> {
        let all = self.widget(path).into_iter().flat_map(Element::elements).filter(|e| e.name == "signal");
        all.filter_map(|e| Some((e.attribute("name")?, e.attribute("handler")?))).collect()
    }

    /// `window_first` is how programs in Rust get the values.
    pub fn set_signal(&mut self, path: &[usize], signal: &str, handler: &str, window_first: bool) {
        let unit = self.unit.clone();
        let Some(e) = self.widget_mut(path) else { return };
        let is_it = |e: &Element| e.name == "signal" && e.attribute("name").as_deref() == Some(signal);
        let index = e.children.iter().position(|n| n.element().is_some_and(is_it));
        match (index, handler) {
            (Some(index), "") => take(e, index).map_or((), drop),
            (None, "") => {}
            (Some(index), _) => e.children[index].element_mut().expect("found above").set_attribute("handler", handler),
            (None, _) => {
                let mut new = Element::new("signal").with("name", signal).with("handler", handler);
                if window_first {
                    new.set_attribute("swapped", "true");
                }
                insert(e, Indent::of_widget(&unit, path), new);
            }
        }
    }

    /// Puts a widget into a container, in front of the child with this number.
    pub fn add(&mut self, parent: &[usize], index: usize, mut widget: Element) -> Option<Path> {
        let mut holder = if holds_one(&self.class(parent)) {
            if !self.children(parent).is_empty() {
                return None;
            }
            Element::new("property").with("name", "child")
        } else {
            Element::new("child")
        };
        let unit = self.unit.clone();
        let indent = Indent::of_widget(&unit, parent);
        reindent(&mut widget, indent.inner().inner());
        insert(&mut holder, indent.inner(), widget);
        let e = self.widget_mut(parent)?;
        let places: Vec<usize> = (0..e.children.len()).filter(|i| held(&e.children[*i]).is_some()).collect();
        let index = index.min(places.len());
        match places.get(index) {
            // The white space in front of the old child now leads to the new one.
            Some(place) => {
                e.children.insert(*place, Node::Text(indent.inner().line()));
                e.children.insert(*place, Node::Element(holder));
            }
            None => insert(e, indent, holder),
        }
        Some([parent, &[index]].concat())
    }

    pub fn remove(&mut self, path: &[usize]) -> Option<Element> {
        let (index, parent) = path.split_last().filter(|(_, parent)| !parent.is_empty())?;
        let e = self.widget_mut(parent)?;
        let place = (0..e.children.len()).filter(|i| held(&e.children[*i]).is_some()).nth(*index)?;
        let mut holder = take(e, place)?;
        let inner = held(&Node::Element(holder.clone()))?;
        match holder.children.swap_remove(inner) {
            Node::Element(widget) => Some(widget),
            _ => None,
        }
    }

    /// Into another place. `index` counts before the widget is taken out.
    pub fn move_to(&mut self, from: &[usize], parent: &[usize], index: usize) -> Option<Path> {
        if parent.starts_with(from) {
            return None;
        }
        let before = self.clone();
        let (own, old_parent) = from.split_last()?;
        let widget = self.remove(from)?;
        let mut parent = parent.to_vec();
        let mut index = index;
        if parent == old_parent {
            index -= usize::from(index > *own);
        } else if parent.starts_with(old_parent) && parent[old_parent.len()] > *own {
            parent[old_parent.len()] -= 1;
        }
        let moved = self.add(&parent, index, widget);
        if moved.is_none() {
            *self = before;
        }
        moved
    }

    /// For GTK's own preview, which knows none of the program's functions
    /// and classes.
    pub fn for_preview(&self) -> String {
        fn plain(e: &mut Element) {
            e.children.retain(|n| !n.element().is_some_and(|e| e.name == "signal"));
            if e.name == "template" {
                let (class, parent) = (e.attribute("class"), e.attribute("parent"));
                e.name = "object".into();
                e.remove_attribute("parent");
                e.set_attribute("class", &parent.unwrap_or_default());
                e.set_attribute("id", &class.unwrap_or_default());
            }
            e.children.iter_mut().filter_map(Node::element_mut).for_each(plain);
        }
        let mut copy = self.clone();
        plain(copy.root_mut());
        copy.write()
    }
}

/// These take a single child.
pub fn holds_one(class: &str) -> bool {
    matches!(
        class,
        "GtkWindow" | "GtkApplicationWindow" | "GtkFrame" | "GtkScrolledWindow" | "GtkViewport" | "GtkExpander" | "GtkRevealer" | "GtkAspectFrame"
    )
}

pub fn holds_widgets(class: &str) -> bool {
    holds_one(class) || matches!(class, "GtkBox" | "GtkGrid" | "GtkCenterBox" | "GtkHeaderBar" | "GtkFlowBox" | "GtkListBox")
}

fn property<'a>(e: &'a Element, name: &str) -> Option<&'a Element> {
    // Underscores and hyphens mean the same.
    let same = |found: String| found.replace('_', "-") == name;
    e.elements().find(|e| e.name == "property" && e.attribute("name").is_some_and(same))
}

fn set_property(e: &mut Element, indent: Indent, name: &str, value: Option<&str>) {
    let same = |n: &Node| {
        n.element().is_some_and(|e| e.name == "property" && e.attribute("name").is_some_and(|n| n.replace('_', "-") == name))
    };
    match (e.children.iter().position(same), value) {
        (Some(index), Some(value)) => e.children[index].element_mut().expect("found above").set_text(value),
        (Some(index), None) => drop(take(e, index)),
        (None, Some(value)) => {
            let mut property = Element::new("property").with("name", name);
            property.set_text(value);
            insert(e, indent, property);
        }
        (None, None) => {}
    }
}

/// The object in a property like `adjustment`, made if there is none.
fn inner_object<'a>(e: &'a mut Element, indent: Indent, holder: &str, class: &str) -> &'a mut Element {
    let is_it = |e: &Element| {
        e.name == "property" && e.attribute("name").as_deref() == Some(holder) && e.elements().any(is_object)
    };
    if !e.elements().any(is_it) {
        // A name of another object was there at most.
        set_property(e, indent, holder, None);
        let mut property = Element::new("property").with("name", holder);
        insert(&mut property, indent.inner(), Element::new("object").with("class", class));
        insert(e, indent, property);
    }
    let holder = e.children.iter_mut().filter_map(Node::element_mut).find(|e| is_it(e)).expect("just added");
    holder.children.iter_mut().filter_map(Node::element_mut).find(|e| is_object(e)).expect("just added")
}

fn set_entries(e: &mut Element, indent: Indent, entries: &str) {
    set_property(e, indent, "model", None);
    if entries.is_empty() {
        return;
    }
    let list = inner_object(e, indent, "model", "GtkStringList");
    let indent = indent.inner().inner();
    let mut items = Element::new("items");
    for entry in entries.split('|') {
        let mut item = Element::new("item");
        item.set_text(entry.trim());
        insert(&mut items, indent.inner(), item);
    }
    insert(list, indent, items);
}

/// White space between elements that starts a new line.
fn is_break(n: &Node) -> bool {
    matches!(n, Node::Text(t) if t.trim().is_empty() && t.contains('\n'))
}

/// For a widget that comes from another depth.
fn reindent(e: &mut Element, indent: Indent) {
    let last = e.children.len().saturating_sub(1);
    for (i, node) in e.children.iter_mut().enumerate() {
        if is_break(node) {
            let Node::Text(text) = node else { continue };
            text.truncate(text.rfind('\n').unwrap_or(0));
            text.push_str(&if i == last { indent.line() } else { indent.inner().line() });
        } else if let Some(inner) = node.element_mut() {
            reindent(inner, indent.inner());
        }
    }
}

/// Adds an element on a line of its own: properties in front of signals,
/// layout and children, the rest at the end.
fn insert(e: &mut Element, indent: Indent, new: Element) {
    let rank = |name: &str| match name {
        "property" => 0,
        "signal" => 1,
        "layout" => 2,
        _ => 3,
    };
    // A property with a widget inside counts as a child.
    let rank_of = |n: &Node| n.element().map(|e| if held(n).is_some() { 3 } else { rank(&e.name) });
    let new = Node::Element(new);
    let wanted = rank_of(&new).unwrap_or(3);
    let place = e.children.iter().rposition(|n| rank_of(n).is_some_and(|r| r <= wanted)).map_or(0, |i| i + 1);
    let new_line = Node::Text(indent.inner().line());
    let last = e.children[place..].iter().all(|n| matches!(n, Node::Text(t) if t.trim().is_empty()));
    if last && !matches!(e.children.last(), Some(Node::Text(_))) {
        e.children.push(Node::Text(indent.line()));
    }
    e.children.splice(place..place, [new_line, new]);
}

/// Takes an element out together with the white space in front of it.
fn take(e: &mut Element, index: usize) -> Option<Element> {
    let Node::Element(taken) = e.children.remove(index) else { return None };
    if index > 0 && matches!(&e.children[index - 1], Node::Text(t) if t.trim().is_empty()) {
        e.children.remove(index - 1);
    }
    Some(taken)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<interface>
  <requires lib="gtk" version="4.0"/>
  <object class="GtkWindow" id="main_window">
    <property name="title">Hello</property>
    <property name="child">
      <object class="GtkBox">
        <property name="orientation">vertical</property>
        <!-- keep me -->
        <child>
          <object class="GtkLabel" id="label1">
            <property name="label" translatable="yes">Name</property>
          </object>
        </child>
        <child>
          <object class="GtkButton" id="ok">
            <signal name="clicked" handler="ok_clicked" swapped="no"/>
          </object>
        </child>
      </object>
    </property>
  </object>
</interface>
"#;

    fn doc() -> Document {
        Document::read(FILE).unwrap()
    }

    #[test]
    fn finds_widgets() {
        let doc = doc();
        assert_eq!(doc.write(), FILE);
        assert_eq!(doc.tops(), [[0]]);
        assert_eq!(doc.walk(&[0]), [vec![0], vec![0, 0], vec![0, 0, 0], vec![0, 0, 1]]);
        assert_eq!(doc.find("ok"), Some(vec![0, 0, 1]));
        assert_eq!(doc.class(&[0, 0]), "GtkBox");
        assert_eq!(doc.signals(&[0, 0, 1]), [("clicked".into(), "ok_clicked".into())]);
        assert!(Document::read(&FILE.replace("\"gtk\" version=\"4.0\"", "\"gtk+\" version=\"3.0\"")).is_none());
        assert!(Document::read("<svg/>").is_none());
    }

    #[test]
    fn changes_only_what_is_asked() {
        let mut doc = doc();
        doc.set_property(&[0, 0, 0], "label", Some("Your <name>"));
        assert_eq!(doc.write(), FILE.replace(">Name<", ">Your &lt;name&gt;<"));
        doc.set_property(&[0, 0, 0], "label", Some("Name"));
        doc.set_property(&[0, 0, 1], "label", Some("OK"));
        let with = FILE.replace("            <signal", "            <property name=\"label\">OK</property>\n            <signal");
        assert_eq!(doc.write(), with);
        doc.set_property(&[0, 0, 1], "label", None);
        assert_eq!(doc.write(), FILE);
        doc.set_signal(&[0, 0, 1], "clicked", "done", true);
        assert_eq!(doc.write(), FILE.replace("ok_clicked", "done"));
    }

    #[test]
    fn adds_moves_and_removes() {
        let mut doc = doc();
        let entry = Element::new("object").with("class", "GtkEntry").with("id", "entry1");
        assert_eq!(doc.add(&[0, 0], 1, entry.clone()), Some(vec![0, 0, 1]));
        let added = "        <child>\n          <object class=\"GtkEntry\" id=\"entry1\"/>\n        </child>\n";
        let button = FILE.rfind("        <child>").unwrap();
        assert_eq!(doc.write(), [&FILE[..button], added, &FILE[button..]].concat());
        // A window has one child only.
        assert_eq!(doc.add(&[0], 0, entry), None);
        assert_eq!(doc.move_to(&[0, 0, 1], &[0, 0], 3), Some(vec![0, 0, 2]));
        assert_eq!(doc.id(&[0, 0, 1]).as_deref(), Some("ok"));
        assert_eq!(doc.move_to(&[0, 0], &[0, 0, 1], 0), None);
        // Into a deeper box and back.
        let before = doc.write();
        doc.add(&[0, 0], 0, Element::new("object").with("class", "GtkBox")).unwrap();
        assert_eq!(doc.move_to(&[0, 0, 2], &[0, 0, 0], 0), Some(vec![0, 0, 0, 0]));
        assert!(doc.write().contains("\n                <signal"), "{}", doc.write());
        assert_eq!(doc.move_to(&[0, 0, 0, 0], &[0, 0], 2), Some(vec![0, 0, 2]));
        doc.remove(&[0, 0, 0]).unwrap();
        assert_eq!(doc.write(), before);
        doc.remove(&[0, 0, 2]).unwrap();
        assert_eq!(doc.write(), FILE);
        assert!(doc.remove(&[0]).is_none());
    }

    #[test]
    fn a_new_place_in_a_grid() {
        let mut doc = doc();
        doc.set_layout(&[0, 0, 1], "column", 2);
        doc.set_layout(&[0, 0, 1], "row", 1);
        let text = "swapped=\"no\"/>\n            <layout>\n              <property name=\"column\">2</property>\n              <property name=\"row\">1</property>\n            </layout>\n";
        assert_eq!(doc.write(), FILE.replace("swapped=\"no\"/>\n", text));
        assert_eq!(doc.layout(&[0, 0, 1], "column"), Some(2));
    }

    #[test]
    fn keeps_the_indentation_of_the_file() {
        let tabs = FILE.replace("  ", "\t");
        let mut doc = Document::read(&tabs).unwrap();
        doc.set_property(&[0, 0, 1], "label", Some("OK"));
        assert_eq!(doc.write(), tabs.replace("\t\t\t\t\t\t<signal", "\t\t\t\t\t\t<property name=\"label\">OK</property>\n\t\t\t\t\t\t<signal"));
    }

    #[test]
    fn names_stand_once() {
        let mut doc = doc();
        assert_eq!(doc.free_id("GtkLabel"), "label2");
        assert_eq!(doc.free_id("GtkCheckButton"), "check_button1");
        assert!(doc.set_id(&[0, 0, 0], "ok").is_err());
        assert!(doc.set_id(&[0, 0, 0], "2x").is_err());
        assert!(doc.set_id(&[0, 0, 0], "title").is_ok());
        assert_eq!(doc.write(), FILE.replace("label1", "title"));
    }

    #[test]
    fn preview_has_no_signals_and_no_own_classes() {
        let own = FILE.replace("<object class=\"GtkWindow\" id=\"main_window\">", "<template class=\"MyWindow\" parent=\"GtkWindow\">").replace("  </object>\n</interface>", "  </template>\n</interface>");
        let text = Document::read(&own).unwrap().for_preview();
        assert!(!text.contains("signal") && !text.contains("template"));
        assert!(text.contains("<object class=\"GtkWindow\" id=\"MyWindow\">"), "{text}");
    }
}
