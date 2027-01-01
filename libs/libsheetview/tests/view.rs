//! Places, the pointer, the keys and the picture of a sheet.
use libsheet::{place::{COLUMNS, ROWS}, sheet::Column, Area, At, SheetId, StyleId, Value, Workbook};
use libsheetview::{paint, paint::Shown, view::Hit, Colours, Extras, Face, Frame, Letters, Selection, Source, View, Way};

/// Every letter is a filled box, half as wide as the font is high.
struct Boxes;
impl Letters for Boxes {
    fn width(&self, face: Face, text: &str) -> i32 {
        text.chars().count() as i32 * face.size as i32 / 200
    }
    fn height(&self, face: Face) -> i32 {
        face.size as i32 * 12 / 1000
    }
    fn ascent(&self, face: Face) -> i32 {
        face.size as i32 / 100
    }
    fn draw(&self, pixels: &mut [u32], size: (u32, u32), at: (i32, i32), colour: u32, face: Face, text: &str) {
        for y in at.1.max(0)..(at.1 + self.height(face)).min(size.1 as i32) {
            for x in at.0.max(0)..(at.0 + self.width(face, text)).min(size.0 as i32) {
                pixels[y as usize * size.0 as usize + x as usize] = colour;
            }
        }
    }
}

struct Words<'a>(&'a libsheet::Sheet);
impl Source for Words<'_> {
    fn shown(&self, at: At) -> Shown {
        match self.0.value(at) {
            Value::Text(text) => Shown { text: text.to_string(), ..Shown::default() },
            Value::Number(n) => Shown { text: n.to_string(), number: true, ..Shown::default() },
            _ => Shown::default(),
        }
    }
}

fn book() -> (Workbook, SheetId) {
    let mut book = Workbook::new();
    let id = book.add_sheet("One").unwrap();
    (book, id)
}
fn put(book: &mut Workbook, id: SheetId, at: &str, value: Value) {
    book.load_value(id, At::parse(at).unwrap(), value, StyleId(0));
}
fn at(text: &str) -> At {
    At::parse(text).unwrap()
}
fn view(book: &Workbook, percent: u32) -> View {
    let mut view = View::new(&book.sheets()[0], &book.styles, percent, true, &Boxes);
    view.size = (800, 600);
    view.fit_head(&Boxes);
    view
}

#[test]
fn every_place_leads_back_to_its_cell() {
    let (mut book, id) = book();
    let sheet = book.sheet_mut(id).unwrap();
    sheet.columns.insert(1, Column { width: Some(1_200_000), ..Column::default() });
    sheet.columns.insert(3, Column { hidden: true, ..Column::default() });
    sheet.row_mut(4).height = Some(400_000);
    sheet.row_mut(6).hidden = true;
    for frozen in [(0, 0), (2, 1), (0, 3), (5, 0)] {
        book.sheet_mut(id).unwrap().frozen = frozen;
        for percent in [100, 150, 200, 75] {
            let mut view = view(&book, percent);
            for scroll in [(0, 0), (37, 0), (500, 12_345), view.furthest()] {
                view.scroll = scroll;
                let mut seen = 0;
                for part in view.parts() {
                    for at in part.area.cells() {
                        let b = view.place(Area::cell(at)).common(&part.clip);
                        if b.is_empty() {
                            continue;
                        }
                        seen += 1;
                        for (x, y) in [(b.left, b.top), (b.right - 1, b.bottom - 1)] {
                            assert_eq!(view.cell_at(x, y), at, "{frozen:?} {percent} {scroll:?} {at}");
                        }
                    }
                }
                assert!(seen > 20);
            }
        }
    }
}

#[test]
fn the_last_cell_can_be_reached() {
    let (book, _) = book();
    let mut view = view(&book, 200);
    let last = At::new(ROWS - 1, COLUMNS - 1);
    view.scroll = view.reveal(last);
    assert_eq!(view.scroll, view.furthest());
    view.fit_head(&Boxes);
    assert_eq!(view.cell_at(799, 599), last);
    view.scroll = view.reveal(at("A1"));
    assert_eq!(view.scroll, (0, 0));
}

