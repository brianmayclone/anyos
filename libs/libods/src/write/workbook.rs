//! The parts of the file.
use super::{cells::Table, chart, condition, extras, pivot, root, settings, styles::{self, Found, Once}};
use crate::names::VERSION;
use alloc::{format, string::{String, ToString}, sync::Arc, vec::Vec};
use libopc::{Builder, Error, Limits};
use libsheet::{picture, Area, Loss, Sheet, SheetId, Value, Workbook};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Ods,
    /// A template
    Ots,
}

const SPREADSHEET: &str = "application/vnd.oasis.opendocument.spreadsheet";

#[derive(Default)]
pub struct Losses(pub Vec<Loss>);

impl Losses {
    pub fn add(&mut self, key: &'static str, sheet: Option<SheetId>) {
        let loss = Loss { key, sheet };
        if !self.0.contains(&loss) {
            self.0.push(loss);
        }
    }
}

/// What a file of this kind cannot hold. Quick, for the question before saving. A few losses only
/// show while writing, [`write`] names them.
pub fn losses(book: &Workbook) -> Vec<Loss> {
    let mut losses = Losses::default();
    let mut kept = |all: &[libsheet::sheet::Kept], sheet: Option<SheetId>| {
        for one in all {
            if !one.name.starts_with('.') {
                losses.add(libsheet::loss::key(&one.name), sheet);
            }
        }
    };
    kept(&book.kept, None);
    book.sheets().iter().for_each(|sheet| kept(&sheet.kept, Some(sheet.id())));
    if book.kept.iter().any(|one| one.format == "xlsx" && one.name == ".package" && has_macros(&one.data)) {
        losses.add("macros", None);
    }
    for sheet in book.sheets() {
        if !sheet.charts.iter().all(chart::fits) {
            losses.add("chart", Some(sheet.id()));
        }
        // Control characters, XML has no place for them.
        let odd = |c: char| (c < ' ' && !matches!(c, '\t' | '\n' | '\r')) || matches!(c, '\u{FFFE}' | '\u{FFFF}');
        if sheet.rows().flat_map(|(_, row)| row.cells()).any(|(_, cell)| matches!(&cell.value, Value::Text(text) if text.contains(odd))) {
            losses.add("part", Some(sheet.id()));
        }
        if !sheet.pivots.iter().all(|placed| pivot::fits(book, placed)) {
            losses.add("pivotTable", Some(sheet.id()));
        }
        // What only the original of a chart had
        if sheet.charts.iter().any(|chart| chart.kept.as_ref().is_some_and(|kept| !kept.data.is_empty())) {
            losses.add("part", Some(sheet.id()));
        }
        // A picture that is cut needs its size in points there
        if sheet.pictures.iter().any(|one| one.crop != [0; 4] || picture::kind(&one.data).is_none() || one.kept.as_ref().is_some_and(|kept| !kept.data.is_empty())) {
            losses.add("part", Some(sheet.id()));
        }
        if sheet.filter.as_ref().is_some_and(|filter| !extras::filter_fits(filter)) {
            losses.add("filter", Some(sheet.id()));
        }
    }
    losses.0
}

/// The names of the parts stand unpacked at the end of a package.
fn has_macros(package: &[u8]) -> bool {
    let name = b"vbaProject.bin";
    package.windows(name.len()).any(|part| part == name)
}

