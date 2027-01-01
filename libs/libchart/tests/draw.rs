//! Values from cells, round axes and shapes inside of the chart.
use libchart::{draw, suggest, Colours, Data, Measure, Scale, Shape};
use libsheet::{chart::{Axis, Chart, Corner, Kind, Legend, Series, Stack, Title}, formula, At, Grammar, SheetId, StyleId, Value, Workbook};

struct Half;
impl Measure for Half {
    fn width(&self, text: &str, size: f64, _: bool) -> f64 {
        text.chars().count() as f64 * size / 2.0
    }
}

fn book(rows: &[(&str, &[Option<f64>])]) -> (Workbook, SheetId) {
    let mut book = Workbook::new();
    let id = book.add_sheet("Data").unwrap();
    for (row, (name, values)) in rows.iter().enumerate() {
        book.load_value(id, At::new(row as u32 + 1, 0), Value::Text((*name).into()), StyleId(0));
        for (column, value) in values.iter().enumerate() {
            if let Some(v) = value {
                book.load_value(id, At::new(row as u32 + 1, column as u32 + 1), Value::Number(*v), StyleId(0));
            }
        }
    }
    (book, id)
}
fn chart(book: &Workbook, id: SheetId, kind: Kind, stack: Stack, columns: &[&str], rows: usize) -> Chart {
    let read = |text: String| formula::read(book, id, &text, Grammar::ENGLISH).unwrap();
    let end = rows + 1;
    Chart {
        name: "One".into(), first: Corner::default(), last: Corner::default(), kind, stack,
        title: Some(Title::Text("Title".into())),
        series: columns.iter().map(|c| Series { name: Some(Title::Text(format!("S{c}"))), values: read(format!("Data!${c}$2:${c}${end}")), categories: Some(read(format!("$A$2:$A${end}"))), colour: None }).collect(),
        across: Axis::default(), up: Axis { grid: true, ..Axis::default() }, legend: Legend::Bottom, labels: true, kept: None,
    }
}
/// Every shape lies in the chart, with a little room for the half of a point.
fn shapes(book: &Workbook, id: SheetId, chart: &Chart) -> Vec<Shape> {
    let data = Data::read(book, id, chart, "en");
    for size in [(480.0, 300.0), (120.0, 90.0), (30.0, 900.0), (3.0, 3.0)] {
        for shape in draw(chart, &data, size, 1.0, &Colours::LIGHT, &Half) {
            if let Shape::Fill { points, .. } = shape {
                assert!(points.iter().all(|p| p[0] >= -1.0 && p[1] >= -1.0 && p[0] <= size.0 + 1.0 && p[1] <= size.1 + 1.0), "{size:?} {:?} {points:?}", chart.kind);
            }
        }
    }
    draw(chart, &data, (480.0, 300.0), 1.0, &Colours::LIGHT, &Half)
}
fn texts(shapes: &[Shape]) -> Vec<&str> {
    shapes.iter().filter_map(|s| if let Shape::Text { text, .. } = s { Some(text.as_str()) } else { None }).collect()
}

#[test]
fn axes_have_round_numbers() {
    let scale = |low, high, zero| Scale::new(low, high, zero, None, None, 5).unwrap();
    assert_eq!(scale(0.0, 97.0, true).lines(), [0.0, 20.0, 40.0, 60.0, 80.0, 100.0]);
    assert_eq!(scale(-3.0, 4.0, true).lines(), [-4.0, -2.0, 0.0, 2.0, 4.0]);
    // Without a zero when all values are far from it
    assert_eq!(scale(990.0, 1010.0, false).lines(), [990.0, 995.0, 1000.0, 1005.0, 1010.0]);
    assert_eq!(scale(0.0, 0.3, true).lines(), [0.0, 0.1, 0.2, 0.3]);
    assert_eq!(scale(5.0, 5.0, false).lines().last(), Some(&5.0));
    assert_eq!(scale(0.0, 0.0, false).high, 1.0);
    assert_eq!(Scale::new(0.0, 90.0, true, Some(10.0), Some(50.0), 5).unwrap().lines(), [10.0, 20.0, 30.0, 40.0, 50.0]);
    // Nothing that ends, and nothing that is not a number
    assert!(Scale::new(-1e308, 1e308, true, None, None, 5).is_none());
    for (low, high) in [(1e300, 1.5e300), (1e-300, 2e-300), (-7.0, -6.9), (1e15, 1e15 + 1.0)] {
        if let Some(s) = Scale::new(low, high, false, None, None, 5) {
            assert!(s.low <= low && s.high >= high && s.lines().len() < 64, "{s:?}");
        }
    }
}