#[test]
fn edges_and_handle() {
    let (mut book, id) = book();
    book.sheet_mut(id).unwrap().columns.insert(2, Column { hidden: true, ..Column::default() });
    let view = view(&book, 100);
    let b = view.place(Area::cell(at("B1")));
    assert_eq!(view.hit(3, 3, None), Hit::All);
    assert_eq!(view.hit((b.left + b.right) / 2, 3, None), Hit::Column(1));
    assert_eq!(view.hit(b.right - 1, 3, None), Hit::ColumnEdge(1));
    // Behind it the hidden column C can be pulled open
    assert_eq!(view.hit(b.right + 1, 3, None), Hit::ColumnEdge(2));
    assert_eq!(view.hit(b.left + 1, 3, None), Hit::ColumnEdge(0));
    let row = view.place(Area::cell(at("A5")));
    assert_eq!(view.hit(3, row.bottom - 1, None), Hit::RowEdge(4));
    assert_eq!(view.hit(3, (row.top + row.bottom) / 2, None), Hit::Row(4));
    let selected = Area::parse("B2:D4").unwrap();
    let h = view.handle(selected);
    assert_eq!(view.hit(h.left + 1, h.top + 1, Some(selected)), Hit::Handle);
    assert_eq!(view.hit(h.left - 12, h.top - 8, Some(selected)), Hit::Cell(at("D4")));
}

#[test]
fn keys_move_the_selection() {
    let (mut book, id) = book();
    for cell in ["A1", "A2", "A3", "A6", "C1"] {
        put(&mut book, id, cell, Value::Number(1.0));
    }
    book.sheet_mut(id).unwrap().merged.push(Area::parse("B8:C9").unwrap());
    book.sheet_mut(id).unwrap().row_mut(3).hidden = true;
    let view = view(&book, 100);
    let sheet = &book.sheets()[0];
    let step = |s: &mut Selection, way, far, stretch| s.step(sheet, &view.across, &view.down, way, far, stretch);
    let mut s = Selection::cell(at("A1"));
    step(&mut s, Way::Down, true, false);
    assert_eq!(s.active, at("A3"));
    step(&mut s, Way::Down, false, false);
    assert_eq!(s.active, at("A5"), "over the hidden row");
    step(&mut s, Way::Down, true, false);
    assert_eq!(s.active, at("A6"));
    step(&mut s, Way::Down, true, false);
    assert_eq!(s.active.row, ROWS - 1);
    step(&mut s, Way::Up, true, false);
    assert_eq!(s.active, at("A6"));
    s = Selection::cell(at("A1"));
    step(&mut s, Way::Up, false, false);
    step(&mut s, Way::Right, true, true);
    assert_eq!((s.active, s.last()), (at("A1"), Area::parse("A1:C1").unwrap()));
    step(&mut s, Way::Down, false, true);
    step(&mut s, Way::Left, false, true);
    assert_eq!(s.last(), Area::parse("A1:B2").unwrap());
    // Merged cells are one
    s = Selection::cell(at("B7"));
    step(&mut s, Way::Down, false, false);
    assert_eq!(s.last(), Area::parse("B8:C9").unwrap());
    assert!(s.is_single(sheet));
    step(&mut s, Way::Down, false, false);
    assert_eq!(s.active, at("B10"));
    s = Selection::cell(at("A7"));
    s.stretch(sheet, at("B8"));
    assert_eq!(s.last(), Area::parse("A7:C9").unwrap());
    let mut round = Vec::new();
    for _ in 0..6 {
        round.push(s.next_inside(sheet, true, false).unwrap().to_string());
    }
    assert_eq!(round, ["B7", "C7", "A8", "B8", "A9", "A7"]);
    assert_eq!(s.next_inside(sheet, true, true), Some(at("A9")));
}

const COLOURS: Colours = Colours { paper: 0xffffff, ink: 0x000000, quiet: 0x777777, grid: 0xdddddd, head: 0xeeeeee, head_chosen: 0xcccccc, accent: 0x0060ff };

