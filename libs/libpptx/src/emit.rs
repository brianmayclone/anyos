// SPDX-License-Identifier: MIT
//! PresentationML shapes. Omit inherited properties to keep the layout effective.
use crate::{drawing::ROLES, ink, text};
use alloc::{format, string::ToString};
use libopc::xml::Writer;
use libslides::{Dash, Fill, Kind, Line, Outline, Place, Shape, Tip};

pub fn shape(
    w: &mut Writer,
    s: &Shape,
    id: usize,
    image: Option<&str>,
    fill_id: Option<&str>,
    lists: &libdocument::list::Lists,
) {
    let (tag, nv, props, outline) = match &s.kind {
        Kind::Form(o) => ("p:sp", "p:nvSpPr", "p:cNvSpPr", o),
        Kind::Line(o) => ("p:cxnSp", "p:nvCxnSpPr", "p:cNvCxnSpPr", o),
        Kind::Picture { outline, .. } if image.is_some() => ("p:pic", "p:nvPicPr", "p:cNvPicPr", outline),
        _ => return,
    };
    w.start(tag);
    w.start(nv);
    w.start("p:cNvPr");
    w.attr("id", &id.to_string());
    w.attr("name", &s.name);
    if !s.about.is_empty() {
        w.attr("descr", &s.about);
    }
    if s.hidden {
        w.attr("hidden", "1");
    }
    w.end();
    w.empty(props, &[]);
    w.start("p:nvPr");
    if let Some(role) = s.role {
        if let Some(&(_, name)) = ROLES.iter().find(|(kind, _)| *kind == role.kind) {
            w.empty("p:ph", &[("type", name), ("idx", &role.index.to_string())]);
        }
    }
    w.end();
    w.end();

    if let (Kind::Picture { crop, .. }, Some(rel)) = (&s.kind, image) {
        w.start("p:blipFill");
        w.empty("a:blip", &[("r:embed", rel)]);
        if *crop != [0; 4] {
            w.start("a:srcRect");
            for (edge, value) in ["l", "t", "r", "b"].into_iter().zip(crop) {
                w.attr(edge, &value.to_string());
            }
            w.end();
        }
        w.raw("<a:stretch><a:fillRect/></a:stretch>");
        w.end();
    }
    w.start("p:spPr");
    if let Some(p) = s.place {
        placement(w, p);
    }
    if let Outline::Named { name, values } = outline {
        w.start("a:prstGeom");
        w.attr("prst", name);
        w.start("a:avLst");
        for (key, value) in values {
            w.empty("a:gd", &[("name", key), ("fmla", &format!("val {value}"))]);
        }
        w.end();
        w.end();
    } else {
        // Keep the text or picture even when the custom outline cannot be written.
        w.empty("a:prstGeom", &[("prst", "rect")]);
    }
    if let Some(fill) = &s.fill {
        crate::images::write(w, fill, fill_id);
    }
    if let Some(stroke) = &s.line {
        line(w, stroke);
    }
    w.end();

    if let (Kind::Form(_), Some(body)) = (&s.kind, &s.text) {
        text::write(w, body, lists);
    }
    w.end();
}

fn placement(w: &mut Writer, p: Place) {
    w.start("a:xfrm");
    if p.turn != 0 {
        w.attr("rot", &p.turn.to_string());
    }
    if p.flip_h {
        w.attr("flipH", "1");
    }
    if p.flip_v {
        w.attr("flipV", "1");
    }
    let area = p.area;
    w.empty("a:off", &[("x", &area.x.to_string()), ("y", &area.y.to_string())]);
    w.empty("a:ext", &[("cx", &area.w.max(0).to_string()), ("cy", &area.h.max(0).to_string())]);
    w.end();
}

fn line(w: &mut Writer, line: &Line) {
    w.start("a:ln");
    w.attr("w", &line.width.clamp(0, 20_116_800).to_string());
    if line.round {
        w.attr("cap", "rnd");
    }
    ink::write(w, &line.ink.map_or(Fill::None, Fill::Even));
    let dash = match line.dash {
        Dash::Solid => "solid",
        Dash::Dots => "dot",
        Dash::Dashes => "dash",
        Dash::Long => "lgDash",
        Dash::DashDot => "dashDot",
    };
    w.empty("a:prstDash", &[("val", dash)]);
    if line.round {
        w.empty("a:round", &[]);
    }
    for (end, tip) in [("a:headEnd", line.start), ("a:tailEnd", line.end)] {
        let kind = match tip {
            Tip::None => continue,
            Tip::Triangle => "triangle",
            Tip::Arrow => "arrow",
            Tip::Stealth => "stealth",
            Tip::Diamond => "diamond",
            Tip::Circle => "oval",
        };
        w.empty(end, &[("type", kind)]);
    }
    w.end();
}
