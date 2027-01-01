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
        (Kind::Net { filled: false }, Stack::Beside), (Kind::Net { filled: true }, Stack::Beside),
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

/// A copied chart, in the same sheet and in another one, is a chart of its own.
#[test]
fn copies_are_their_own() {
    let (bytes, _) = write(&charts(), File::Xlsx).unwrap();
    let mut book = read(&bytes).unwrap().book;
    let first = book.sheets()[0].id();
    let other = book.add_sheet("Kopie").unwrap();
    let mut copies = book.sheets()[0].charts.clone();
    copies.iter_mut().for_each(|chart| (chart.first.at.row, chart.last.at.row) = (chart.first.at.row + 200, chart.last.at.row + 200));
    book.sheet_mut(other).unwrap().charts = copies.clone();
    book.sheet_mut(first).unwrap().charts.extend(copies);
    let mut wanted = book.clone();
    // Twice, so that the copies are originals once
    for _ in 0..2 {
        let (bytes, losses) = write(&book, File::Xlsx).unwrap();
        assert_eq!(losses, []);
        book = read(&bytes).unwrap().book;
        for (one, two) in wanted.sheets().iter().zip(book.sheets()) {
            assert_eq!(one.charts.iter().map(text).collect::<Vec<_>>(), two.charts.iter().map(text).collect::<Vec<_>>());
        }
    }
    // A change of the copy leaves the original as it is
    for book in [&mut wanted, &mut book] {
        book.sheet_mut(other).unwrap().charts[0].title = Some(Title::Text("Only here".into()));
    }
    let again = read(&write(&book, File::Xlsx).unwrap().0).unwrap().book;
    for (one, two) in wanted.sheets().iter().zip(again.sheets()) {
        assert_eq!(one.charts.iter().map(text).collect::<Vec<_>>(), two.charts.iter().map(text).collect::<Vec<_>>());
    }
}
/// The same picture file on two sheets, as Excel writes a logo. New charts beside it may not
/// take it away from one of them.
#[test]
fn a_shared_picture_stays_on_both_sheets() {
    let mut book = charts();
    let id = book.sheets()[0].id();
    let other = book.add_sheet("Zwei").unwrap();
    let all = core::mem::take(&mut book.sheet_mut(id).unwrap().charts);
    let (bytes, _) = write(&book, File::Xlsx).unwrap();
    let old = libopc::Package::open(bytes, &libopc::Limits::default()).unwrap();
    let mut to = libopc::Builder::opc();
    to.relate("", "officeDocument", &old.related("", "officeDocument").unwrap().unwrap());
    for name in old.names().filter(|name| !name.ends_with(".rels") && *name != "[Content_Types].xml" && !name.ends_with('/')) {
        let mut bytes = old.read(name).unwrap();
        let number = name.strip_prefix("xl/worksheets/sheet").and_then(|n| n.strip_suffix(".xml"));
        for link in old.relationships(name).unwrap() {
            assert_eq!(to.relate(name, &link.kind, &link.target), link.id);
        }
        if let Some(number) = number {
            let drawing = format!("xl/drawings/drawing{number}.xml");
            let link = to.relate(name, "drawing", &drawing);
            let xml = String::from_utf8(bytes).unwrap();
            bytes = xml.replace("</worksheet>", &format!("<drawing xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" r:id=\"{link}\"/></worksheet>")).into_bytes();
            let image = to.relate(&drawing, "image", "xl/media/image1.png");
            to.add(&drawing, "application/vnd.openxmlformats-officedocument.drawing+xml", LOGO.replace("LINK", &image).into_bytes());
        }
        to.add(name, old.content_type(name).unwrap(), bytes);
    }
    to.add("xl/media/image1.png", "image/png", b"\x89PNG logo".to_vec());
    let mut book = read(&to.finish().unwrap()).unwrap().book;
    for id in [id, other] {
        book.sheet_mut(id).unwrap().charts.push(all[0].clone());
    }
    let (bytes, losses) = write(&book, File::Xlsx).unwrap();
    assert_eq!(losses, []);
    let new = libopc::Package::open(bytes, &libopc::Limits::default()).unwrap();
    let drawings: Vec<_> = new.names().filter(|name| name.contains("drawing") && !name.contains("rels")).collect();
    assert_eq!(drawings.len(), 2);
    for name in drawings {
        let links = new.relationships(name).unwrap();
        let image = links.iter().find(|link| link.kind == "image").unwrap();
        assert_eq!(new.read(&image.target).unwrap(), b"\x89PNG logo");
        assert!(String::from_utf8(new.read(name).unwrap()).unwrap().contains(&format!("r:embed=\"{}\"", image.id)));
    }
}

const LOGO: &str = r#"<xdr:wsDr xmlns:xdr="http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><xdr:twoCellAnchor><xdr:from><xdr:col>1</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>2</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from><xdr:to><xdr:col>3</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>6</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:to><xdr:pic><xdr:nvPicPr><xdr:cNvPr id="2" name="Logo"/><xdr:cNvPicPr/></xdr:nvPicPr><xdr:blipFill><a:blip r:embed="LINK"/><a:stretch><a:fillRect/></a:stretch></xdr:blipFill><xdr:spPr><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></xdr:spPr></xdr:pic><xdr:clientData/></xdr:twoCellAnchor></xdr:wsDr>"#;
