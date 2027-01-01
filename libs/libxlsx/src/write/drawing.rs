//! The drawing of a sheet. As long as nobody changed a chart, it goes back as it was. Otherwise
//! it is made anew from the old pictures and shapes, the old charts and the changed ones.
use super::{chart, kept::{self, link, Links}, sheet::Common, LINKS};
use crate::{own, read};
use alloc::{format, string::{String, ToString}, sync::Arc, vec::Vec};
use libopc::{xml::Writer, Error};
use libsheet::{chart::{Chart, Corner}, picture::{self, Picture, Stays}, Loss, Sheet};

const DRAWING: &str = "http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing";
pub const SHAPES: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
pub const CHART: &str = "http://schemas.openxmlformats.org/drawingml/2006/chart";

/// The same chart, whatever it is called and wherever it stands
fn same(one: &Chart, other: &Chart) -> bool {
    let plain = |chart: &Chart| format!("{:?}", Chart { name: String::new(), first: Corner::default(), last: Corner::default(), kept: None, ..chart.clone() });
    plain(one) == plain(other)
}

fn same_place(one: &Chart, other: &Chart) -> bool {
    (&one.name, one.first, one.last) == (&other.name, other.first, other.last)
}

/// Gives the element that names the drawing.
pub fn write(sheet: &Sheet, name: &str, links: &mut Links, common: &mut Common) -> Result<Option<String>, Error> {
    let xml = ["drawing", own::CHARTS].iter().find_map(|name| kept::find(&sheet.kept, name));
    let old = xml.and(links.old().iter().find(|link| link.kind == "drawing" && !link.external)).map(|link| link.target.clone());
    let anchors = match (common.package, &old) {
        (Some(package), Some(part)) if package.has(part) => read::anchors(package, part, common.book, sheet.id(), None)?,
        _ => Vec::new(),
    };
    // Which chart of the sheet is which old one. A copy of a chart is a new one.
    let mut free: Vec<Option<&Chart>> = sheet.charts.iter().map(Some).collect();
    let matched: Vec<Option<&Chart>> = anchors.iter().map(|anchor| {
        let key = &anchor.chart.as_ref()?.0.kept.as_ref()?.name;
        free.iter_mut().find(|chart| chart.is_some_and(|chart| chart.kept.as_ref().is_some_and(|kept| kept.format == crate::FORMAT && kept.name == *key)))?.take()
    }).collect();
    // The same for pictures
    let mut others: Vec<Option<&Picture>> = sheet.pictures.iter().map(Some).collect();
    let shown: Vec<Option<&Picture>> = anchors.iter().map(|anchor| {
        let key = anchor.picture.as_ref()?.kept.as_ref()?;
        others.iter_mut().find(|one| one.is_some_and(|one| one.kept.as_ref().is_some_and(|kept| kept.format == crate::FORMAT && kept.name == key.name)))?.take()
    }).collect();
    let as_before = |(anchor, now): (&read::Anchor, &Option<&Chart>)| match (&anchor.chart, now) {
        (Some((old, _)), Some(now)) => same(old, now) && same_place(old, now),
        (old, _) => old.is_none(),
    };
    let stands = |(anchor, now): (&read::Anchor, &Option<&Picture>)| match (&anchor.picture, now) {
        (Some(old), Some(now)) => (old.first, old.last) == (now.first, now.last),
        (old, _) => old.is_none(),
    };
    let none_new = free.iter().all(Option::is_none) && others.iter().all(Option::is_none);
    if let Some(xml) = xml.filter(|_| none_new && anchors.iter().zip(&matched).all(as_before) && anchors.iter().zip(&shown).all(stands)) {
        if let Some(xml) = links.xml(xml, common.to, common.used)? {
            return Ok(Some(xml));
        }
    }

    let part = common.fresh("drawing", "xml");
    let mut inner = Links::new(common.package.filter(|_| old.is_some()), old.as_deref(), &part)?;
    let mut out = Writer::new();
    out.start("xdr:wsDr");
    out.attr("xmlns:xdr", DRAWING);
    out.attr("xmlns:a", SHAPES);
    let (mut count, mut lost) = (0, false);
    let mut new = |out: &mut Writer, chart: &Chart, kept: Option<String>, common: &mut Common| {
        count += 1;
        let id = kept.unwrap_or_else(|| {
            let target = common.fresh("chart", "xml");
            common.to.add(&target, "application/vnd.openxmlformats-officedocument.drawingml.chart+xml", chart::write(chart, common.book));
            common.to.relate(&part, "chart", &target)
        });
        frame(out, chart, &id, count);
    };
    let mut any = false;
    for ((anchor, now), shown) in anchors.iter().zip(&matched).zip(&shown) {
        match (&anchor.chart, now) {
            // It was deleted
            (None, _) if anchor.picture.is_some() && shown.is_none() => {}
            (None, _) => match inner.xml(&anchor.xml, common.to, common.used)? {
                Some(xml) => {
                    let moved = shown.filter(|now| anchor.picture.as_ref().is_some_and(|old| (old.first, old.last) != (now.first, now.last)));
                    let placed = moved.map(|now| placed(&xml, now));
                    lost |= placed == Some(None);
                    out.raw(&placed.flatten().unwrap_or(xml));
                    any = true;
                }
                None => lost = true,
            },
            (Some((old, id)), Some(now)) => {
                let kept = if same(old, now) { inner.take(id, common.to, common.used)? } else { None };
                // What only the old one had is gone.
                lost |= kept.is_none() && old.kept.as_ref().is_some_and(|kept| !kept.data.is_empty());
                new(&mut out, now, kept, common);
                any = true;
            }
            (Some(_), None) => {}
        }
    }
    for chart in free.into_iter().flatten() {
        lost |= chart.kept.as_ref().is_some_and(|kept| !kept.data.is_empty());
        new(&mut out, chart, None, common);
        any = true;
    }
    for (number, one) in others.into_iter().flatten().enumerate() {
        let Some((kind, ending)) = picture::kind(&one.data) else {
            lost = true;
            continue;
        };
        lost |= one.kept.as_ref().is_some_and(|kept| !kept.data.is_empty());
        // The same file only once
        let known = common.media.iter().find(|(data, _)| Arc::ptr_eq(data, &one.data)).map(|(_, part)| part.clone());
        let target = known.unwrap_or_else(|| {
            let target = common.fresh("image", ending);
            common.to.add(&target, kind, one.data.to_vec());
            common.media.push((one.data.clone(), target.clone()));
            target
        });
        let id = common.to.relate(&part, "image", &target);
        image(&mut out, one, &id, number + 1);
        any = true;
    }
    if lost {
        common.losses.push(Loss { key: "part", sheet: Some(sheet.id()) });
    }
    if !any {
        return Ok(None);
    }
    common.to.add(&part, "application/vnd.openxmlformats-officedocument.drawing+xml", out.finish());
    let id = common.to.relate(name, "drawing", &part);
    Ok(Some(link("drawing", &id)))
}

