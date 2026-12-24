//! From the statements to the form that is shown.
use super::catalog::{self, CLASSES, OTHER};
use super::class::{Class, Statement, What};
use super::values;
use super::*;

/// The form in the source text. Nothing if there is none, or if it is one the
/// designer cannot change safely.
pub fn read(text: &str) -> Option<DesignerDocument> {
    let class = Class::read(text)?;
    // The places of a translated form are in resource files, not here.
    if class.body_words().contains(&"ApplyResources") {
        return None;
    }
    let mut doc = DesignerDocument::empty(&class.name);
    doc.toolkit = Toolkit::WindowsForms;
    doc.source = String::from(text);
    doc.reserved = class.fields.iter().map(|field| field.name.clone()).collect();
    if let Some((w, h)) = class.set(None, "ClientSize").and_then(|s| values::pair(&class.value(s))) {
        (doc.width, doc.height) = (w.max(1) as u32, h.max(1) as u32);
    }
    let form = |member: &str, kind| class.set(None, member).and_then(|s| values::read(kind, &class.value(s))).unwrap_or_default();
    doc.title = form("Text", values::Kind::Text);
    doc.background = form("BackColor", values::Kind::Color);
    doc.on_load = class.handler_of(None, catalog::LOAD.member).unwrap_or_default();
    add_children(&class, &mut doc, None, 0);
    doc.normalize_layout();
    doc.settle();
    Some(doc)
}

/// What is added first lies in front, the designer draws that one last. Areas
/// that line up their content go by the order itself.
pub fn front_first(doc: &DesignerDocument, container: Option<&str>) -> bool {
    container.and_then(|name| doc.control(name)).is_none_or(|c| !crate::logic::designer_arrange::places_content(&c.kind))
}

fn add_children(class: &Class, doc: &mut DesignerDocument, container: Option<&str>, depth: u32) {
    if depth > 16 {
        return;
    }
    let mut names = class.children(container);
    if front_first(doc, container) {
        names.reverse();
    }
    for name in names {
        if doc.control(&name).is_some() {
            continue;
        }
        let Some(mut control) = control(class, &name) else { continue };
        control.set_parent_name(container);
        doc.controls.push(control);
        add_children(class, doc, Some(&name), depth + 1);
    }
}

fn control(class: &Class, name: &str) -> Option<DesignerControl> {
    let made = class.statements.iter().find_map(|s| match &s.what {
        What::Create { name: n, class } if n == name => Some(class.as_str()),
        _ => None,
    });
    let type_name = made.or_else(|| class.field(name).map(|field| field.class.as_str()))?;
    let known = CLASSES.iter().filter(|c| c.class == type_name).max_by_key(|c| {
        // Of several kinds of one class, the one with its marks.
        let marks = c.fixed.iter().filter(|(member, value)| {
            let last = value.rsplit('.').next();
            class.set(Some(name), member).is_some_and(|s| class.value(s).last().copied() == last)
        });
        if marks.count() == c.fixed.len() { c.fixed.len() + 1 } else { 0 }
    });
    let mut control = DesignerControl {
        name: String::from(name),
        kind: known.map_or(DesignerControlKind::Panel, |c| c.kind),
        text: String::new(),
        x: 0,
        y: 0,
        width: 100,
        height: 23,
        properties: Vec::new(),
    };
    if known.is_none() {
        control.set_custom_property(OTHER, type_name);
    }
    let pair = |member: &str| class.set(Some(name), member).and_then(|s| values::pair(&class.value(s)));
    if let Some(place) = pair("Location") {
        (control.x, control.y) = place;
    }
    if let Some((w, h)) = pair("Size") {
        (control.width, control.height) = (w.max(1) as u32, h.max(1) as u32);
    }
    for property in catalog::properties(control.kind) {
        let value = property_value(class, name, property);
        match property.name {
            "Text" => control.text = value.unwrap_or_default(),
            // Empty in the panel, yet known to be set.
            _ => control.set_custom_property(property.name, value.as_deref().unwrap_or(property.usual)),
        }
    }
    for event in catalog::events(&control).collect::<Vec<_>>() {
        if let Some(handler) = class.handler_of(Some(name), event.member) {
            control.set_custom_property(event.name, &handler);
        }
    }
    Some(control)
}

fn property_value(class: &Class, name: &str, property: &catalog::Property) -> Option<String> {
    if property.kind == values::Kind::Items {
        return class.items(name).and_then(|s| values::items(&class.statement_words(s)));
    }
    class.set(Some(name), property.member).and_then(|s| values::read(property.kind, &class.value(s)))
}

impl Class<'_> {
    /// The last one counts, as when the program runs.
    pub fn set(&self, target: Option<&str>, member: &str) -> Option<&Statement> {
        self.statements.iter().rev().find(|s| {
            matches!(&s.what, What::Set { target: t, member: m } if t.as_deref() == target && m == member)
        })
    }

    pub fn event(&self, target: Option<&str>, name: &str) -> Option<&Statement> {
        self.statements.iter().find(|s| {
            matches!(&s.what, What::Event { target: t, event, .. } if t.as_deref() == target && event == name)
        })
    }

    fn handler_of(&self, target: Option<&str>, name: &str) -> Option<String> {
        match &self.event(target, name)?.what {
            What::Event { handler, .. } => handler.clone(),
            _ => None,
        }
    }

    /// `name.Items.AddRange(…)`.
    pub fn items(&self, name: &str) -> Option<&Statement> {
        self.statements.iter().find(|s| {
            let words = self.statement_words(s);
            let words = words.strip_prefix(&["this", "."]).unwrap_or(&words);
            words.first() == Some(&name) && words[1..].starts_with(&[".", "Items", ".", "AddRange", "("])
        })
    }

    pub fn children(&self, container: Option<&str>) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for statement in &self.statements {
            if let What::Add { target, children } = &statement.what {
                if target.as_deref() == container {
                    out.extend(children.iter().cloned());
                }
            }
        }
        out
    }
}