fn picture(book: &Workbook, view: &View, extras: &Extras) -> Vec<u32> {
    let mut pixels = vec![0; 800 * 600];
    let sheet = &book.sheets()[0];
    paint(&mut Frame::new(&mut pixels, 800, 600, &Boxes), view, sheet, &book.styles, &Words(sheet), &COLOURS, extras);
    pixels
}
fn ink(pixels: &[u32], b: libsheetview::Box2) -> usize {
    let mut found = 0;
    for y in b.top.max(0)..b.bottom.min(600) {
        for x in b.left.max(0)..b.right.min(800) {
            found += (pixels[(y * 800 + x) as usize] == 0xff00_0000) as usize;
        }
    }
    found
}

#[test]
fn long_texts_reach_over_empty_cells_only() {
    let (mut book, id) = book();
    let long = Value::text("a text that is much longer than its cell");
    put(&mut book, id, "A1", long.clone());
    put(&mut book, id, "A2", long.clone());
    put(&mut book, id, "B2", Value::text("x"));
    put(&mut book, id, "A3", Value::Number(123_456_789_012.0));
    let mut view = view(&book, 100);
    let pixels = picture(&book, &view, &Extras::default());
    let cell = |view: &View, name| view.place(Area::cell(at(name)));
    assert!(ink(&pixels, cell(&view, "C1")) > 100);
    assert_eq!(ink(&pixels, cell(&view, "C2")), 0);
    assert_eq!(ink(&pixels, cell(&view, "B3")), 0);
    assert!(ink(&pixels, cell(&view, "A3")) > 50);
    // The grid does not go through the text, but through the row below it
    let line = |name| {
        let b = cell(&view, name);
        pixels[(b.top * 800 + b.right - 1) as usize]
    };
    assert_eq!((line("A1"), line("A3")), (0xffff_ffff, 0xffdd_dddd));
    // Column A is out of the window, its text still reaches into it
    view.scroll.0 = view.across.size(0) as i64;
    let pixels = picture(&book, &view, &Extras::default());
    assert!(ink(&pixels, cell(&view, "B1")) > 100);
    // Nothing of a cell is painted over the headings
    assert!(ink(&pixels, libsheetview::Box2::new(0, view.head.1, view.head.0, view.head.1 + 20)) <= 200);
}

#[test]
fn painting_everything_does_no_harm() {
    let (mut book, id) = book();
    for n in 0..40 {
        book.load_value(id, At::new(n, n % 7), Value::text("some words\nin lines"), StyleId(0));
    }
    let wrapped = book.styles.changed(StyleId(0), |s| s.align.wrap = true);
    book.sheet_mut(id).unwrap().cell_mut(at("A1")).style = wrapped;
    let sheet = book.sheet_mut(id).unwrap();
    sheet.merged = vec![Area::parse("B2:D5").unwrap(), Area::parse("A9:A300").unwrap()];
    sheet.filter = Some(libsheet::sheet::Filter { area: Area::parse("A1:F9").unwrap(), tests: Default::default() });
    let mut selection = Selection::area(Area::parse("A:B").unwrap());
    selection.areas.insert(0, Area::parse("3:9").unwrap());
    let extras = Extras { selection: Some(selection), copied: Some(Area::all()), named: vec![(Area::parse("C:C").unwrap(), 0xff0000)], filling: Some(Area::parse("A1:Z99").unwrap()), written: Some(at("A1")), guide: Some((true, 90)), ..Extras::default() };
    for frozen in [(0, 0), (3, 2), (2000, 2000)] {
        book.sheet_mut(id).unwrap().frozen = frozen;
        for percent in [10, 100, 400] {
            let mut view = view(&book, percent);
            for scroll in [(0, 0), (90, 777), view.furthest()] {
                view.scroll = scroll;
                picture(&book, &view, &extras);
            }
            for size in [(1, 1), (30, 700), (0, 0)] {
                view.size = size;
                view.parts();
                view.hit(5, 5, Some(Area::all()));
            }
        }
    }
}

#[test]
fn a_wrapped_text_makes_its_row_higher() {
    let (mut book, id) = book();
    put(&mut book, id, "A2", Value::text("one two three four five six seven eight"));
    let usual = view(&book, 100).down.size(1);
    let wrapped = book.styles.changed(StyleId(0), |s| s.align.wrap = true);
    book.sheet_mut(id).unwrap().cell_mut(at("A2")).style = wrapped;
    assert!(view(&book, 100).down.size(1) > 2 * usual);
}

