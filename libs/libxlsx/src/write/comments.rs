//! Comments and the boxes in which Excel shows them, which are drawn in VML.
use super::{strings, MAIN};
use alloc::{collections::BTreeMap, format, string::{String, ToString}, vec::Vec};
use libopc::xml::Writer;
use libsheet::{place::{COLUMNS, ROWS}, At};

pub type Notes = BTreeMap<At, (String, String)>;

pub fn comments(notes: &Notes) -> Vec<u8> {
    let mut authors: Vec<&str> = Vec::new();
    let mut place_of = BTreeMap::new();
    for (author, _) in notes.values() {
        place_of.entry(author.as_str()).or_insert_with(|| {
            authors.push(author);
            authors.len() - 1
        });
    }
    let mut out = Writer::new();
    out.start("comments");
    out.attr("xmlns", MAIN);
    out.start("authors");
    for author in &authors {
        out.start("author");
        out.text(author);
        out.end();
    }
    out.end();
    out.start("commentList");
    for (at, (author, text)) in notes {
        out.start("comment");
        out.attr("ref", &at.to_string());
        out.attr("authorId", &place_of[author.as_str()].to_string());
        out.start("text");
        strings::text(&mut out, text);
        out.end();
        out.end();
    }
    out.finish()
}

pub fn boxes(notes: &Notes) -> Vec<u8> {
    let mut out = String::from(concat!(
        "<xml xmlns:v=\"urn:schemas-microsoft-com:vml\" xmlns:o=\"urn:schemas-microsoft-com:office:office\" ",
        "xmlns:x=\"urn:schemas-microsoft-com:office:excel\">",
        "<o:shapelayout v:ext=\"edit\"><o:idmap v:ext=\"edit\" data=\"1\"/></o:shapelayout>",
        "<v:shapetype id=\"_x0000_t202\" coordsize=\"21600,21600\" o:spt=\"202\" path=\"m,l,21600r21600,l21600,xe\">",
        "<v:stroke joinstyle=\"miter\"/><v:path gradientshapeok=\"t\" o:connecttype=\"rect\"/></v:shapetype>",
    ));
    for (place, at) in notes.keys().enumerate() {
        // The box stands to the right of its cell, four rows high. At the edge of the sheet it moves inside.
        let left = if at.column + 3 < COLUMNS { at.column + 1 } else { at.column.saturating_sub(3) };
        let top = at.row.saturating_sub(1).min(ROWS - 5);
        out.push_str(&format!(
            concat!(
                "<v:shape id=\"_x0000_s{}\" type=\"#_x0000_t202\" style=\"position:absolute;visibility:hidden\" ",
                "fillcolor=\"#ffffe1\" o:insetmode=\"auto\"><v:fill color2=\"#ffffe1\"/><v:shadow on=\"t\" color=\"black\" obscured=\"t\"/>",
                "<v:path o:connecttype=\"none\"/><x:ClientData ObjectType=\"Note\"><x:MoveWithCells/><x:SizeWithCells/>",
                "<x:Anchor>{}, 15, {}, 2, {}, 15, {}, 4</x:Anchor><x:AutoFill>False</x:AutoFill>",
                "<x:Row>{}</x:Row><x:Column>{}</x:Column></x:ClientData></v:shape>",
            ),
            1025 + place, left, top, left + 2, top + 4, at.row, at.column,
        ));
    }
    out.push_str("</xml>");
    out.into_bytes()
}
