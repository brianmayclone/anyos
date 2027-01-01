//! `workbook.xml` and the package around it.
use super::{condition, extras, kept::{self, Links, Used}, sheet::{self, Common}, strings::{flag, Strings}, styles::{self, Looks}, theme, LINKS, MAIN};
use crate::{own, read, FOREIGN, FORMAT};
use alloc::{format, string::{String, ToString}, vec::Vec};
use libopc::{xml::Writer, Builder, Error, Limits, Package};
use libsheet::{formula::{Body, File}, loss::key, sheet::Kept, Area, Loss, Workbook};

/// What the name of the new file says. Excel refuses a file whose name and content disagree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Xlsx,
    /// With macros, if the workbook has some
    Xlsm,
    Xltx,
}

const PART: &str = "xl/workbook.xml";
const SPREADSHEET: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml";

/// Links of the old workbook that go over although no element names them.
const TAKEN: &[&str] = &["theme", "customXml", "person"];
const MACROS: &[&str] = &["vbaProject", "wbSort", "vbaProjectSignature"];

fn original(book: &Workbook) -> Result<Option<Package>, Error> {
    let kept = book.kept.iter().find(|k| k.format == FORMAT && k.name == own::PACKAGE);
    kept.map(|kept| Package::open(kept.data.to_vec(), &Limits::default())).transpose()
}

/// What a file of this kind cannot hold. Quick, for the question before saving. A few losses only
/// show while writing, [`write`] names them.
pub fn losses(book: &Workbook, kind: Kind) -> Vec<Loss> {
    let mut losses = Vec::new();
    let mut lose = |key, sheet| {
        let loss = Loss { key, sheet };
        if !losses.contains(&loss) {
            losses.push(loss);
        }
    };
    if kind != Kind::Xlsm && has_macros(book) {
        lose("macros", None);
    }
    let foreign = |kept: &&Kept| kept.format != FORMAT && !kept.name.starts_with('.');
    book.kept.iter().filter(foreign).for_each(|kept| lose(key(&kept.name), None));
    for sheet in book.sheets() {
        let id = Some(sheet.id());
        sheet.kept.iter().filter(foreign).for_each(|kept| lose(key(&kept.name), id));
        if sheet.validations.iter().any(|v| !condition::list_fits(v)) {
            lose("validation", id);
        }
        let foreign = |body: &Body| matches!(body, Body::Raw(_, grammar) if grammar.file == File::Ods);
        if sheet.rows().flat_map(|(_, row)| row.cells()).any(|(_, cell)| cell.formula.as_ref().is_some_and(|f| foreign(&f.body))) {
            lose("formula", id);
        }
    }
    losses
}

fn has_macros(book: &Workbook) -> bool {
    let link = |package: Package| -> Result<bool, Error> {
        let main = package.related("", "officeDocument")?.ok_or(Error::Missing)?;
        Ok(package.related(&main, MACROS[0])?.is_some())
    };
    matches!(original(book).and_then(|package| package.map_or(Ok(false), link)), Ok(true))
}

/// Writes the workbook as a file, and names what is missing in it.
pub fn write(book: &Workbook, kind: Kind) -> Result<(Vec<u8>, Vec<Loss>), Error> {
    let package = original(book)?;
    let package = package.as_ref();
    let old = match package {
        Some(package) => package.related("", "officeDocument")?,
        None => None,
    };
    let mut to = Builder::opc();
    to.relate("", "officeDocument", PART);
    let mut links = Links::new(package, old.as_deref(), PART)?;
    let mut losses = losses(book, kind);
    let (mut used, mut strings, mut looks) = (Used::new(), Strings::default(), Looks::of(package)?);
    let mut sheets = Vec::new();
    let mut media = Vec::new();
    // Numbers that the old ones have stay theirs
    let old_caches = kept::find(&book.kept, "pivotCaches").into_iter().flat_map(|xml| xml.split("cacheId=\"").skip(1)).filter_map(|rest| rest.split('"').next()?.parse::<u32>().ok());
    let mut caches = (Vec::new(), old_caches.max().unwrap_or(0).saturating_add(1));
    for (place, one) in book.sheets().iter().enumerate() {
        // A chart on a sheet of its own goes back as it was, unless somebody wrote on it.
        if let Some(id) = kept::find(&one.kept, FOREIGN).filter(|_| one.used().is_none()).and_then(|part| links.old().iter().find(|l| l.target == part)).map(|l| l.id.clone()) {
            if let Some(id) = links.take(&id, &mut to, &mut used)? {
                sheets.push(id);
                continue;
            }
        }
        let name = format!("xl/worksheets/sheet{}.xml", place + 1);
        let mut common = Common { book, package, to: &mut to, used: &mut used, strings: &mut strings, looks: &mut looks, losses: &mut losses, media: &mut media, caches: &mut caches };
        let bytes = sheet::write(one, &name, place == book.active, &mut common)?;
        to.add(&name, &format!("{SPREADSHEET}.worksheet+xml"), bytes);
        sheets.push(to.relate(PART, "worksheet", &name));
    }
    let macros = kind == Kind::Xlsm && links.old().iter().any(|link| link.kind == MACROS[0]);
    let ids: Vec<String> = links.old().iter().filter(|l| TAKEN.contains(&l.kind.as_str()) || macros && MACROS.contains(&l.kind.as_str())).map(|l| l.id.clone()).collect();
    for id in ids {
        links.take(&id, &mut to, &mut used)?;
    }
    if !links.old().iter().any(|link| link.kind == "theme") {
        to.add("xl/theme/theme1.xml", "application/vnd.openxmlformats-officedocument.theme+xml", theme::write());
        to.relate(PART, "theme", "xl/theme/theme1.xml");
    }
    to.add("xl/styles.xml", &format!("{SPREADSHEET}.styles+xml"), styles::write(book, &looks));
    to.relate(PART, "styles", "xl/styles.xml");
    if !strings.is_empty() {
        to.add("xl/sharedStrings.xml", &format!("{SPREADSHEET}.sharedStrings+xml"), strings.write());
        to.relate(PART, "sharedStrings", "xl/sharedStrings.xml");
    }
    let main = outline(book, &sheets, &caches.0, macros, &mut links, &mut to, &mut used, &mut losses)?;
    let kind = match kind {
        Kind::Xltx => format!("{SPREADSHEET}.template.main+xml"),
        _ if macros => String::from("application/vnd.ms-excel.sheet.macroEnabled.main+xml"),
        _ => format!("{SPREADSHEET}.sheet.main+xml"),
    };
    to.add(PART, &kind, main);
    properties(package, &mut to)?;
    losses.sort();
    losses.dedup();
    Ok((to.finish()?, losses))
}