#[test]
fn a_chart_lies_over_the_cells_and_can_be_found() {
    use libsheet::chart::{Axis, Chart, Corner, Kind, Legend, Series, Stack};
    let (mut book, id) = book();
    for (row, n) in [3.0, 5.0, 4.0].into_iter().enumerate() {
        book.load_value(id, At::new(row as u32, 0), Value::Number(n), StyleId(0));
    }
    let values = libsheet::formula::read(&book, id, "A1:A3", libsheet::Grammar::ENGLISH).unwrap();
    let corner = |place: &str| Corner { at: at(place), right: 9525 * 5, down: 9525 * 5 };
    let chart = Chart {
        name: String::new(), first: corner("C3"), last: corner("H18"), kind: Kind::Columns, stack: Stack::Beside, title: None,
        series: vec![Series { name: None, values, categories: None, colour: None }], across: Axis::default(), up: Axis::default(), legend: Legend::None, labels: false, kept: None,
    };
    let data = std::sync::Arc::new(vec![libsheetview::libchart::Data::read(&book, id, &chart, "en")]);
    book.sheet_mut(id).unwrap().charts.push(chart);
    book.sheet_mut(id).unwrap().frozen = (1, 0);
    let mut view = view(&book, 100);
    let sheet = book.sheet(id).unwrap();
    let b = view.place(Area::parse("C3:H18").unwrap());
    let (n, grip, place) = view.chart_at(sheet, b.left + 60, b.top + 60, None).unwrap();
    assert_eq!((n, grip, place.left, place.top), (0, libsheetview::Grip::Inside, b.left + 5, b.top + 5));
    assert!(view.chart_at(sheet, b.left + 2, b.top + 2, None).is_none());
    assert_eq!(view.chart_at(sheet, b.left + 5, b.top + 5, Some(0)).unwrap().1, libsheetview::Grip::Corner { right: false, bottom: false });
    // The corner under a place is the same place again
    let again = view.corner(place.left, place.top);
    assert_eq!((again.at, view.pixels(again.right)), (at("C3"), 5));

    // At the edge of the sheet it stops and keeps its size
    let chart = &sheet.charts[0];
    let part = view.parts().pop().unwrap();
    for by in [(-2000, -2000), (-2000, 30), (40, -2000), (-10, -10)] {
        let (first, last) = view.pulled(chart, [by.0, by.1, by.0, by.1]);
        let b = view.chart(&Chart { first, last, ..chart.clone() }, &part);
        assert!((b.width() - place.width()).abs() <= 1 && (b.height() - place.height()).abs() <= 1, "{by:?} {b:?} {place:?}");
    }

    let mut pixels = vec![0u32; 800 * 600];
    let extras = Extras { charts: data, chart: Some((0, None)), ..Extras::default() };
    let colours = Colours { paper: 0xffffffff, ink: 0xff000000, quiet: 0xff777777, grid: 0xffdddddd, head: 0xffeeeeee, head_chosen: 0xffccccff, accent: 0xff0066ff };
    paint(&mut Frame::new(&mut pixels, 800, 600, &Boxes), &view, sheet, &book.styles, &Words(sheet), &colours, &extras);
    let bars = pixels.iter().filter(|p| **p == 0xff25_7de0).count();
    assert!(bars > 2000, "{bars}");
    // Scrolled under the frozen row
    view.scroll = (0, 60);
    assert_eq!(view.chart_at(sheet, b.left + 60, b.top + 60, None).unwrap().2.top, place.top - 60);
}

#[test]
fn outlines_have_smooth_edges() {
    let mut pixels = vec![0xff00_0000u32; 20 * 20];
    let mut frame = Frame::new(&mut pixels, 20, 20, &Boxes);
    let all = frame.all();
    frame.polygon(&[[2.5, 2.0], [10.0, 2.0], [10.0, 10.5], [2.5, 10.5]], all, 0xffffff, 255);
    // Far away, and nothing at all
    frame.polygon(&[[-1e12, 15.0], [1e12, 15.0], [1e12, 16.0]], all, 0xffffff, 255);
    frame.polygon(&[[f64::NAN, 1.0], [3.0, f64::INFINITY], [3.0, 4.0]], all, 0xffffff, 255);
    let grey = |x: usize, y: usize| pixels[y * 20 + x] & 255;
    assert_eq!((grey(5, 5), grey(2, 5), grey(5, 10), grey(1, 5), grey(10, 5)), (255, 128, 128, 0, 0));
}

