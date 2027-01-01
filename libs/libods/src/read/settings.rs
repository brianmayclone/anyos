//! `settings.xml`: how the window showed the sheets.
use crate::names::NAMES;
use alloc::{collections::BTreeMap, string::String};
use libopc::{xml::{Event, Reader}, Error};
use libsheet::{place::{COLUMNS, ROWS}, Workbook};

pub fn read(xml: &str, book: &mut Workbook) -> Result<(), Error> {
    let mut reader = Reader::new(xml, NAMES);
    let mut sheet: Option<String> = None;
    let mut in_tables = false;
    let mut items = BTreeMap::new();
    while let Some(event) = reader.more()? {
        let Event::Start(tag) = event else { continue };
        let name = tag.attr("config", "name").unwrap_or("");
        match tag.key().1 {
            "config-item-map-named" => in_tables = name == "Tables",
            "config-item-map-entry" if in_tables => {
                if let Some(sheet) = sheet.take() {
                    apply(book, &sheet, &items);
                }
                items.clear();
                sheet = Some(name.into());
            }
            "config-item" => {
                let name = String::from(name);
                let value = reader.text()?;
                if name == "ActiveTable" {
                    book.active = book.sheets().iter().position(|s| s.name() == value).unwrap_or(0);
                }
                items.insert(name, value);
            }
            _ => {}
        }
    }
    if let Some(sheet) = sheet {
        apply(book, &sheet, &items);
    }
    Ok(())
}

fn apply(book: &mut Workbook, name: &str, items: &BTreeMap<String, String>) {
    let Some(id) = book.sheet_named(name).map(|sheet| sheet.id()) else { return };
    let Some(sheet) = book.sheet_mut(id) else { return };
    let number = |name: &str| items.get(name).and_then(|text| text.trim().parse::<u32>().ok());
    // 2 is frozen, 1 only divides the window.
    let frozen = |mode, place, most| if number(mode) == Some(2) { number(place).unwrap_or(0).min(most) } else { 0 };
    sheet.frozen = (frozen("VerticalSplitMode", "VerticalSplitPosition", ROWS - 1), frozen("HorizontalSplitMode", "HorizontalSplitPosition", COLUMNS - 1));
    if let Some(zoom) = number("ZoomValue") {
        sheet.zoom = zoom.clamp(10, 400) as u16;
    }
    sheet.grid = items.get("ShowGrid").is_none_or(|on| on != "false");
    let cursor = libsheet::At::new(number("CursorPositionY").unwrap_or(0), number("CursorPositionX").unwrap_or(0));
    if cursor.inside() {
        sheet.selected = libsheet::Area::cell(cursor);
    }
}
