//! Pivot tables that the workbook can calculate itself. All others stay as they are in the file.
use super::{tag::{flag, number}, text, NAMES};
use alloc::{string::String, vec::Vec};
use libopc::{xml::{Event, Reader}, Error, Package};
use libsheet::{pivot::{How, Pivot, Placed, FIELDS, VALUES}, Area, Workbook};

pub const HOWS: &[(&str, How)] = &[
    ("sum", How::Sum), ("count", How::Count), ("countNums", How::Numbers), ("average", How::Average), ("min", How::Least), ("max", How::Most), ("product", How::Product),
];

/// The pivot table and the part with its source. `None`: it has something that would be lost,
/// such as a filter, groups of dates or an order of its own.
pub fn read(package: &Package, part: &str, book: &Workbook) -> Result<Option<(Placed, String)>, Error> {
    let Some(cache) = package.related(part, "pivotCacheDefinition")?.filter(|cache| package.has(cache)) else { return Ok(None) };
    let Some((source, count)) = source(&text(package, &cache)?, book)? else { return Ok(None) };
    let xml = text(package, part)?;
    let mut reader = Reader::new(&xml, NAMES);
    let Event::Start(root) = reader.next()? else { return Err(Error::Damaged) };
    if root.key() != ("x", "pivotTableDefinition") || !flag(&root, "rowGrandTotals", true) || !flag(&root, "colGrandTotals", true) || flag(&root, "dataOnRows", false) {
        return Ok(None);
    }
    let name = root.attr("", "name").unwrap_or("").into();
    let mut area = None;
    let (mut rows, mut columns, mut values, mut fields) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    // Where the fields that come now belong
    let mut across = false;
    let mut several = false;
    while let Some(event) = reader.more()? {
        let Event::Start(tag) = event else { continue };
        if tag.key().0 != "x" {
            return Ok(None);
        }
        match tag.key().1 {
            "location" => {
                if tag.attr("", "rowPageCount").is_some() {
                    return Ok(None);
                }
                area = tag.attr("", "ref").and_then(Area::parse);
            }
            "pivotField" => {
                let plain = |name: &str| !flag(&tag, name, false);
                let order = matches!(tag.attr("", "sortType"), None | Some("manual" | "ascending"));
                let totals = ["sumSubtotal", "countASubtotal", "avgSubtotal", "maxSubtotal", "minSubtotal", "productSubtotal", "countSubtotal", "stdDevSubtotal", "stdDevPSubtotal", "varSubtotal", "varPSubtotal"];
                if !order || !totals.iter().all(|t| plain(t)) || !["insertBlankRow", "multipleItemSelectionAllowed", "measureFilter", "hideNewItems"].iter().all(|t| plain(t)) {
                    return Ok(None);
                }
                // In one column, one below the other, or each in a column of its own
                fields.push((flag(&tag, "compact", true) || flag(&tag, "outline", true), flag(&tag, "defaultSubtotal", true)));
            }
            "item" if flag(&tag, "h", false) || !flag(&tag, "sd", true) || tag.attr("", "n").is_some() => return Ok(None),
            "rowFields" => across = false,
            "colFields" => across = true,
            "field" => match number::<i64>(&tag, "x") {
                // The place of several values: only as the innermost line of the titles
                Some(-2) if across => several = true,
                Some(x) if !several && rows.len() + columns.len() < FIELDS => match u32::try_from(x) {
                    Ok(x) => if across { &mut columns } else { &mut rows }.push(x),
                    Err(_) => return Ok(None),
                },
                _ => return Ok(None),
            },
            "dataField" => {
                let how = tag.attr("", "subtotal").unwrap_or("sum");
                let (Some((_, how)), Some(field)) = (HOWS.iter().find(|h| h.0 == how), number::<u32>(&tag, "fld")) else { return Ok(None) };
                if values.len() == VALUES || tag.attr("", "showDataAs").is_some_and(|show| show != "normal") {
                    return Ok(None);
                }
                values.push((field, *how));
            }
            // Filters and what only other programs calculate
            "pageFields" | "filters" | "calculatedItems" | "calculatedMembers" | "autoSortScope" | "pivotHierarchies" | "chartFormats" => return Ok(None),
            // Looks and the values as they were
            "formats" | "conditionalFormats" | "rowItems" | "colItems" | "pivotTableStyleInfo" | "extLst" => reader.skip()?,
            "pivotFields" | "items" | "item" | "dataFields" => {}
            _ => return Ok(None),
        }
    }
    let Some(area) = area else { return Ok(None) };
    let used = |list: &[u32]| list.iter().all(|f| (*f as usize) < count && (*f as usize) < fields.len());
    if fields.len() != count || values.is_empty() || !used(&rows) || !used(&columns) || values.iter().any(|v| v.0 as usize >= count) {
        return Ok(None);
    }
    // Only the innermost field has no totals of its own, and columns never have some here
    let inner = |list: &[u32]| list.len().saturating_sub(1);
    let same = rows[..inner(&rows)].iter().all(|f| fields[*f as usize] == (false, true)) && columns[..inner(&columns)].iter().all(|f| !fields[*f as usize].1);
    let pivot = Pivot { source, rows, columns, values };
    // Something else stands around it, or the names of the fields are in another way
    let high = area.last.row - area.first.row + 1;
    if !same || high as usize <= pivot.titles() {
        return Ok(None);
    }
    Ok(Some((Placed { name, pivot, area }, cache)))
}

/// The cells that a pivot table sums up, and how many columns they have.
fn source(xml: &str, book: &Workbook) -> Result<Option<((libsheet::SheetId, Area), usize)>, Error> {
    let mut reader = Reader::new(xml, NAMES);
    let mut found = None;
    let mut count = 0;
    while let Some(event) = reader.more()? {
        let Event::Start(tag) = event else { continue };
        match tag.key() {
            ("x", "cacheSource") if tag.attr("", "type") != Some("worksheet") => return Ok(None),
            ("x", "worksheetSource") => {
                // A name, a table or another file
                let (None, None, Some(area), Some(sheet)) = (tag.attr("r", "id"), tag.attr("", "name"), tag.attr("", "ref").and_then(Area::parse), tag.attr("", "sheet").and_then(|name| book.sheet_named(name))) else { return Ok(None) };
                found = Some((sheet.id(), area));
            }
            ("x", "cacheField") => {
                if tag.attr("", "formula").is_some() {
                    return Ok(None);
                }
                count += 1;
            }
            ("x", "fieldGroup" | "calculatedItems" | "calculatedMembers" | "cacheHierarchies") => return Ok(None),
            ("x", "sharedItems") => reader.skip()?,
            _ => {}
        }
    }
    Ok(found.filter(|(_, area)| (area.last.column - area.first.column) as usize + 1 == count).map(|source| (source, count)))
}

/// The list of sources without those that only pivot tables of the workbook need. `None`: nothing is left.
pub fn others(xml: &str, gone: &dyn Fn(&str) -> bool) -> Result<Option<String>, Error> {
    let mut reader = Reader::new(xml, NAMES);
    let mut out = String::new();
    while let Some(event) = reader.more()? {
        let Event::Start(tag) = event else { continue };
        if tag.key() == ("x", "pivotCache") && !gone(tag.attr("r", "id").unwrap_or("")) {
            out.push_str(&reader.capture()?);
        }
    }
    Ok((!out.is_empty()).then(|| alloc::format!("<pivotCaches xmlns=\"{}\">{out}</pivotCaches>", crate::write::MAIN)))
}
