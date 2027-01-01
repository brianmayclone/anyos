//! Pivot tables. Excel calculates them again when it opens the file, so the file only says
//! how; the results stand in the cells.
use super::{number, sheet::Common, LINKS, MAIN};
use crate::read::HOWS;
use alloc::{collections::BTreeSet, format, string::{String, ToString}, vec::Vec};
use libopc::xml::Writer;
use libsheet::{pivot::{How, Placed}, At, Loss, Sheet, Value};

const TYPE: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml";
/// Versions of Excel that can read it, 3 is Excel 2007
const VERSIONS: [(&str, &str); 3] = [("createdVersion", "3"), ("refreshedVersion", "3"), ("minRefreshableVersion", "3")];

pub fn write(sheet: &Sheet, part: &str, common: &mut Common) {
    for placed in &sheet.pivots {
        if one(sheet, placed, part, common).is_none() {
            common.losses.push(Loss { key: "pivotTable", sheet: Some(sheet.id()) });
        }
    }
}

fn plain(value: &Value) -> String {
    match value {
        Value::Empty => String::new(),
        Value::Number(n) => number(*n),
        Value::Text(text) => text.trim().into(),
        Value::Bool(on) => if *on { "TRUE" } else { "FALSE" }.into(),
        Value::Error(error) => error.code().into(),
    }
}

/// A name that none of the others has. Upper and lower case are the same.
fn own(name: String, taken: &mut BTreeSet<String>) -> String {
    let free = (1..).map(|n| if n == 1 { name.clone() } else { format!("{name}{n}") }).find(|n| !taken.contains(&n.to_lowercase())).unwrap_or_default();
    taken.insert(free.to_lowercase());
    free
}

/// `None`: Excel would refuse it, as a column without a title cannot be a field.
fn one(sheet: &Sheet, placed: &Placed, part: &str, common: &mut Common) -> Option<()> {
    let pivot = &placed.pivot;
    let (source, area) = (common.book.sheet(pivot.source.0)?, pivot.source.1);
    let mut taken = BTreeSet::new();
    let titles: Vec<String> = (area.first.column..=area.last.column).map(|column| plain(source.value(At::new(area.first.row, column)))).map(|title| (!title.is_empty()).then(|| own(title, &mut taken))).collect::<Option<_>>()?;
    let (id, cache) = (common.caches.1, common.fresh("pivotSource", "xml"));
    common.caches.1 += 1;

    let mut out = Writer::new();
    out.start("pivotCacheDefinition");
    out.attr("xmlns", MAIN);
    out.attr("xmlns:r", LINKS);
    out.attr("saveData", "0");
    out.attr("refreshOnLoad", "1");
    VERSIONS.iter().for_each(|(name, value)| out.attr(name, value));
    out.start("cacheSource");
    out.attr("type", "worksheet");
    out.empty("worksheetSource", &[("ref", &format!("{}:{}", area.first, area.last)), ("sheet", source.name())]);
    out.end();
    out.start("cacheFields");
    out.attr("count", &titles.len().to_string());
    for title in &titles {
        out.start("cacheField");
        out.attr("name", title);
        out.attr("numFmtId", "0");
        out.empty("sharedItems", &[]);
        out.end();
    }
    common.to.add(&cache, &format!("{TYPE}.pivotCacheDefinition+xml"), out.finish());
    common.caches.0.push((id, cache.clone()));

    let table = common.fresh("pivotTable", "xml");
    let first = placed.area.first;
    let name = if placed.name.is_empty() { format!("PivotTable{id}") } else { placed.name.clone() };
    let mut out = Writer::new();
    out.start("pivotTableDefinition");
    out.attr("xmlns", MAIN);
    for (name, value) in [("name", name.as_str()), ("cacheId", &id.to_string()), ("dataCaption", "Values"), ("createdVersion", "3"), ("updatedVersion", "3"), ("minRefreshableVersion", "3"), ("useAutoFormatting", "1"), ("compact", "0"), ("compactData", "0"), ("outline", "0"), ("outlineData", "0")] {
        out.attr(name, value);
    }
    let several = pivot.values.len() > 1;
    out.empty("location", &[
        ("ref", &format!("{first}:{}", placed.area.last)),
        ("firstHeaderRow", if pivot.columns.is_empty() && several { "0" } else { "1" }),
        ("firstDataRow", &pivot.titles().to_string()),
        ("firstDataCol", &pivot.rows.len().max(1).to_string()),
    ]);
    out.start("pivotFields");
    out.attr("count", &titles.len().to_string());
    for field in 0..titles.len() as u32 {
        out.start("pivotField");
        let inner = |list: &[u32]| list.last() == Some(&field);
        let axis = if pivot.rows.contains(&field) { Some(("axisRow", !inner(&pivot.rows))) } else { pivot.columns.contains(&field).then_some(("axisCol", false)) };
        if let Some((axis, _)) = axis {
            out.attr("axis", axis);
        }
        if pivot.values.iter().any(|v| v.0 == field) {
            out.attr("dataField", "1");
        }
        for name in ["compact", "outline", "showAll"] {
            out.attr(name, "0");
        }
        if let Some((_, totals)) = axis {
            if totals {
                out.start("items");
                out.attr("count", "1");
                out.empty("item", &[("t", "default")]);
                out.end();
            } else {
                out.attr("defaultSubtotal", "0");
            }
        }
        out.end();
    }
    out.end();
    let fields = |out: &mut Writer, name: &str, list: &mut dyn Iterator<Item = i64>| {
        let list: Vec<i64> = list.collect();
        if !list.is_empty() {
            out.start(name);
            out.attr("count", &list.len().to_string());
            list.iter().for_each(|x| out.empty("field", &[("x", &x.to_string())]));
            out.end();
        }
    };
    let items = |out: &mut Writer, name: &str| {
        out.start(name);
        out.attr("count", "1");
        out.empty("i", &[]);
        out.end();
    };
    fields(&mut out, "rowFields", &mut pivot.rows.iter().map(|f| i64::from(*f)));
    items(&mut out, "rowItems");
    fields(&mut out, "colFields", &mut pivot.columns.iter().map(|f| i64::from(*f)).chain(several.then_some(-2)));
    items(&mut out, "colItems");
    out.start("dataFields");
    out.attr("count", &pivot.values.len().to_string());
    for (n, (field, how)) in pivot.values.iter().enumerate() {
        let how = HOWS.iter().find(|h| h.1 == *how).map_or("sum", |h| h.0);
        let (row, column) = pivot.title_of(n);
        let shown = plain(sheet.value(At::new(first.row + row, first.column + column)));
        let title = if shown.is_empty() { format!("{how} {}", titles[*field as usize]) } else { shown };
        out.start("dataField");
        out.attr("name", &own(title, &mut taken));
        out.attr("fld", &field.to_string());
        if pivot.values[n].1 != How::Sum {
            out.attr("subtotal", how);
        }
        out.end();
    }
    out.end();
    out.empty("pivotTableStyleInfo", &[("name", "PivotStyleLight16"), ("showRowHeaders", "1"), ("showColHeaders", "1"), ("showRowStripes", "0"), ("showColStripes", "0"), ("showLastColumn", "1")]);
    common.to.add(&table, &format!("{TYPE}.pivotTable+xml"), out.finish());
    common.to.relate(&table, "pivotCacheDefinition", &cache);
    common.to.relate(part, "pivotTable", &table);
    Some(())
}
