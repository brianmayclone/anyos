// SPDX-License-Identifier: MIT
//! DrawingML theme colours and Latin typefaces for slide masters.
use crate::package::NAMES;
use alloc::{format, vec::Vec};
use libopc::{
    xml::{self, Reader, Writer},
    Error,
};
use libslides::Theme;

// In the order of libslides::Slot and of the DrawingML colour scheme.
const SLOTS: [&str; 12] =
    ["dk1", "lt1", "dk2", "lt2", "accent1", "accent2", "accent3", "accent4", "accent5", "accent6", "hlink", "folHlink"];

pub fn read_theme(bytes: &[u8]) -> Result<Theme, Error> {
    let source = xml::decode(bytes)?;
    let mut r = Reader::new(&source, NAMES);
    let root = r.root()?;
    if root.key() != ("a", "theme") {
        return Err(Error::Damaged);
    }
    let mut theme = Theme::default();
    theme.name = root.attr("", "name").unwrap_or("").into();
    r.children::<Error>(|r, tag| {
        if tag.key() != ("a", "themeElements") {
            return Ok(());
        }
        r.children::<Error>(|r, scheme| {
            match scheme.key() {
                ("a", "clrScheme") => r.children::<Error>(|r, slot| {
                    let Some(index) = SLOTS.iter().position(|&s| slot.key() == ("a", s)) else {
                        return Ok(());
                    };
                    r.children::<Error>(|_, value| {
                        let hex = match value.key() {
                            ("a", "srgbClr") => value.attr("", "val"),
                            ("a", "sysClr") => value.attr("", "lastClr"),
                            _ => None,
                        };
                        if let Some(rgb) = hex {
                            if rgb.len() != 6 || !rgb.bytes().all(|b| b.is_ascii_hexdigit()) {
                                return Err(Error::Damaged);
                            }
                            theme.colours[index] = u32::from_str_radix(rgb, 16).map_err(|_| Error::Damaged)?;
                        }
                        Ok(())
                    })
                })?,
                ("a", "fontScheme") => r.children::<Error>(|r, group| {
                    let font = match group.key() {
                        ("a", "majorFont") => &mut theme.heading,
                        ("a", "minorFont") => &mut theme.body,
                        _ => return Ok(()),
                    };
                    r.children::<Error>(|_, face| {
                        if face.key() == ("a", "latin") {
                            if let Some(name) = face.attr("", "typeface") {
                                *font = name.into();
                            }
                        }
                        Ok(())
                    })
                })?,
                _ => {}
            }
            Ok(())
        })
    })?;
    Ok(theme)
}

pub fn theme(t: &Theme) -> Vec<u8> {
    let mut w = Writer::new();
    w.start("a:theme");
    w.attr("xmlns:a", NAMES[1].1);
    w.attr("name", &t.name);
    w.start("a:themeElements");
    w.start("a:clrScheme");
    w.attr("name", &t.name);
    for (name, value) in SLOTS.into_iter().zip(t.colours) {
        w.start(&format!("a:{name}"));
        w.empty("a:srgbClr", &[("val", &format!("{:06X}", value & 0xFFFFFF))]);
        w.end();
    }
    w.end();
    w.start("a:fontScheme");
    w.attr("name", &t.name);
    for (font, face) in [("a:majorFont", &t.heading), ("a:minorFont", &t.body)] {
        w.start(font);
        w.empty("a:latin", &[("typeface", face)]);
        w.empty("a:ea", &[("typeface", "")]);
        w.empty("a:cs", &[("typeface", "")]);
        w.end();
    }
    w.end();
    w.start("a:fmtScheme");
    w.attr("name", "anyPresenter");
    // DrawingML style references use three levels in each of these four lists.
    let fill = r#"<a:solidFill><a:schemeClr val="phClr"/></a:solidFill>"#;
    w.start("a:fillStyleLst");
    w.raw(&fill.repeat(3));
    w.end();
    w.start("a:lnStyleLst");
    for width in ["6350", "12700", "19050"] {
        w.start("a:ln");
        w.attr("w", width);
        w.raw(fill);
        w.end();
    }
    w.end();
    w.start("a:effectStyleLst");
    w.raw(&"<a:effectStyle><a:effectLst/></a:effectStyle>".repeat(3));
    w.end();
    w.start("a:bgFillStyleLst");
    w.raw(&fill.repeat(3));
    w.finish()
}
