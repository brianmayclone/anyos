// SPDX-License-Identifier: MIT
use crate::{drawing, emit, package};
use alloc::{collections::BTreeMap, rc::Rc, string::String, vec::Vec};
use libopc::{
    xml::{self, Reader, Writer},
    Builder, Error,
};
use libslides::{Fill, LayoutKind, Shape};

pub const KINDS: &[(LayoutKind, &str)] = &[
    (LayoutKind::Title, "title"),
    (LayoutKind::TitleBody, "obj"),
    (LayoutKind::Section, "secHead"),
    (LayoutKind::TwoBodies, "twoObj"),
    (LayoutKind::Comparison, "twoTxTwoObj"),
    (LayoutKind::TitleOnly, "titleOnly"),
    (LayoutKind::Blank, "blank"),
    (LayoutKind::PictureText, "picTx"),
];

#[derive(Default)]
pub struct Contents {
    pub shapes: Vec<Rc<Shape>>,
    pub ground: Option<Fill>,
    pub hidden: bool,
    pub change: Option<libslides::Transition>,
    pub lost_change: bool,
    pub builds: Vec<libslides::Build>,
    pub lost_builds: bool,
    pub with_master: bool,
    pub name: String,
    pub kind: LayoutKind,
    pub styles: [Option<Rc<libslides::Levels>>; 3],
}

pub fn parse(
    bytes: &[u8],
    kind: &str,
    images: &BTreeMap<String, usize>,
    links: &BTreeMap<String, Rc<str>>,
    lists: &mut libdocument::list::Lists,
    remaining: &mut usize,
) -> Result<Contents, Error> {
    let text = xml::decode(bytes)?;
    let mut r = Reader::new(&text, package::NAMES);
    let root = r.root()?;
    if root.key() != ("p", kind) {
        return Err(Error::Damaged);
    }
    let mut content = Contents {
        hidden: matches!(root.attr("", "show"), Some("false" | "0")),
        with_master: !matches!(root.attr("", "showMasterSp"), Some("false" | "0")),
        kind: KINDS.iter().find(|(_, s)| Some(*s) == root.attr("", "type")).map_or(LayoutKind::Other, |v| v.0),
        ..Contents::default()
    };
    let mut count = (*remaining).min(10000);
    let initial = count;
    let mut found = false;
    r.children::<Error>(|r, t| {
        if t.key() == ("p", "timing") {
            if kind != "sld" || !content.builds.is_empty() {
                content.lost_builds = true;
            } else {
                content.lost_builds |= crate::timing::read(r, &mut content.builds)?;
            }
            return Ok(());
        }
        let change = match t.key() {
            ("p", "transition") => Some(crate::transition::read(r, &t, &mut content.lost_change)?),
            ("mc", "AlternateContent") => crate::transition::alternate(r, &mut content.lost_change)?,
            _ => None,
        };
        if let Some(change) = change {
            content.lost_change |= kind != "sld" || content.change.replace(change).is_some();
            return Ok(());
        }
        if t.key() == ("p", "txStyles") {
            return r.children::<Error>(|r, t| {
                if let Some(i) =
                    ["titleStyle", "bodyStyle", "otherStyle"].iter().position(|name| t.key() == ("p", *name))
                {
                    content.styles[i] = crate::text::read_levels(r, lists)?;
                }
                Ok(())
            });
        }
        if t.key() != ("p", "cSld") {
            return Ok(());
        }
        if found {
            return Err(Error::Damaged);
        }
        content.name = t.attr("", "name").unwrap_or("").into();
        r.children::<Error>(|r, t| {
            match t.key() {
                ("p", "bg") => r.children::<Error>(|r, t| {
                    if t.key() == ("p", "bgPr") {
                        r.children::<Error>(|r, t| {
                            if let Some(fill) = crate::images::read(r, &t, images)? {
                                content.ground = Some(fill);
                            }
                            Ok(())
                        })?;
                    }
                    Ok(())
                })?,
                ("p", "spTree") => {
                    if found {
                        return Err(Error::Damaged);
                    }
                    found = true;
                    r.children::<Error>(|r, t| {
                        if !matches!(t.key(), ("p", "nvGrpSpPr" | "grpSpPr" | "extLst")) {
                            if content.shapes.len() >= 10000 {
                                return Err(Error::TooLarge);
                            }
                            content.shapes.push(Rc::new(drawing::parse(
                                r,
                                t.key().1,
                                images,
                                links,
                                lists,
                                &mut count,
                                0,
                            )?));
                        }
                        Ok(())
                    })?;
                }
                _ => {}
            }
            Ok(())
        })
    })?;
    if !found {
        return Err(Error::Damaged);
    }
    while let Some(e) = r.more()? {
        if !matches!(e,xml::Event::Text(t) if t.trim().is_empty()) {
            return Err(Error::Damaged);
        }
    }
    *remaining -= initial - count;
    Ok(content)
}

pub fn emit(
    w: &mut Writer,
    b: &mut Builder,
    part: &str,
    name: &str,
    ground: Option<&Fill>,
    shapes: &[Rc<Shape>],
    media: &mut crate::images::Images,
    lists: &libdocument::list::Lists,
) -> Result<(), Error> {
    if shapes.len() > 10000 {
        return Err(Error::TooLarge);
    }
    w.start("p:cSld");
    if !name.is_empty() {
        w.attr("name", name);
    }
    if let Some(bg) = ground {
        w.start("p:bg");
        w.start("p:bgPr");
        crate::images::write(w, bg, media.fill_link(b, part, bg)?.as_deref());
        w.end();
        w.end();
    }
    package::tree(w);
    let mut tree = emit::Tree { b, part, media, lists, next: 2 };
    for s in shapes {
        tree.shape(w, s, 0)?;
    }
    w.end();
    w.end();
    Ok(())
}
