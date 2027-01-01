//! Formulas after rows, columns and cells have moved, against LibreOffice, see moves/libreoffice.py.
use libsheet::{edit::{Document, What}, Area, At, Grammar, SheetId, Value, Workbook};
use std::collections::BTreeMap;

const ENGLISH: Grammar = Grammar { separator: ';', ..Grammar::ENGLISH };

/// Change and cell where the result of LibreOffice is not taken: it adds up the common cells
/// of an area and a deleted one to 0, anyCal says `#REF!`.
const KNOWN: &[(&str, &str)] = &[("dcols 0 1 1", "0\tG7")];

/// Sheet and cell with formula and value, as in moves/expected.txt
type Cells = BTreeMap<String, String>;

fn workbook() -> (Document, [SheetId; 2]) {
    let mut book = Workbook::new();
    let sheets = [book.add_sheet("Sheet1").unwrap(), book.add_sheet("Sheet2").unwrap()];
    let mut document = Document::new(book);
    let amounts = libsheet::formula::read(document.book(), sheets[0], "Sheet1!$B$2:$B$6", ENGLISH).unwrap();
    assert!(document.set_name(sheets[0], "Amounts", Some(amounts)));
    for line in include_str!("moves/data.tsv").lines() {
        let parts: Vec<&str> = line.split('\t').collect();
        let sheet = sheets[parts[0].parse::<usize>().unwrap()];
        document.type_in(sheet, At::parse(parts[1]).unwrap(), parts[2], ENGLISH).unwrap_or_else(|w| panic!("{line}: {w:?}"));
    }
    (document, sheets)
}

fn cells(document: &Document, sheets: &[SheetId]) -> Cells {
    let book = document.book();
    let mut cells = Cells::new();
    for (number, sheet) in sheets.iter().enumerate() {
        for (at, cell) in book.sheet(*sheet).unwrap().cells(Area::all()).filter(|c| !c.1.is_blank()) {
            let formula = cell.formula.as_ref().map_or(String::new(), |f| f.text(book, ENGLISH));
            let value = match &cell.value {
                Value::Number(n) => format!("n{n:?}"),
                Value::Text(t) => format!("t{t}"),
                Value::Error(_) => "error".into(),
                other => format!("{other:?}"),
            };
            cells.insert(format!("{number}\t{}{}", libsheet::place::column_name(at.column), at.row + 1), format!("{formula}\t{value}"));
        }
    }
    for name in &book.names {
        cells.insert(format!("name\t{}", name.name), format!("{}\t", name.formula.text(book, ENGLISH)));
    }
    cells
}

fn change(document: &mut Document, sheets: &[SheetId], line: &str) {
    let words: Vec<&str> = line.split(' ').collect();
    let sheet = sheets[words[1].parse::<usize>().unwrap()];
    let number = |at: usize| words[at].parse::<u32>().unwrap();
    let area = || Area::parse(words[2]).unwrap();
    let done = match words[0] {
        "irows" => document.insert_rows(sheet, number(2), number(3)).map(|_| ()),
        "drows" => document.delete_rows(sheet, number(2), number(3)).map(|_| ()),
        "icols" => document.insert_columns(sheet, number(2), number(3)).map(|_| ()),
        "dcols" => document.delete_columns(sheet, number(2), number(3)).map(|_| ()),
        "copy" => {
            let clip = document.copy(sheet, area());
            document.paste(sheet, At::parse(words[3]).unwrap(), &clip, What::All).map(|_| ())
        }
        "move" => document.move_cells(sheet, area(), sheet, At::parse(words[3]).unwrap()).map(|_| ()),
        "sort" => {
            let by: Vec<(u32, bool)> = words[3..].chunks(2).map(|w| (area().first.column + w[0].parse::<u32>().unwrap(), w[1] == "down")).collect();
            document.sort(sheet, area(), &by, false)
        }
        "fill" => {
            let (from, count) = (area(), number(4));
            let last = if words[3] == "down" { At::new(from.last.row + count, from.last.column) } else { At::new(from.last.row, from.last.column + count) };
            document.fill(sheet, from, Area::new(from.first, last));
            Ok(())
        }
        _ => panic!("unknown change {line}"),
    };
    assert!(done.is_ok(), "{line} is refused");
}

/// The cells after each change; the file only has what is not as in the first part.
fn expected() -> Vec<(&'static str, Cells)> {
    let mut parts: Vec<(&str, Cells)> = Vec::new();
    for line in include_str!("moves/expected.txt").lines() {
        if let Some(name) = line.strip_prefix("## ") {
            let start = parts.first().map_or(Cells::new(), |p| p.1.clone());
            parts.push((name, start));
            continue;
        }
        let split = line.match_indices('\t').nth(1).unwrap().0;
        let (place, text) = (line[..split].to_string(), &line[split + 1..]);
        let cells = &mut parts.last_mut().unwrap().1;
        if text == "gone" {
            cells.remove(&place);
        } else {
            cells.insert(place, text.to_string());
        }
    }
    parts
}

fn same(here: &str, there: &str) -> bool {
    let ((formula, value), (other, result)) = (here.split_once('\t').unwrap(), there.split_once('\t').unwrap());
    let formulas = formula == other || other == "#REF!" && formula.contains("#REF!");
    let number = |text: &str| text.strip_prefix('n').and_then(|n| n.parse::<f64>().ok());
    formulas && (value == result || matches!((number(value), number(result)), (Some(a), Some(b)) if (a - b).abs() <= b.abs().max(1.0) * 1e-12))
}

#[test]
fn formulas_follow_as_in_libreoffice() {
    let expected = expected();
    let changes: Vec<&str> = std::iter::once("none").chain(include_str!("moves/changes.txt").lines()).collect();
    assert_eq!(changes, expected.iter().map(|e| e.0).collect::<Vec<_>>(), "run moves/libreoffice.py");
    let mut wrong = Vec::new();
    for (line, there) in &expected {
        let (mut document, sheets) = workbook();
        if *line != "none" {
            change(&mut document, &sheets, line);
        }
        let here = cells(&document, &sheets);
        let places: std::collections::BTreeSet<&String> = here.keys().chain(there.keys()).collect();
        for place in places {
            let (a, b) = (here.get(place), there.get(place));
            let known = KNOWN.contains(&(*line, place.as_str()));
            if known == matches!((a, b), (Some(a), Some(b)) if same(a, b)) {
                wrong.push(format!("{line}: {place}\n    here {a:?}\n    LibreOffice {b:?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{} cells differ:\n{}", wrong.len(), wrong.join("\n"));
}

#[test]
fn undo_redo_and_calculating_again_change_nothing() {
    for line in include_str!("moves/changes.txt").lines() {
        let (mut document, sheets) = workbook();
        let before = cells(&document, &sheets);
        change(&mut document, &sheets, line);
        let after = cells(&document, &sheets);
        document.undo();
        assert_eq!(cells(&document, &sheets), before, "undo of {line}");
        document.redo();
        assert_eq!(cells(&document, &sheets), after, "redo of {line}");
        document.book_mut().calculate_all();
        assert_eq!(cells(&document, &sheets), after, "calculating again after {line}");
    }
}
