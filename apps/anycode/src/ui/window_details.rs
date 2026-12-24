//! What the properties panel shows for a widget of a GTK window.

use alloc::string::String;
use alloc::vec::Vec;
use alloc::vec;
use anyos_std::i18n::t;

use crate::logic::gtk::catalog::{self, Value};
use crate::logic::gtk::document::Document;
use crate::logic::gtk::{edit, layout, names};
use crate::logic::window_editor::{write_path, CELL};
use crate::ui::inspector_panel::{Details, Element, Row};

pub fn of(doc: &Document, selected: &[usize]) -> Details {
    let class = doc.class(selected);
    let title = t(catalog::title(&class));
    let id = doc.id(selected);
    let mut rows = Vec::new();
    let plain = |name: &str, label: &str, value: String, kind: char| Row {
        name: name.into(),
        label: t(label).into(),
        value,
        kind,
        choices: Vec::new(),
    };
    // The name of the window's class belongs to the source code.
    if !doc.widget(selected).is_some_and(|e| e.name == "template") {
        rows.push(plain("id", "Name", id.clone().unwrap_or_default(), '0'));
    }
    let parent = &selected[..selected.len() - 1];
    if !parent.is_empty() && doc.class(parent) == "GtkGrid" {
        let (column, row, width, height) = layout::cell(doc, selected);
        for (name, value) in CELL.iter().zip([column, row, width, height]) {
            rows.push(plain(name, names::readable(name), alloc::format!("{value}"), '1'));
        }
    }
    for property in catalog::properties(&class) {
        let (name, kind, usual) = *property;
        // A window has no place in a container.
        let place = ["halign", "valign", "hexpand", "vexpand", "visible"].contains(&name) || name.starts_with("margin");
        if place && layout::is_window(&class) {
            continue;
        }
        let value = doc.property(selected, name);
        let mut row = plain(name, names::readable(name), value.clone().unwrap_or_else(|| usual.into()), '0');
        match kind {
            Value::Text => {}
            Value::Number => {
                row.kind = '1';
                // GTK's word for "no wish".
                if row.value == "-1" {
                    row.value.clear();
                }
            }
            Value::Switch => {
                row.kind = '2';
                let on = value.map_or(usual == "true", |_| doc.flag(selected, name) == Some(true));
                row.value = String::from(if on { "true" } else { "false" });
            }
            Value::Choice(all) => {
                row.kind = '4';
                row.choices = all.iter().map(|c| (String::from(*c), String::from(t(names::choice(c))))).collect();
            }
        }
        rows.push(row);
    }
    let events = edit::signals(doc, selected)
        .into_iter()
        .map(|(name, handler)| plain(&name, names::readable(&name), handler, '0'))
        .collect();

    let mut elements: Vec<Element> = Vec::new();
    for top in doc.tops() {
        for path in doc.walk(&top) {
            let class = doc.class(&path);
            let outer = write_path(&path[..path.len() - 1]);
            elements.push(Element {
                parent: elements.iter().position(|e| e.key.as_ref() == Some(&outer)),
                key: Some(write_path(&path)),
                label: doc.id(&path).unwrap_or_else(|| t(catalog::title(&class)).into()),
                icon: catalog::find(&class).map_or("box", |c| c.icon),
            });
        }
    }
    let named = id.is_some();
    Details {
        title: id.unwrap_or_else(|| title.into()),
        subtitle: if named { title.into() } else { String::new() },
        rows,
        events,
        elements,
        selected: vec![Some(write_path(selected))],
        can_delete: selected.len() > 1,
    }
}