#[test]
fn scrolled_cells_do_not_show_on_frozen_ones() {
    let (mut book, id) = book();
    for (cell, text) in [("B1", "a text that is very long and reaches far to the right"), ("B2", "b"), ("C3", "c")] {
        put(&mut book, id, cell, Value::Text(text.into()));
    }
    let sheet = book.sheet_mut(id).unwrap();
    sheet.frozen = (0, 1);
    sheet.grid = false;
    let mut view = view(&book, 100);
    let frozen = libsheetview::Box2::new(view.head.0, view.head.1, view.frozen_end().0 - 1, view.size.1);
    let extras = Extras { selection: Some(Selection::cell(at("B2"))), named: vec![(Area::parse("B3:C3").unwrap(), 0xff0000)], copied: Area::parse("B5:C6"), filling: Area::parse("B7:B8"), ..Extras::default() };
    // B is half and then wholly under A
    for scroll in [30, 60, 90] {
        view.scroll = (scroll, 0);
        let painted = picture(&book, &view, &extras);
        assert_eq!(ink(&painted, frozen), 0, "{scroll}");
        let plain = picture(&book, &view, &Extras::default());
        let same = |x: i32, y: i32| painted[(y * 800 + x) as usize] == plain[(y * 800 + x) as usize];
        assert!((frozen.top..600).all(|y| (frozen.left..frozen.right).all(|x| same(x, y))), "{scroll}");
    }
}

#[test]
fn a_number_shrinks_a_little_before_it_disappears() {
    let (mut book, id) = book();
    put(&mut book, id, "A1", Value::Number(123_456.0));
    let texts = |book: &mut Workbook, width: u32| {
        book.sheet_mut(id).unwrap().columns.insert(0, Column { width: Some(width), ..Column::default() });
        let mut view = view(book, 100);
        view.head = (0, 0);
        let mut frame = Frame::recorder(800, 600, &Boxes);
        paint(&mut frame, &view, &book.sheets()[0], &book.styles, &Words(&book.sheets()[0]), &COLOURS, &Extras::default());
        frame.recorded().iter().filter_map(|op| match op { libsheetview::Op::Text { text, size, .. } => Some((text.clone(), *size)), _ => None }).collect::<Vec<_>>()
    };
    // Six letters are 44 pixels wide, a pixel is 9525 EMU, and there is a margin
    let (wide, less, narrow) = (texts(&mut book, 700_000), texts(&mut book, 430_000), texts(&mut book, 300_000));
    assert_eq!((wide[0].0.as_str(), less[0].0.as_str()), ("123456", "123456"));
    assert!(less[0].1 < wide[0].1 && less[0].1 > wide[0].1 * 0.8, "{less:?} {wide:?}");
    assert!(narrow[0].0.starts_with('#'), "{narrow:?}");
    // The decimals go first, and what is left may shrink too
    put(&mut book, id, "A1", Value::Number(123_456.78));
    let less = texts(&mut book, 430_000);
    assert_eq!(less[0].0, "123457");
    assert!(less[0].1 < wide[0].1, "{less:?}");
    assert!(texts(&mut book, 300_000)[0].0.starts_with('#'));
}