/// Where the inside of the first element of this name starts and ends. Blanks in its tags are allowed.
fn inside(xml: &str, name: &str) -> Option<(usize, usize)> {
    let tag = |open: &str, from: usize| {
        let found = xml[from..].match_indices(open).map(|(at, _)| from + at).find(|at| xml[at + open.len()..].starts_with([' ', '>', '\n', '\r', '\t']))?;
        Some((found, found + xml[found..].find('>')? + 1))
    };
    let start = tag(&format!("<{name}"), 0)?.1;
    Some((start, tag(&format!("</{name}"), start)?.0))
}

/// The XML of an old anchor with the new place of its picture. `None` if that cannot be written there.
fn placed(xml: &str, now: &Picture) -> Option<String> {
    let name = xml.strip_prefix('<')?.split([' ', '>', '\n', '\r', '\t']).next()?;
    let (prefix, kind) = name.split_at(name.find(':').map_or(0, |at| at + 1));
    let sides: &[_] = match kind {
        "twoCellAnchor" => &[("from", now.first), ("to", now.last)],
        // It has a size instead of the other corner
        "oneCellAnchor" => &[("from", now.first)],
        // Cells do not move it
        _ => &[],
    };
    let mut out = String::from(xml);
    for (side, corner) in sides {
        let (from, to) = inside(&out, &format!("{prefix}{side}"))?;
        let values = [("col", corner.at.column), ("colOff", corner.right), ("row", corner.at.row), ("rowOff", corner.down)];
        let text: String = values.iter().map(|(name, value)| format!("<{prefix}{name}>{value}</{prefix}{name}>")).collect();
        out.replace_range(from..to, &text);
    }
    Some(out)
}