#[test]
fn a_bar_is_as_high_as_its_value() {
    let (book, id) = book(&[("Jan", &[Some(50.0)]), ("Feb", &[Some(100.0)]), ("Mar", &[None]), ("Apr", &[Some(-50.0)])]);
    let all = shapes(&book, id, &chart(&book, id, Kind::Columns, Stack::Beside, &["B"], 4));
    let heights: Vec<f64> = all.iter().filter_map(|s| match s {
        Shape::Fill { points, colour, .. } if *colour == Colours::LIGHT.series[0] => {
            let y = |f: fn(f64, f64) -> f64, s: f64| points.iter().map(|p| p[1]).fold(s, f);
            Some(y(f64::max, f64::MIN) - y(f64::min, f64::MAX))
        }
        _ => None,
    }).collect();
    // The first is the key of the legend; the empty cell has no bar
    assert_eq!(heights.len(), 4);
    assert!((heights[2] / heights[1] - 2.0).abs() < 0.01 && (heights[3] / heights[1] - 1.0).abs() < 0.01, "{heights:?}");
    let words = texts(&all);
    for word in ["Title", "SB", "Jan", "Mar", "-50", "100"] {
        assert!(words.contains(&word), "{word}: {words:?}");
    }
}

#[test]
fn hidden_rows_do_not_count() {
    let (mut book, id) = book(&[("a", &[Some(1.0)]), ("b", &[Some(2.0)]), ("c", &[Some(3.0)])]);
    book.sheet_mut(id).unwrap().row_mut(2).filtered = true;
    let chart = chart(&book, id, Kind::Lines, Stack::Beside, &["B"], 3);
    let data = Data::read(&book, id, &chart, "en");
    assert_eq!(data.series[0].values, [Some(1.0), Some(3.0)]);
    assert_eq!(data.categories, ["a", "c"]);
}

#[test]
fn piles_and_parts() {
    let (book, id) = book(&[("a", &[Some(1.0), Some(3.0)]), ("b", &[Some(2.0), Some(2.0)])]);
    let full = shapes(&book, id, &chart(&book, id, Kind::Columns, Stack::Full, &["B", "C"], 2));
    assert!(texts(&full).contains(&"100%"), "{:?}", texts(&full));
    let pie = shapes(&book, id, &chart(&book, id, Kind::Pie, Stack::Beside, &["B"], 2));
    assert!(texts(&pie).contains(&"33%") && texts(&pie).contains(&"67%"), "{:?}", texts(&pie));
}

#[test]
fn every_kind_with_every_table() {
    let many: Vec<(String, Vec<Option<f64>>)> = (0..5000).map(|n| (format!("Long name number {n}"), vec![Some((n as f64).sin()), (n % 7 > 0).then_some(1e9)])).collect();
    let many: Vec<(&str, &[Option<f64>])> = many.iter().map(|m| (m.0.as_str(), m.1.as_slice())).collect();
    let tables: [&[(&str, &[Option<f64>])]; 5] = [&[], &[("one", &[Some(0.0)])], &[("a", &[None, None]), ("b", &[None, Some(1.0)])], &[("a", &[Some(-1e308), Some(1e308)]), ("b", &[Some(1e308), None])], &many];
    for table in tables {
        let (book, id) = book(table);
        for kind in [Kind::Columns, Kind::Bars, Kind::Lines, Kind::Areas, Kind::Pie, Kind::Ring, Kind::Scatter { lines: true }, Kind::Scatter { lines: false }, Kind::Net { filled: false }, Kind::Net { filled: true }] {
            for stack in [Stack::Beside, Stack::Stacked, Stack::Full] {
                let mut chart = chart(&book, id, kind, stack, &["B", "C"], table.len().max(1));
                shapes(&book, id, &chart);
                chart.series.iter_mut().for_each(|s| s.categories = None);
                shapes(&book, id, &chart);
            }
        }
    }
}

