//! The values of a chart, taken from the cells it names.
use alloc::{string::String, sync::Arc, vec::Vec};
use libsheet::{calc::Place, chart::{Chart, Kind, Title}, show, Formula, SheetId, Value, Workbook};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Series {
    pub name: String,
    /// `None` where a cell holds no number: a gap, never a zero
    pub values: Vec<Option<f64>>,
    /// Only for scatter charts
    pub across: Vec<Option<f64>>,
    pub colour: Option<u32>,
    /// Number format of the first cell
    pub format: Arc<str>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Data {
    pub title: Option<String>,
    pub series: Vec<Series>,
    pub categories: Vec<String>,
    /// Number format of the x values of a scatter chart
    pub across_format: Arc<str>,
    pub(crate) language: String,
    from_1904: bool,
}

impl Data {
    /// `sheet` is where the chart lies. Rows and columns that are hidden do not count.
    pub fn read(book: &Workbook, sheet: SheetId, chart: &Chart, language: &str) -> Data {
        let general: Arc<str> = "General".into();
        let mut data = Data { language: language.into(), from_1904: book.from_1904, across_format: general.clone(), ..Data::default() };
        let cells = |f: &Formula| f.tree().filter(|_| !f.frozen).map_or(Vec::new(), |tree| book.values(sheet, tree));
        let words = |f: &Formula| {
            let list: Vec<String> = cells(f).iter().map(|c| text(book, c, language)).filter(|t| !t.is_empty()).collect();
            list.join(" ")
        };
        let title = |title: &Title| match title {
            Title::Text(text) => text.clone(),
            Title::Cell(f) => words(f),
        };
        data.title = chart.title.as_ref().map(title).filter(|t| !t.is_empty());
        let scatter = matches!(chart.kind, Kind::Scatter { .. });
        for (nth, series) in chart.series.iter().enumerate() {
            let values = cells(&series.values);
            let format = values.iter().find(|c| matches!(c.1, Value::Number(_))).map_or(general.clone(), |c| format(book, c));
            let categories = series.categories.as_ref().map(cells).unwrap_or_default();
            // A hidden row takes the value and its name away
            let shown: Vec<bool> = values.iter().map(|c| seen(book, c)).collect();
            let keep = |n: usize| shown.get(n).copied().unwrap_or(true);
            let mut found = Series { name: series.name.as_ref().map(title).unwrap_or_default(), colour: series.colour.map(|c| c.rgb), format, ..Series::default() };
            found.values = values.iter().enumerate().filter(|(n, _)| keep(*n)).map(|(_, c)| number(&c.1)).collect();
            if scatter {
                if let Some(first) = categories.iter().find(|c| matches!(c.1, Value::Number(_))).filter(|_| nth == 0) {
                    data.across_format = self::format(book, first);
                }
                found.across = (0..values.len()).filter(|n| keep(*n)).enumerate().map(|(nth, n)| match categories.get(n) {
                    Some(c) => number(&c.1),
                    None if categories.is_empty() => Some(nth as f64 + 1.0),
                    None => None,
                }).collect();
            } else if data.categories.is_empty() {
                data.categories = categories.iter().enumerate().filter(|(n, _)| keep(*n)).map(|(_, c)| text(book, c, language)).collect();
            }
            data.series.push(found);
        }
        data
    }
    /// How many places there are along the axis.
    pub fn count(&self) -> usize {
        self.series.iter().map(|s| s.values.len()).max().unwrap_or(0)
    }
    /// The name of a place, or its number.
    pub fn category(&self, nth: usize) -> String {
        self.categories.get(nth).filter(|c| !c.is_empty() || !self.categories.iter().all(String::is_empty)).cloned().unwrap_or_else(|| alloc::format!("{}", nth + 1))
    }
    pub(crate) fn number(&self, value: f64, format: &str) -> String {
        let locale = libnumfmt::Locale::of(&self.language);
        libnumfmt::show(value, show::local_format(format, locale), locale, self.from_1904).text
    }
}

fn number(value: &Value) -> Option<f64> {
    if let Value::Number(n) = value { Some(*n).filter(|n| n.is_finite()) } else { None }
}
fn format(book: &Workbook, (place, _): &(Option<Place>, Value)) -> Arc<str> {
    let style = place.and_then(|(sheet, at)| Some(book.sheet(sheet)?.style(at)));
    style.map_or("General".into(), |id| book.styles.get(id).format.clone())
}
fn text(book: &Workbook, cell: &(Option<Place>, Value), language: &str) -> String {
    show::value(book, &cell.1, &format(book, cell), language).text
}
fn seen(book: &Workbook, (place, _): &(Option<Place>, Value)) -> bool {
    let Some((sheet, at)) = place else { return true };
    let Some(sheet) = book.sheet(*sheet) else { return true };
    !sheet.row(at.row).is_some_and(|r| r.hidden || r.filtered) && !sheet.column(at.column).is_some_and(|c| c.hidden)
}
