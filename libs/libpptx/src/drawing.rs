// SPDX-License-Identifier: MIT
//! DrawingML shape properties. Missing values inherit from the layout and master.
use crate::{text, FORMAT};
use alloc::{rc::Rc, vec::Vec};
use libopc::{
    xml::{Reader, Tag},
    Error,
};
use libslides::{Kept, Kind, Outline, Place, Role, RoleKind, Shape, DEEPEST};

pub const ROLES: &[(RoleKind, &str)] = &[
    (RoleKind::Title, "title"),
    (RoleKind::CentredTitle, "ctrTitle"),
    (RoleKind::Subtitle, "subTitle"),
    (RoleKind::Body, "body"),
    (RoleKind::Object, "obj"),
    (RoleKind::Picture, "pic"),
    (RoleKind::Table, "tbl"),
    (RoleKind::Chart, "chart"),
    (RoleKind::Film, "media"),
    (RoleKind::Date, "dt"),
    (RoleKind::Footer, "ftr"),
    (RoleKind::Number, "sldNum"),
    (RoleKind::Header, "hdr"),
];

pub fn number<T: core::str::FromStr + Default>(t: &Tag, k: &str) -> T {
    t.attr("", k).and_then(|v| v.parse().ok()).unwrap_or_default()
}

pub fn yes(t: &Tag, k: &str) -> bool {
    matches!(t.attr("", k), Some("1" | "true"))
}

fn geometry(r: &mut Reader, t: &Tag) -> Result<Outline, Error> {
    let name = Rc::from(t.attr("", "prst").unwrap_or("rect"));
    let mut values = Vec::new();
    r.children::<Error>(|r, t| {
        if t.key() == ("a", "avLst") {
            r.children::<Error>(|_, t| {
                if t.key() == ("a", "gd") {
                    if let (Some(k), Some(v)) = (
                        t.attr("", "name"),
                        t.attr("", "fmla").and_then(|f| f.strip_prefix("val ")).and_then(|v| v.parse().ok()),
                    ) {
                        values.push((Rc::from(k), v));
                    }
                }
                Ok(())
            })?;
        }
        Ok(())
    })?;
    Ok(Outline::Named { name, values })
}

fn properties(
    r: &mut Reader,
    s: &mut Shape,
    outline: &mut Outline,
    inner: &mut libdocument::layout::Rect,
    images: &alloc::collections::BTreeMap<alloc::string::String, usize>,
) -> Result<(), Error> {
    r.children::<Error>(|r, t| {
        match t.key() {
            ("a", "xfrm") => {
                let mut p = Place {
                    turn: number(&t, "rot"),
                    flip_h: yes(&t, "flipH"),
                    flip_v: yes(&t, "flipV"),
                    ..Place::default()
                };
                r.children::<Error>(|_, t| {
                    let coord = |k| i64::from(number::<i32>(&t, k));
                    match t.key() {
                        ("a", "off") => {
                            p.area.x = coord("x");
                            p.area.y = coord("y");
                        }
                        ("a", "chOff") => {
                            inner.x = coord("x");
                            inner.y = coord("y");
                        }
                        ("a", "chExt") => {
                            inner.w = coord("cx").max(0);
                            inner.h = coord("cy").max(0);
                        }
                        ("a", "ext") => {
                            p.area.w = coord("cx").max(0);
                            p.area.h = coord("cy").max(0);
                        }
                        _ => {}
                    }
                    Ok(())
                })?;
                s.place = Some(p);
            }
            ("a", "prstGeom") => *outline = geometry(r, &t)?,
            ("a", "custGeom") => *outline = crate::geometry::read(r, s.place.as_ref())?,
            ("a", "effectLst") => s.shadow = Some(crate::effects::read(r)?),
            ("a", "ln") => s.line = Some(crate::line::read(r, &t)?),
            _ => {
                if let Some(fill) = crate::images::read(r, &t, images)? {
                    s.fill = Some(fill);
                }
            }
        }
        Ok(())
    })
}

pub fn parse(
    r: &mut Reader,
    kind: &str,
    images: &alloc::collections::BTreeMap<alloc::string::String, usize>,
    links: &alloc::collections::BTreeMap<alloc::string::String, Rc<str>>,
    lists: &mut libdocument::list::Lists,
    count: &mut usize,
    depth: usize,
) -> Result<Shape, Error> {
    *count = count.checked_sub(1).ok_or(Error::TooLarge)?;
    let mut children = Vec::new();
    let mut inner = Default::default();
    let mut s = Shape::default();
    let mut outline = Outline::default();
    let mut image = None;
    let mut crop = [0; 4];
    if (kind == "grpSp" && depth >= DEEPEST) || !matches!(kind, "grpSp" | "pic" | "sp" | "cxnSp") {
        s.kind = Kind::Other { picture: None };
        s.kept = Some(Rc::new(Kept { format: FORMAT, label: kind.into(), data: r.capture()?.into_bytes() }));
        return Ok(s);
    }
    r.children::<Error>(|r, t| {
        match t.key() {
            ("p", "nvGrpSpPr" | "nvSpPr" | "nvPicPr" | "nvCxnSpPr") => r.children::<Error>(|r, t| {
                match t.key() {
                    ("p", "cNvPr") => {
                        s.name = t.attr("", "name").unwrap_or("").into();
                        s.about = t.attr("", "descr").unwrap_or("").into();
                        s.id = number(&t, "id");
                        s.hidden = yes(&t, "hidden");
                        r.children::<Error>(|_, t| {
                            if t.key() == ("a", "hlinkClick") {
                                s.link = t.attr("r", "id").and_then(|id| links.get(id)).cloned();
                            }
                            Ok(())
                        })?;
                    }
                    ("p", "nvPr") => r.children::<Error>(|_, t| {
                        if t.key() == ("p", "ph") {
                            let role = ROLES
                                .iter()
                                .find(|(_, v)| Some(*v) == t.attr("", "type"))
                                .map_or(RoleKind::Object, |v| v.0);
                            s.role = Some(Role { kind: role, index: number(&t, "idx") });
                        }
                        Ok(())
                    })?,
                    _ => {}
                }
                Ok(())
            })?,
            ("p", "blipFill") => r.children::<Error>(|_, t| {
                match t.key() {
                    ("a", "blip") => image = t.attr("r", "embed").and_then(|id| images.get(id).copied()),
                    ("a", "srcRect") => crop = ["l", "t", "r", "b"].map(|k| number(&t, k)),
                    _ => {}
                }
                Ok(())
            })?,
            ("p", "spPr" | "grpSpPr") => properties(r, &mut s, &mut outline, &mut inner, images)?,
            ("p", name) if kind == "grpSp" && name != "extLst" => {
                children.push(Rc::new(parse(r, name, images, links, lists, count, depth + 1)?));
            }
            ("p", "txBody") => s.text = Some(text::read(r, lists)?),
            _ => {}
        }
        Ok(())
    })?;
    s.kind = match kind {
        "grpSp" => Kind::Group { inner, shapes: children },
        "pic" => {
            if let Some(media) = image {
                Kind::Picture { media, crop, outline }
            } else {
                Kind::Other { picture: None }
            }
        }
        "cxnSp" => Kind::Line(outline),
        _ => Kind::Form(outline),
    };
    Ok(s)
}
