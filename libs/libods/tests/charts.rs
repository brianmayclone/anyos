//! Charts: new ones, those of the file, and changed ones.
use libsheet::{chart::{Axis, Chart, Corner, Kind, Legend, Series, Stack, Title}, formula, style::Colour, At, Grammar, StyleId, Value, Workbook};
use libods::{read, write, Kind as File};

fn charts() -> Workbook {
    let mut book = Workbook::new();
    let id = book.add_sheet("Umsatz & Co").unwrap();
    for (row, line) in [("Monat", "Nord", "Süd"), ("Jan", "3", "5"), ("Feb", "4", "2"), ("Mär", "6", "7"), ("Apr", "1", "9")].iter().enumerate() {
        for (column, text) in [line.0, line.1, line.2].iter().enumerate() {
            let value = text.parse().map_or_else(|_| Value::text(text), Value::Number);
            book.load_value(id, At::new(row as u32, column as u32), value, StyleId(0));
        }
    }
    let cells = |text: &str| formula::read_or_keep(&book, id, text, Grammar::XLSX);
    let series = |column: &str, colour| Series {
        name: Some(Title::Cell(cells(&format!("'Umsatz & Co'!${column}$1")))),
        values: cells(&format!("'Umsatz & Co'!${column}$2:${column}$5")),
        categories: Some(cells("'Umsatz & Co'!$A$2:$A$5")),
        colour,
    };
    let kinds = [
        (Kind::Columns, Stack::Beside), (Kind::Bars, Stack::Stacked), (Kind::Lines, Stack::Beside), (Kind::Areas, Stack::Full), (Kind::Pie, Stack::Beside),
        (Kind::Ring, Stack::Beside), (Kind::Scatter { lines: false }, Stack::Beside), (Kind::Scatter { lines: true }, Stack::Beside),
    ];
    let legends = [Legend::None, Legend::Right, Legend::Bottom, Legend::Top, Legend::Left];
    let all = kinds.into_iter().enumerate().map(|(place, (kind, stack))| {
        let place = place as u32;
        let axes = !matches!(kind, Kind::Pie | Kind::Ring);
        let axis = |up: bool| if axes {
            Axis { title: up.then(|| "Euro <1>".into()), least: up.then_some(0.0), most: up.then_some(12.5), format: up.then(|| "0.0".into()), grid: up, hidden: !up && place == 2 }
        } else {
            Axis::default()
        };
        Chart {
            name: format!("Chart {place}"),
            first: Corner { at: At::new(place * 15, 4), right: 9525, down: 19050 },
            last: Corner { at: At::new(place * 15 + 14, 10), right: 0, down: 9525 },
            kind,
            stack,
            title: match place % 3 {
                0 => Some(Title::Text("Two\nlines & more".into())),
                1 => Some(Title::Cell(cells("'Umsatz & Co'!$A$1"))),
                _ => None,
            },
            series: vec![series("B", Some(Colour::rgb(0xFF8800))), series("C", None)],
            across: axis(false),
            up: axis(true),
            legend: legends[place as usize % 5],
            labels: place % 2 == 0,
            kept: None,
        }
    }).collect();
    book.sheet_mut(id).unwrap().charts = all;
    book.loaded(false);
    book
}

fn text(chart: &Chart) -> String {
    format!("{:#?}", Chart { kept: None, ..chart.clone() })
}

fn same(one: &Workbook, other: &Workbook) {
    let (one, other) = (&one.sheets()[0].charts, &other.sheets()[0].charts);
    assert_eq!(one.len(), other.len());
    for (a, b) in one.iter().zip(other) {
        let (a, b) = (text(a), text(b));
        for (place, (left, right)) in a.lines().zip(b.lines()).enumerate() {
            assert_eq!(left, right, "line {place}, {}", a.lines().nth(1).unwrap());
        }
        assert_eq!(a.len(), b.len());
    }
}

#[test]
fn charts_survive() {
    let mut book = charts();
    // A series without a colour gets the one that it is shown with.
    let id = book.sheets()[0].id();
    book.sheet_mut(id).unwrap().charts.iter_mut().for_each(|chart| chart.series[1].colour = Some(Colour::rgb(0x112233)));
    let (bytes, losses) = write(&book, File::Ods).unwrap();
    assert_eq!(losses, []);
    if let Ok(name) = std::env::var("KEEP") {
        std::fs::write(name, &bytes).unwrap();
    }
    let again = read(&bytes).unwrap();
    assert_eq!(again.losses, []);
    same(&book, &again.book);
}

/// Charts with changed letters give a workbook or an error, never a panic.
#[test]
fn damaged_charts() {
    let (bytes, _) = write(&charts(), File::Ods).unwrap();
    let package = libopc::Package::open(bytes, &libopc::Limits::default()).unwrap();
    let names: Vec<String> = package.names().filter(|name| !name.ends_with('/') && !name.starts_with("META-INF") && *name != "mimetype").map(String::from).collect();
    let pieces = ["\"", "<", ">", "/", "0", "-1", "999999999999", "circle", ":", "", "&", "e9", "<chart:series>", "</chart:series>", "<chart:axis/>"];
    let mut seed = 5u32;
    let mut random = |most: usize| {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
        (seed >> 8) as usize % most
    };
    for _ in 0..600 {
        let broken = ["content.xml".into(), format!("Object {}/content.xml", 1 + random(8))];
        let mut to = libopc::Builder::odf("application/vnd.oasis.opendocument.spreadsheet", "1.3");
        for name in &names {
            let mut data = package.read(name).unwrap();
            if broken.contains(name) {
                for _ in 0..random(3) {
                    let start = random(data.len());
                    let end = (start + random(20)).min(data.len());
                    data.splice(start..end, pieces[random(pieces.len())].bytes());
                }
            }
            to.add(name, "text/xml", data);
        }
        if let Ok(read) = read(&to.finish().unwrap()) {
            write(&read.book, File::Ods).ok();
        }
    }
}