fn outline(book: &Workbook, sheets: &[String], caches: &[(u32, String)], macros: bool, links: &mut Links, to: &mut Builder, used: &mut Used, losses: &mut Vec<Loss>) -> Result<Vec<u8>, Error> {
    let mut carried = |name: &str, to: &mut Builder| -> Result<Option<String>, Error> {
        let Some(xml) = kept::find(&book.kept, name) else { return Ok(None) };
        let xml = links.xml(xml, to, used)?;
        if xml.is_none() {
            losses.push(Loss { key: "part", sheet: None });
        }
        Ok(xml)
    };
    let mut out = Writer::new();
    out.start("workbook");
    out.attr("xmlns", MAIN);
    out.attr("xmlns:r", LINKS);
    out.start("workbookPr");
    flag(&mut out, "date1904", book.from_1904, false);
    if let Some(name) = kept::find(&book.kept, own::CODE_NAME).filter(|_| macros) {
        out.attr("codeName", name);
    }
    out.end();
    if let Some(xml) = kept::find(&book.kept, own::PROTECTION) {
        out.raw(xml);
    }
    out.start("bookViews");
    out.start("workbookView");
    if book.active > 0 {
        out.attr("activeTab", &book.active.to_string());
    }
    out.end();
    out.end();
    out.start("sheets");
    for (place, (sheet, link)) in book.sheets().iter().zip(sheets).enumerate() {
        out.start("sheet");
        out.attr("name", sheet.name());
        out.attr("sheetId", &(place + 1).to_string());
        if sheet.very_hidden || sheet.hidden {
            out.attr("state", if sheet.very_hidden { "veryHidden" } else { "hidden" });
        }
        out.attr("r:id", link);
        out.end();
    }
    out.end();
    if let Some(xml) = carried("externalReferences", to)? {
        out.raw(&xml);
    }
    names(&mut out, book);
    out.start("calcPr");
    out.attr("calcId", "191029");
    if book.as_shown {
        out.attr("fullPrecision", "0");
    }
    if let Some(repeats) = book.repeats {
        out.attr("iterate", "1");
        out.attr("iterateCount", &repeats.most.to_string());
        out.attr("iterateDelta", &repeats.change.to_string());
        // Only Excel can bring these results up to date
        if book.sheets().iter().any(|s| s.cells(Area::all()).any(|c| c.1.is_old())) {
            out.attr("fullCalcOnLoad", "1");
        }
    }
    out.end();
    for name in ["pivotCaches", "extLst", own::SETTINGS] {
        let xml = carried(name, to)?;
        if name == "pivotCaches" && !caches.is_empty() {
            out.start(name);
            // The old ones without the element around them
            if let Some(xml) = xml {
                let whole = read::other_caches(&xml, &|_| false)?.unwrap_or_default();
                out.raw(whole.find('>').zip(whole.rfind("</")).and_then(|(from, to)| whole.get(from + 1..to)).unwrap_or(""));
            }
            for (id, part) in caches {
                let link = to.relate(PART, "pivotCacheDefinition", part);
                out.empty("pivotCache", &[("cacheId", &id.to_string()), ("r:id", &link)]);
            }
            out.end();
        } else if let Some(xml) = xml {
            out.raw(&xml);
        }
    }
    Ok(out.finish())
}

fn names(out: &mut Writer, book: &Workbook) {
    let mut names = Vec::new();
    for (place, sheet) in book.sheets().iter().enumerate() {
        names.extend(extras::names(sheet, book).into_iter().map(|(name, text, hidden)| (String::from(name), Some(place), text, hidden)));
    }
    for name in &book.names {
        let place = name.sheet.and_then(|id| book.sheets().iter().position(|s| s.id() == id));
        // A name of a sheet that is gone
        if name.sheet.is_some() && place.is_none() {
            continue;
        }
        if let Some(text) = sheet::text(&name.formula, book, true) {
            names.push((name.name.clone(), place, text, name.hidden));
        }
    }
    if names.is_empty() {
        return;
    }
    out.start("definedNames");
    for (name, sheet, text, hidden) in names {
        out.start("definedName");
        out.attr("name", &name);
        if let Some(sheet) = sheet {
            out.attr("localSheetId", &sheet.to_string());
        }
        flag(out, "hidden", hidden, false);
        out.text(&text);
        out.end();
    }
    out.end();
}

/// Title, author and own fields of the document. Counts of sheets and words would be out of date.
fn properties(package: Option<&Package>, to: &mut Builder) -> Result<(), Error> {
    let Some(package) = package else { return Ok(()) };
    for link in package.relationships("")? {
        if matches!(link.kind.as_str(), "core-properties" | "custom-properties") && !link.external && package.has(&link.target) {
            to.keep(package, &link.target)?;
            to.relate("", &link.uri, &link.target);
        }
    }
    Ok(())
}