#[test]
fn selected_cells_become_a_chart() {
    let mut book = Workbook::new();
    let id = book.add_sheet("My data").unwrap();
    let mut put = |rows: &[&[&str]]| {
        for (r, row) in rows.iter().enumerate() {
            for (c, text) in row.iter().enumerate() {
                let value = text.parse().map_or(if text.is_empty() { Value::Empty } else { Value::Text((*text).into()) }, Value::Number);
                book.load_value(id, At::new(r as u32, c as u32), value, StyleId(0));
            }
        }
        let all = |kind| {
            let sheet = book.sheet(id).unwrap();
            let chart = suggest(&book, sheet, libsheet::Area::all(), kind, Default::default())?;
            let write = |f: &libsheet::Formula| f.text(&book, Grammar::ENGLISH);
            let title = |t: &Title| match t { Title::Cell(f) => write(f), Title::Text(t) => t.clone() };
            Some(chart.series.iter().map(|s| format!("{} {} {}", s.name.as_ref().map_or("-".into(), title), write(&s.values), s.categories.as_ref().map_or("-".into(), write))).collect::<Vec<_>>())
        };
        (all(Kind::Columns), all(Kind::Scatter { lines: false }))
    };
    let s = |list: &[&str]| Some(list.iter().map(|t| t.replace('@', "'My data'!")).collect::<Vec<_>>());
    assert_eq!(put(&[&["Month", "Rent", "Food"], &["Jan", "1", "2"], &["Feb", "3", "4"], &["Mar", "3", "4"]]).0, s(&["@$B$1 @$B$2:$B$4 @$A$2:$A$4", "@$C$1 @$C$2:$C$4 @$A$2:$A$4"]));
    // More columns than rows, with years above
    assert_eq!(put(&[&["", "2024", "2025", "2026"], &["Rent", "1", "2", "3"], &["Food", "3", "4", "5"], &["", "", "", ""]]).0, s(&["@$A$2 @$B$2:$D$2 @$B$1:$D$1", "@$A$3 @$B$3:$D$3 @$B$1:$D$1"]));
    let numbers = put(&[&["1", "5", "", ""], &["2", "6", "", ""], &["3", "7", "", ""]]);
    assert_eq!(numbers.0, s(&["- @$A$1:$A$3 -", "- @$B$1:$B$3 -"]));
    assert_eq!(numbers.1, s(&["- @$B$1:$B$3 @$A$1:$A$3"]));
    assert_eq!(put(&[&["a", "b", "", ""], &["c", "", "", ""], &["", "", "", ""]]).0, None);
}

/// The line of a net goes around and through the places of its values, and stops at a gap.
#[test]
fn a_net_goes_around() {
    let net = |last: Option<f64>| {
        let (book, id) = book(&[("up", &[Some(10.0)]), ("right", &[Some(5.0)]), ("down", &[Some(10.0)]), ("left", &[last])]);
        let mut chart = chart(&book, id, Kind::Net { filled: false }, Stack::Beside, &["B"], 4);
        (chart.legend, chart.title, chart.labels) = (Legend::None, None, false);
        let all = draw(&chart, &Data::read(&book, id, &chart, "en"), (300.0, 300.0), 1.0, &Colours::LIGHT, &Half);
        let quads: Vec<Vec<[f64; 2]>> = all.iter().filter_map(|s| match s {
            Shape::Fill { points, colour, .. } if *colour == Colours::LIGHT.series[0] && points.len() == 4 => Some(points.clone()),
            _ => None,
        }).collect();
        let dots: Vec<[f64; 2]> = all.iter().filter_map(|s| match s {
            Shape::Fill { points, colour, .. } if *colour == Colours::LIGHT.series[0] && points.len() == 20 => Some([0, 1].map(|n| points.iter().map(|p| p[n]).sum::<f64>() / 20.0)),
            _ => None,
        }).collect();
        assert!(["up", "right", "down"].iter().all(|w| texts(&all).contains(w)) && texts(&all).contains(&"10"), "{:?}", texts(&all));
        (quads.len(), dots)
    };
    let (lines, dots) = net(Some(10.0));
    // The first line is there twice, for a round corner
    assert_eq!((lines, dots.len()), (5, 4));
    let far = |p: [f64; 2]| ((p[0] - 150.0).powi(2) + (p[1] - 150.0).powi(2)).sqrt();
    assert!(dots[0][1] < 150.0 && dots[1][0] > 150.0 && dots[2][1] > 150.0 && dots[3][0] < 150.0);
    assert!((far(dots[0]) - 2.0 * far(dots[1])).abs() < 0.1 && (far(dots[0]) - far(dots[3])).abs() < 0.1);
    let (lines, dots) = net(None);
    assert_eq!((lines, dots.len()), (2, 3));
}
