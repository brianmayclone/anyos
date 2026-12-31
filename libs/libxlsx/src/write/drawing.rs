//! The drawing of a sheet. As long as nobody changed a chart, it goes back as it was. Otherwise
//! it is made anew from the old pictures and shapes, the old charts and the changed ones.
use super::{chart, kept::{self, link, Links}, sheet::Common, LINKS};
use crate::{own, read};
use alloc::{format, string::{String, ToString}, vec::Vec};
use libopc::{xml::Writer, Error};
use libsheet::{chart::{Chart, Corner}, Loss, Sheet};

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
        (Some(package), Some(part)) if package.has(part) => read::anchors(package, part, common.book, sheet.id())?,
        _ => Vec::new(),
    };
    // Which chart of the sheet is which old one. A copy of a chart is a new one.
    let mut free: Vec<Option<&Chart>> = sheet.charts.iter().map(Some).collect();
    let matched: Vec<Option<&Chart>> = anchors.iter().map(|anchor| {
        let key = &anchor.chart.as_ref()?.0.kept.as_ref()?.name;
        free.iter_mut().find(|chart| chart.is_some_and(|chart| chart.kept.as_ref().is_some_and(|kept| kept.format == crate::FORMAT && kept.name == *key)))?.take()
    }).collect();
    let as_before = |(anchor, now): (&read::Anchor, &Option<&Chart>)| match (&anchor.chart, now) {
        (Some((old, _)), Some(now)) => same(old, now) && same_place(old, now),
        (old, _) => old.is_none(),
    };
    if let Some(xml) = xml.filter(|_| free.iter().all(Option::is_none) && anchors.iter().zip(&matched).all(as_before)) {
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
    for (anchor, now) in anchors.iter().zip(&matched) {
        match (&anchor.chart, now) {
            (None, _) => match inner.xml(&anchor.xml, common.to, common.used)? {
                Some(xml) => {
                    out.raw(&xml);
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

/// A chart with its place.
fn frame(out: &mut Writer, chart: &Chart, id: &str, count: usize) {
    let plain = |out: &mut Writer, name: &str, value: u32| {
        out.start(name);
        out.text(&value.to_string());
        out.end();
    };
    out.start("xdr:twoCellAnchor");
    for (name, corner) in [("xdr:from", chart.first), ("xdr:to", chart.last)] {
        out.start(name);
        plain(out, "xdr:col", corner.at.column);
        plain(out, "xdr:colOff", corner.right);
        plain(out, "xdr:row", corner.at.row);
        plain(out, "xdr:rowOff", corner.down);
        out.end();
    }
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
