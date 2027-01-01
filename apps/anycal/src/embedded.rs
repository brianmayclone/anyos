//! A table inside a document of another program. That program starts
//! `anyCal --embedded NAME.xlsx` and waits for `NAME.part`, see docs/anycal.md.
use crate::{app, board::Cells, files, fonts::Fonts, pictures, question, tabs};
use alloc::{format, string::String};
use anyos_std::{fs, i18n::t};
use libsheet::{Area, SheetId};
use libsheetview::{part::Part, Extras};

pub struct Embedded {
    /// The path without its ending
    stem: String,
    /// Cells that the document shows, if they are not simply all that are filled
    fixed: Option<(SheetId, Area)>,
}

/// Opens the table, or begins an empty one if there is no file yet.
pub fn open(path: String) {
    let mut about = [0u32; 7];
    if fs::stat(&path, &mut about) == 0 {
        files::open(path.clone());
    } else {
        files::begin(path.clone());
    }
    let a = app();
    // A file that cannot be read was named already. It is not replaced by an empty table
    if !a.file.is_at(&path) {
        return;
    }
    let stem = String::from(path.rsplit_once('.').filter(|(_, ending)| !ending.contains('/')).map_or(path.as_str(), |p| p.0));
    let view = fs::read_to_vec(&format!("{stem}.view")).ok().and_then(|v| String::from_utf8(v).ok());
    let mut fixed = None;
    if let Some((name, area)) = view.as_deref().and_then(|v| v.trim().rsplit_once('!')) {
        if let Some(sheet) = a.doc.book().sheet_named(name).filter(|s| !s.hidden).map(|s| s.id()) {
            tabs::show(sheet);
            // A table that was shown as a whole also grows in the document
            let whole = Part::new(a.sheet(), &a.doc.book().styles, None, &Fonts).area;
            fixed = Area::parse(area).filter(|area| *area != whole).map(|area| (sheet, area));
        }
    }
    a.file.embedded = Some(Embedded { stem, fixed });
    a.bars_stale = true;
}

/// Gives the document the picture of the table. The workbook is written already.
pub fn hand_over() -> bool {
    let a = app();
    let Some(embedded) = &a.file.embedded else { return true };
    a.board.follow();
    while pictures::step() {}
    let (book, sheet) = (a.doc.book(), a.sheet());
    let fixed = embedded.fixed.filter(|f| f.0 == a.sheet).map(|f| f.1);
    let part = Part::new(sheet, &book.styles, fixed, &Fonts);
    let cells = Cells { book, sheet, language: a.language, facts: &a.board.facts };
    let shown = Extras { charts: a.board.charts.clone(), pictures: a.board.pictures.clone(), ..Extras::default() };
    let pixels = part.paint(sheet, &book.styles, &cells, &shown, &Fonts);
    let (width, height) = part.size();
    let (wide, high) = part.emu();
    let about = format!("{}!{}\n{wide} {high}\n", sheet.name(), part.area);
    let stem = &embedded.stem;
    let ready = format!("{stem}.part");
    let early = format!("{stem}.part.new");
    let written = fs::write_bytes(&format!("{stem}.png"), &crate::picture::png(width as u32, height as u32, &pixels)).and_then(|()| fs::write_bytes(&early, about.as_bytes()));
    if let Err(error) = written {
        question::complain(t(error.save_message()));
        return false;
    }
    // The document looks for this name, so it appears only when everything is complete
    if fs::rename(&early, &ready) != 0 {
        question::complain(t("The document could not take over the table."));
        return false;
    }
    true
}
