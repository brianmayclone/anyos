// SPDX-License-Identifier: MIT
//! PresentationML shapes. Omit inherited properties to keep the layout effective.
use crate::{drawing::ROLES, text};
use alloc::{format, string::ToString};
use libopc::xml::Writer;
use libslides::{Kind, Outline, Place, Shape, DEEPEST};

pub struct Tree<'a, 'b> {
    pub b: &'a mut libopc::Builder,
    pub part: &'a str,
    pub media: &'a mut crate::images::Images<'b>,
    pub lists: &'a libdocument::Lists,
    pub next: usize,
}
impl Tree<'_, '_> {
    pub fn shape(&mut self, w: &mut Writer, s: &Shape, depth: usize) -> Result<(), libopc::Error> {
        let id = self.next;
        if id > 10001 {
            return Err(libopc::Error::TooLarge);
        }
        self.next += 1;
        let group = matches!(s.kind, Kind::Group { .. });
        if group && depth >= DEEPEST {
            return Err(libopc::Error::TooLarge);
        }
        let image = if let Kind::Picture { media, .. } = s.kind {
            Some(self.media.link(self.b, self.part, media)?)
        } else {
            None
        };
        let fill_id = if let Some(f) = &s.fill { self.media.fill_link(self.b, self.part, f)? } else { None };
        let dummy = Outline::default();
        let (tag, nv, props, outline) = match &s.kind {
            Kind::Form(o) => ("p:sp", "p:nvSpPr", "p:cNvSpPr", o),
            Kind::Line(o) => ("p:cxnSp", "p:nvCxnSpPr", "p:cNvCxnSpPr", o),
            Kind::Picture { outline, .. } if image.is_some() => ("p:pic", "p:nvPicPr", "p:cNvPicPr", outline),
            Kind::Group { .. } => ("p:grpSp", "p:nvGrpSpPr", "p:cNvGrpSpPr", &dummy),
            _ => return Ok(()),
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
        if let Some(link) = &s.link {
            let rel = self.b.relate_external(self.part, "hyperlink", link);
            w.empty("a:hlinkClick", &[("r:id", &rel)]);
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

        if let (Kind::Picture { crop, .. }, Some(rel)) = (&s.kind, image.as_deref()) {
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
        w.start(if group { "p:grpSpPr" } else { "p:spPr" });
        let inner = if let Kind::Group { inner, .. } = s.kind { Some(inner) } else { None };
        if let Some(p) = s.place.or_else(|| inner.map(|area| Place { area, ..Default::default() })) {
            placement(w, p, inner);
        }
        if !group {
            if let Outline::Named { name, values } = outline {
                w.start("a:prstGeom");
                w.attr("prst", name);
                w.start("a:avLst");
                for (key, value) in values {
                    w.empty("a:gd", &[("name", key), ("fmla", &format!("val {value}"))]);
                }
                w.end();
                w.end();
            } else if let Outline::Free(pieces) = outline {
                if !crate::geometry::valid(pieces) {
                    return Err(libopc::Error::Damaged);
                }
                crate::geometry::write(w, pieces);
            }
        }
        if let Some(fill) = &s.fill {
            crate::images::write(w, fill, fill_id.as_deref());
        }
        if let Some(stroke) = &s.line {
            if !group {
                crate::line::write(w, stroke);
            }
        }
        crate::effects::write(w, &s.shadow);
        w.end();
        if let Kind::Group { shapes, .. } = &s.kind {
            for child in shapes {
                self.shape(w, child, depth + 1)?;
            }
        }
        if let (Kind::Form(_), Some(body)) = (&s.kind, &s.text) {
            text::write_shape(w, body, self.lists, id);
        }
        w.end();
        Ok(())
    }
}

fn placement(w: &mut Writer, p: Place, inner: Option<libdocument::layout::Rect>) {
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
    if let Some(a) = inner {
        w.empty("a:chOff", &[("x", &a.x.to_string()), ("y", &a.y.to_string())]);
        w.empty("a:chExt", &[("cx", &a.w.to_string()), ("cy", &a.h.to_string())]);
    }
    w.end();
}
