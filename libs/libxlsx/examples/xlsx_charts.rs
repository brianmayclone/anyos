//! Prints the charts of a file: `cargo run --example xlsx_charts -- FILE`
fn main() {
    let bytes = std::fs::read(std::env::args().nth(1).expect("a name")).expect("the file");
    let read = libxlsx::read(&bytes).expect("a workbook");
    for sheet in read.book.sheets() {
        for chart in &sheet.charts {
            println!("{} {:?}-{:?} {:?} {:?} {:?} {:?} labels {} more {}", chart.name, chart.first, chart.last, chart.kind, chart.stack, chart.title, chart.legend, chart.labels, chart.kept.as_ref().is_some_and(|kept| !kept.data.is_empty()));
            println!("  {:?}\n  {:?}", chart.across, chart.up);
            for one in &chart.series {
                println!("  {:?} {:?} {:?} {:?}", one.name, one.values.text(&read.book, libsheet::Grammar::XLSX), one.categories.as_ref().map(|c| c.text(&read.book, libsheet::Grammar::XLSX)), one.colour);
            }
        }
    }
}
