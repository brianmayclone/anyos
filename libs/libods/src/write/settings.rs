//! `settings.xml`: how the window shows the sheets.
use alloc::string::ToString;
use libopc::xml::Writer;
use libsheet::Workbook;

pub fn write(book: &Workbook) -> alloc::vec::Vec<u8> {
    let mut out = super::root("office:document-settings");
    out.start("office:settings");
    out.start("config:config-item-set");
    out.attr("config:name", "ooo:view-settings");
    out.start("config:config-item-map-indexed");
    out.attr("config:name", "Views");
    out.start("config:config-item-map-entry");
    item(&mut out, "ViewId", "string", "view1");
    out.start("config:config-item-map-named");
    out.attr("config:name", "Tables");
    for sheet in book.sheets() {
        out.start("config:config-item-map-entry");
        out.attr("config:name", sheet.name());
        let mut number = |name: &str, kind: &str, value: u32| item(&mut out, name, kind, &value.to_string());
        number("CursorPositionX", "int", sheet.selected.first.column);
        number("CursorPositionY", "int", sheet.selected.first.row);
        let (rows, columns) = sheet.frozen;
        for (count, mode, position, after) in [(columns, "HorizontalSplitMode", "HorizontalSplitPosition", "PositionRight"), (rows, "VerticalSplitMode", "VerticalSplitPosition", "PositionBottom")] {
            number(mode, "short", if count > 0 { 2 } else { 0 });
            number(position, "int", count);
            number(after, "int", count);
        }
        number("ActiveSplitRange", "short", match (rows > 0, columns > 0) {
            (true, true) => 3,
            (false, true) => 1,
            (true, false) | (false, false) => 2,
        });
        number("ZoomType", "short", 0);
        number("ZoomValue", "int", sheet.zoom.into());
        item(&mut out, "ShowGrid", "boolean", if sheet.grid { "true" } else { "false" });
        out.end();
    }
    out.end();
    if let Some(sheet) = book.sheets().get(book.active) {
        item(&mut out, "ActiveTable", "string", sheet.name());
    }
    out.finish()
}

fn item(out: &mut Writer, name: &str, kind: &str, value: &str) {
    out.start("config:config-item");
    out.attr("config:name", name);
    out.attr("config:type", kind);
    out.text(value);
    out.end();
}