/// Writes the workbook as a file, and names what is missing in it.
pub fn write(book: &Workbook, kind: Kind) -> Result<(Vec<u8>, Vec<Loss>), Error> {
    // Cells may share a long text, here each of them has its own copy.
    let rows = book.sheets().iter().flat_map(|sheet| sheet.rows());
    let texts = rows.flat_map(|(_, row)| row.cells()).map(|(_, cell)| if let Value::Text(text) = &cell.value { text.len() } else { 0 });
    if texts.fold(0usize, usize::saturating_add) > Limits::default().part {
        return Err(Error::TooLarge);
    }
    let mut losses = Losses(losses(book));
    let (mut found, mut looks) = (Found::default(), Vec::new());

    // The cells first: they say which styles there have to be.
    let mut body = root("office:document-content");
    let split = "office:body";
    body.start(split);
    body.start("office:spreadsheet");
    body.start("table:calculation-settings");
    for (name, value) in [("case-sensitive", "false"), ("automatic-find-labels", "false"), ("use-regular-expressions", "false"), ("use-wildcards", "true")] {
        body.attr(&format!("table:{name}"), value);
    }
    if book.as_shown {
        body.attr("table:precision-as-shown", "true");
    }
    if book.from_1904 {
        body.empty("table:null-date", &[("table:date-value", "1904-01-01")]);
    }
    if let Some(repeats) = book.repeats {
        body.empty("table:iteration", &[("table:status", "enable"), ("table:steps", &repeats.most.to_string()), ("table:maximum-difference", &repeats.change.to_string())]);
    }
    body.end();
    let mut validated: Vec<Vec<(Area, String)>> = Vec::new();
    let any = book.sheets().iter().any(|sheet| !sheet.validations.is_empty());
    if any {
        body.start("table:content-validations");
    }
    for (place, sheet) in book.sheets().iter().enumerate() {
        let mut areas = Vec::new();
        for (number, one) in sheet.validations.iter().enumerate() {
            let name = format!("val{place}_{number}");
            if condition::validation(&mut body, &name, one, sheet, book) {
                areas.extend(one.areas.iter().map(|area| (*area, name.clone())));
            } else if !one.areas.is_empty() {
                losses.add("validation", Some(sheet.id()));
            }
        }
        validated.push(areas);
    }
    if any {
        body.end();
    }
    let mut charts = 1;
    let mut files: Vec<(Arc<[u8]>, &str, String)> = Vec::new();
    for (place, sheet) in book.sheets().iter().enumerate() {
        let mut here: Vec<_> = sheet.charts.iter().enumerate().map(|(number, chart)| (chart.first.at, chart::Thing::Chart(chart, charts + number))).collect();
        charts += here.len();
        for one in &sheet.pictures {
            let Some((kind, ending)) = picture::kind(&one.data) else { continue };
            // The same file only once
            let file = files.iter().position(|(data, ..)| Arc::ptr_eq(data, &one.data)).unwrap_or_else(|| {
                files.push((one.data.clone(), kind, format!("Pictures/{}.{ending}", files.len() + 1)));
                files.len() - 1
            });
            here.push((one.first.at, chart::Thing::Picture(one, files[file].2.clone())));
        }
        Table { things: &here, book, sheet, found: &mut found, looks: &mut looks, losses: &mut losses, validated: &validated[place], place }.write(&mut body);
    }
    extras::names(&mut body, book, None);
    if book.sheets().iter().any(|sheet| sheet.filter.is_some()) {
        body.start("table:database-ranges");
        for (place, sheet) in book.sheets().iter().enumerate() {
            if let Some(filter) = &sheet.filter {
                extras::filter(&mut body, place, sheet.id(), filter, book);
            }
        }
        body.end();
    }
    pivot::write(&mut body, book);
    let body = body.finish();

    let mut content = root("office:document-content");
    styles::faces(&mut content, book, &found.fonts.list);
    content.start("office:automatic-styles");
    let mut formats = Once::<Arc<str>>::default();
    let cells: Vec<usize> = book.styles.all().map(|style| formats.place(style.format.clone())).collect();
    styles::formats(&mut content, &formats, 'N');
    styles::found(&mut content, &found);
    if charts > 1 || !files.is_empty() {
        content.raw("<style:style style:name=\"chart\" style:family=\"graphic\"><style:graphic-properties draw:stroke=\"none\" draw:fill=\"none\"/></style:style>");
    }
    for (place, sheet) in book.sheets().iter().enumerate() {
        table(&mut content, place, sheet);
    }
    for (place, (style, format)) in book.styles.all().zip(&cells).enumerate().skip(1) {
        styles::cell(&mut content, &format!("ce{place}"), &format!("N{format}"), style);
    }
    content.end();
    let mut content = content.finish();
    // Both have the same start, so the second one goes on where the first one ends.
    let end = "</office:document-content>".len();
    let from = body.windows(split.len() + 1).position(|part| part[0] == b'<' && &part[1..] == split.as_bytes()).ok_or(Error::Damaged)?;
    content.truncate(content.len() - end);
    content.extend_from_slice(&body[from..]);

    let mimetype = match kind {
        Kind::Ods => String::from(SPREADSHEET),
        Kind::Ots => format!("{SPREADSHEET}-template"),
    };
    let mut to = Builder::odf(&mimetype, VERSION);
    to.add("content.xml", "text/xml", content);
    to.add("styles.xml", "text/xml", styles_part(book, &looks, &mut losses));
    to.add("settings.xml", "text/xml", settings::write(book));
    for (number, chart) in book.sheets().iter().flat_map(|sheet| &sheet.charts).enumerate() {
        let folder = format!("Object {}/", number + 1);
        to.folder(&folder, "application/vnd.oasis.opendocument.chart");
        to.add(&format!("{folder}content.xml"), "text/xml", chart::write(chart, book));
    }
    for (data, kind, name) in files {
        to.add(&name, kind, data.to_vec());
    }
    Ok((to.finish()?, losses.0))
}

fn table(out: &mut libopc::xml::Writer, place: usize, sheet: &Sheet) {
    out.start("style:style");
    out.attr("style:name", &format!("ta{place}"));
    out.attr("style:family", "table");
    out.attr("style:master-page-name", &format!("Page{place}"));
    out.start("style:table-properties");
    out.attr("table:display", if sheet.hidden || sheet.very_hidden { "false" } else { "true" });
    out.attr("style:writing-mode", if sheet.right_to_left { "rl-tb" } else { "lr-tb" });
    if let Some(tab) = sheet.tab {
        out.attr("table:tab-color", &styles::colour(tab.rgb));
    }
    out.end();
    out.end();
}

/// `styles.xml`: the usual cell, the looks of conditions and the pages.
fn styles_part(book: &Workbook, looks: &[libsheet::sheet::Look], losses: &mut Losses) -> Vec<u8> {
    let mut out = root("office:document-styles");
    styles::faces(&mut out, book, &[]);
    out.start("office:styles");
    let mut formats = Once::<Arc<str>>::default();
    let usual = book.styles.get(Default::default());
    let usual_format = formats.place(usual.format.clone());
    let of_looks: Vec<Option<usize>> = looks.iter().map(|look| look.format.clone().map(|format| formats.place(format))).collect();
    styles::formats(&mut out, &formats, 'L');
    styles::cell(&mut out, "Default", &format!("L{usual_format}"), usual);
    for (place, (look, format)) in looks.iter().zip(of_looks).enumerate() {
        styles::look(&mut out, &format!("Condition{place}"), format, look);
    }
    out.end();
    out.start("office:automatic-styles");
    for (place, sheet) in book.sheets().iter().enumerate() {
        extras::layout(&mut out, &format!("Layout{place}"), &sheet.paper);
    }
    out.end();
    out.start("office:master-styles");
    for (place, sheet) in book.sheets().iter().enumerate() {
        if !extras::page(&mut out, &format!("Page{place}"), &format!("Layout{place}"), &sheet.paper) {
            losses.add("style", Some(sheet.id()));
        }
    }
    out.finish()
}