/// The start of an anchor, up to what it holds.
fn anchor(out: &mut Writer, first: Corner, last: Corner, stays: Stays) {
    let plain = |out: &mut Writer, name: &str, value: u32| {
        out.start(name);
        out.text(&value.to_string());
        out.end();
    };
    out.start("xdr:twoCellAnchor");
    match stays {
        Stays::Cells => {}
        Stays::Size => out.attr("editAs", "oneCell"),
        Stays::Place => out.attr("editAs", "absolute"),
    }
    for (name, corner) in [("xdr:from", first), ("xdr:to", last)] {
        out.start(name);
        plain(out, "xdr:col", corner.at.column);
        plain(out, "xdr:colOff", corner.right);
        plain(out, "xdr:row", corner.at.row);
        plain(out, "xdr:rowOff", corner.down);
        out.end();
    }
}

/// A new picture with its place.
fn image(out: &mut Writer, one: &Picture, id: &str, number: usize) {
    anchor(out, one.first, one.last, one.stays);
    out.start("xdr:pic");
    out.start("xdr:nvPicPr");
    let name = if one.name.is_empty() { format!("Picture {number}") } else { one.name.clone() };
    out.empty("xdr:cNvPr", &[("id", &(20_000 + number).to_string()), ("name", &name)]);
    out.empty("xdr:cNvPicPr", &[]);
    out.end();
    out.start("xdr:blipFill");
    out.empty("a:blip", &[("xmlns:r", LINKS), ("r:embed", id)]);
    if one.crop != [0; 4] {
        let crop = one.crop.map(|side| side.to_string());
        out.empty("a:srcRect", &[("l", &crop[0]), ("t", &crop[1]), ("r", &crop[2]), ("b", &crop[3])]);
    }
    out.raw("<a:stretch><a:fillRect/></a:stretch>");
    out.end();
    out.raw("<xdr:spPr><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></xdr:spPr>");
    out.end();
    out.empty("xdr:clientData", &[]);
    out.end();
}

/// A chart with its place.
fn frame(out: &mut Writer, chart: &Chart, id: &str, count: usize) {
    anchor(out, chart.first, chart.last, Stays::Cells);
    out.start("xdr:graphicFrame");
    out.attr("macro", "");
    out.start("xdr:nvGraphicFramePr");
    let name = if chart.name.is_empty() { format!("Chart {count}") } else { chart.name.clone() };
    // High numbers, so that they differ from those of old shapes
    out.empty("xdr:cNvPr", &[("id", &(10_000 + count).to_string()), ("name", &name)]);
    out.empty("xdr:cNvGraphicFramePr", &[]);
    out.end();
    out.raw("<xdr:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/></xdr:xfrm>");
    out.start("a:graphic");
    out.start("a:graphicData");
    out.attr("uri", CHART);
    out.empty("c:chart", &[("xmlns:c", CHART), ("xmlns:r", LINKS), ("r:id", id)]);
    out.end();
    out.end();
    out.end();
    out.empty("xdr:clientData", &[]);
    out.end();
}
