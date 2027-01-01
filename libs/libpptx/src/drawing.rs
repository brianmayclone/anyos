// SPDX-License-Identifier: MIT
//! DrawingML shape properties. Missing values inherit from the layout and master.
use crate::{ink, text, FORMAT};
use alloc::{rc::Rc, vec::Vec};
use libopc::{
    xml::{Reader, Tag},
    Error,
};
use libslides::{Dash, Fill, Kept, Kind, Line, Outline, Place, Role, RoleKind, Shape, Tip};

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
            ("a", "ln") => {
                let mut line = Line { round: t.attr("", "cap") == Some("rnd"), ..Line::default() };
                if t.attr("", "w").is_some() {
                    line.width = i64::from(number::<u32>(&t, "w"));
                }
                r.children::<Error>(|r, t| {
                    match t.key() {
                        ("a", "round") => line.round = true,
                        ("a", "prstDash") => {
                            line.dash = match t.attr("", "val") {
                                Some("dot" | "sysDot") => Dash::Dots,
                                Some("dash" | "sysDash") => Dash::Dashes,
                                Some("lgDash") => Dash::Long,
                                Some("dashDot" | "sysDashDot") => Dash::DashDot,
                                _ => Dash::Solid,
                            }
                        }
                        ("a", end @ ("headEnd" | "tailEnd")) => {
                            let tip = match t.attr("", "type") {
                                Some("triangle") => Tip::Triangle,
                                Some("arrow") => Tip::Arrow,
                                Some("stealth") => Tip::Stealth,
                                Some("diamond") => Tip::Diamond,
                                Some("oval") => Tip::Circle,
                                _ => Tip::None,
                            };
                            if end == "headEnd" {
                                line.start = tip;
                            } else {
                                line.end = tip;
                            }
                        }
                        _ => {}
                    }
                    if let Some(Fill::Even(c)) = ink::read(r, &t)? {
                        line.ink = Some(c);
                    }
                    Ok(())
                })?;
                s.line = Some(line);
            }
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
    lists: &mut libdocument::list::Lists,
) -> Result<Shape, Error> {
    let mut s = Shape::default();
    let mut outline = Outline::default();
    let mut image = None;
    let mut crop = [0; 4];
    if !matches!(kind, "pic" | "sp" | "cxnSp") {
        s.kind = Kind::Other { picture: None };
        s.kept = Some(Rc::new(Kept { format: FORMAT, label: kind.into(), data: r.capture()?.into_bytes() }));
        return Ok(s);
    }
    r.children::<Error>(|r, t| {
        match t.key() {
            ("p", "nvSpPr" | "nvPicPr" | "nvCxnSpPr") => r.children::<Error>(|r, t| {
                match t.key() {
                    ("p", "cNvPr") => {
                        s.name = t.attr("", "name").unwrap_or("").into();
                        s.about = t.attr("", "descr").unwrap_or("").into();
                        s.id = number(&t, "id");
                        s.hidden = yes(&t, "hidden");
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
            ("p", "spPr") => properties(r, &mut s, &mut outline, images)?,
            ("p", "txBody") => s.text = Some(text::read(r, lists)?),
            _ => {}
        }
        Ok(())
    })?;
    s.kind = match kind {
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