#[test]
fn pictures_lie_on_the_cells() {
    use libsheet::{chart::Corner, picture::Picture};
    use libsheetview::Bitmap;
    let (mut book, id) = book();
    let corner = |row, column| Corner { at: At::new(row, column), right: 0, down: 0 };
    let sheet = book.sheet_mut(id).unwrap();
    sheet.grid = false;
    let one = Picture { name: String::new(), first: corner(1, 1), last: corner(5, 3), stays: Default::default(), crop: [0; 4], data: (*b"x").into(), kept: None };
    sheet.pictures = vec![one.clone(), Picture { first: corner(7, 1), last: corner(11, 3), crop: [50_000, 0, 0, 0], ..one.clone() }, Picture { first: corner(13, 1), last: corner(17, 3), ..one }];
    let view = view(&book, 100);
    // Left red, right clear
    let bitmap = std::sync::Arc::new(Bitmap { width: 400, height: 400, pixels: (0..160_000).map(|n| if n % 400 < 200 { 0xffff_0000 } else { 0x0000_ff00 }).collect() }.reduced(100));
    assert_eq!((bitmap.width, bitmap.pixels[0], bitmap.pixels[99]), (100, 0xffff_0000, 0));
    let extras = Extras { pictures: vec![Some(bitmap.clone()), Some(bitmap), None].into(), ..Extras::default() };
    let (with, without) = (picture(&book, &view, &extras), { book.sheet_mut(id).unwrap().pictures.clear(); picture(&book, &view, &Extras::default()) });
    let spot = |cell: &str, part: i32| { let b = view.place(Area::parse(cell).unwrap()); ((b.top + b.height() / 2) * 800 + b.left + b.width() * part / 8) as usize };
    assert_eq!((with[spot("B3", 1)], with[spot("B3", 7)]), (0xffff_0000, 0xffff_0000));
    assert_eq!(with[spot("C3", 4)], without[spot("C3", 4)], "clear");
    assert_eq!(with[spot("B9", 4)], without[spot("B9", 4)], "the red half is cut off");
    // Nothing of what was cut off shines through at the edge
    let b = view.place(Area::parse("B9").unwrap());
    let edge = (b.top * 800 + b.left) as usize;
    assert_eq!(with[edge], without[edge]);
    assert_ne!(with[spot("B15", 4)], without[spot("B15", 4)], "an empty frame");
    assert_eq!(with[spot("B20", 4)], without[spot("B20", 4)]);
}

#[test]
fn pictures_can_be_caught_and_moved() {
    use libsheet::{chart::Corner, picture::Picture};
    use libsheetview::Grip;
    let (mut book, id) = book();
    let corner = |row, column| Corner { at: At::new(row, column), right: 0, down: 0 };
    let one = Picture { name: String::new(), first: corner(2, 1), last: corner(8, 3), stays: Default::default(), crop: [0; 4], data: (*b"x").into(), kept: None };
    // The second one lies over the first one
    book.sheet_mut(id).unwrap().pictures = vec![one.clone(), Picture { first: corner(5, 2), last: corner(12, 5), ..one.clone() }];
    let view = view(&book, 100);
    let sheet = &book.sheets()[0];
    let part = view.parts().pop().unwrap();
    let (a, b) = (view.picture(&sheet.pictures[0], &part), view.picture(&sheet.pictures[1], &part));
    let at = |x, y, chosen| view.picture_at(sheet, x, y, chosen).map(|f| (f.0, f.1));
    assert_eq!(at(a.left + 9, a.top + 9, None), Some((0, Grip::Inside)));
    assert_eq!(at(b.left + 9, b.top + 9, None), Some((1, Grip::Inside)));
    assert_eq!(at(a.right, a.bottom, Some(0)), Some((0, Grip::Corner { right: true, bottom: true })));
    assert_eq!(at(a.left - 9, a.top, None), None);
    let (first, last) = view.pulled_picture(&one, [10, 20, 10, 20]);
    let moved = view.picture(&Picture { first, last, ..one }, &part);
    assert_eq!((moved.left - a.left, moved.top - a.top, moved.width(), moved.height()), (10, 20, a.width(), a.height()));
    // The selected one has a line around it, and no cell looks selected
    let plain = picture(&book, &view, &Extras { selection: Some(Selection::cell(self::at("H2"))), ..Extras::default() });
    let chosen = picture(&book, &view, &Extras { selection: Some(Selection::cell(self::at("H2"))), picture: Some((0, None)), ..Extras::default() });
    let edge = ((a.top + 30) * 800 + a.left - 1) as usize;
    assert_ne!(plain[edge], chosen[edge]);
    let cell = view.place(Area::parse("H2").unwrap());
    let line = (cell.top..cell.bottom).flat_map(|y| (cell.left - 2..cell.right).map(move |x| (y * 800 + x) as usize)).filter(|p| plain[*p] != chosen[*p]).count();
    assert!(line > 0);
}
