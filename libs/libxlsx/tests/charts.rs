//! Charts: new ones, those of the file, and changed ones.
use libsheet::{chart::{Axis, Chart, Corner, Kind, Legend, Series, Stack, Title}, formula, style::Colour, At, Grammar, Loss, StyleId, Value, Workbook};
use libxlsx::{read, write, Kind as File};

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
            first: Corner { at: At::new(place * 15, 4), right: 100, down: 200 },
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

fn part(bytes: &[u8], name: &str) -> Option<Vec<u8>> {
    libopc::Package::open(bytes.to_vec(), &libopc::Limits::default()).unwrap().read(name).ok()
}

#[test]
fn new_ones_survive() {
    let book = charts();
    let (bytes, losses) = write(&book, File::Xlsx).unwrap();
    assert_eq!(losses, []);
    if let Ok(name) = std::env::var("KEEP") {
        std::fs::write(name, &bytes).unwrap();
    }
    let again = read(&bytes).unwrap();
    assert_eq!(again.losses, []);
    same(&book, &again.book);
    // Unchanged, so the parts of the file stay
    let (second, losses) = write(&again.book, File::Xlsx).unwrap();
    assert_eq!(losses, []);
    same(&book, &read(&second).unwrap().book);
    assert_eq!(part(&bytes, "xl/anycal/chart3.xml"), part(&second, "xl/anycal/chart3.xml"));
}

#[test]
fn changed_moved_copied_and_deleted() {
    let (bytes, _) = write(&charts(), File::Xlsx).unwrap();
    let mut book = read(&bytes).unwrap().book;
    let id = book.sheets()[0].id();
    let charts = &mut book.sheet_mut(id).unwrap().charts;
    charts[0].title = Some(Title::Text("New".into()));
    charts[1].first.at.row += 3;
    charts.remove(4);
    let copy = charts[2].clone();
    charts.push(copy);
    // Twice, so that names of the first round do not get in the way
    for _ in 0..2 {
        let (bytes, losses) = write(&book, File::Xlsx).unwrap();
        assert_eq!(losses, []);
        let again = read(&bytes).unwrap().book;
        same(&book, &again);
        book = again;
        let charts = &mut book.sheet_mut(id).unwrap().charts;
        charts[2].labels ^= true;
    }
    book.sheet_mut(id).unwrap().charts.clear();
    let (bytes, _) = write(&book, File::Xlsx).unwrap();
    assert!(read(&bytes).unwrap().book.sheets()[0].charts.is_empty());
}

#[test]
fn special_looks_stay_until_the_chart_changes() {
    let (bytes, _) = write(&charts(), File::Xlsx).unwrap();
    let package = libopc::Package::open(bytes, &libopc::Limits::default()).unwrap();
    let mut to = libopc::Builder::opc();
    let names: Vec<String> = package.names().filter(|name| !name.contains("_rels") && !name.starts_with('[')).map(String::from).collect();
    for name in &names {
        let mut data = package.read(name).unwrap();
        if name == "xl/anycal/chart1.xml" {
            let xml = String::from_utf8(data).unwrap();
            data = xml.replacen("<c:plotArea>", "<c:view3D/><c:plotArea>", 1).into_bytes();
        }
        to.add(name, package.content_type(name).unwrap(), data);
        for link in package.relationships(name).unwrap() {
            to.relate(name, &link.uri, &link.target);
        }
    }
    to.relate("", "officeDocument", "xl/workbook.xml");
    let mut book = read(&to.finish().unwrap()).unwrap().book;
    let id = book.sheets()[0].id();
    let (bytes, losses) = write(&book, File::Xlsx).unwrap();
    assert_eq!(losses, []);
    assert!(String::from_utf8(part(&bytes, "xl/anycal/chart1.xml").unwrap()).unwrap().contains("view3D"));
    book.sheet_mut(id).unwrap().charts[1].labels = true;
    assert_eq!(write(&book, File::Xlsx).unwrap().1, []);
    book.sheet_mut(id).unwrap().charts[0].labels = false;
    assert_eq!(write(&book, File::Xlsx).unwrap().1, [Loss { key: "part", sheet: Some(id) }]);
}

/// Charts with changed letters give a workbook or an error, never a panic.
#[test]
fn damaged_charts() {
    let (bytes, _) = write(&charts(), File::Xlsx).unwrap();
    std::thread::scope(|scope| {
        for seed in 0..4 {
            let bytes = &bytes;
            scope.spawn(move || damaged(bytes, seed));
        }
    });
}

fn damaged(bytes: &[u8], mut seed: u32) {
    let mut random = |most: usize| {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
        (seed >> 8) as usize % most
    };
    let package = libopc::Package::open(bytes.to_vec(), &libopc::Limits::default()).unwrap();
    let names: Vec<String> = package.names().filter(|name| !name.contains("_rels") && !name.starts_with('[')).map(String::from).collect();
    let pieces = ["\"", "<", ">", "/", "0", "-1", "999999999999", "bar", ":", "", "&", "e9", "<c:ser>", "</c:ser>", "<c:valAx/>"];
    for _ in 0..400 {
        let broken = ["xl/anycal/drawing1.xml".into(), format!("xl/anycal/chart{}.xml", 1 + random(8))];
        let mut to = libopc::Builder::opc();
        for name in &names {
            let mut data = package.read(name).unwrap();
            if broken.contains(name) {
                for _ in 0..random(4) {
                    let start = random(data.len());
                    let end = (start + random(20)).min(data.len());
                    data.splice(start..end, pieces[random(pieces.len())].bytes());
                }
            }
            to.add(name, package.content_type(name).unwrap(), data);
            for link in package.relationships(name).unwrap() {
                to.relate(name, &link.uri, &link.target);
            }
        }
        to.relate("", "officeDocument", "xl/workbook.xml");
        if let Ok(mut read) = read(&to.finish().unwrap()) {
            let id = read.book.sheets()[0].id();
            read.book.sheet_mut(id).unwrap().charts.iter_mut().take(2).for_each(|chart| chart.labels ^= true);
            write(&read.book, File::Xlsx).ok();
        }
    }
}
