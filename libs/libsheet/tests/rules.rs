//! Formats that follow the values.
use libsheet::{edit::{self, Document}, formula, rules::Facts, sheet::{Compare, Look, Relation, Rule, Stop, When}, style::Colour, Area, At, Formula, Grammar, SheetId, StyleId, Value, Workbook};

const RED: Colour = Colour::rgb(0xff0000);
const BLUE: Colour = Colour::rgb(0x0000ff);

fn at(text: &str) -> At {
    At::parse(text).unwrap()
}
fn book(values: &[(&str, Value)]) -> (Workbook, SheetId) {
    let mut book = Workbook::new();
    let id = book.add_sheet("One").unwrap();
    for (place, value) in values {
        book.load_value(id, at(place), value.clone(), StyleId(0));
    }
    (book, id)
}
fn numbers(list: &[f64]) -> (Workbook, SheetId) {
    let (mut book, id) = book(&[]);
    for (row, n) in list.iter().enumerate() {
        book.load_value(id, At::new(row as u32, 0), Value::Number(*n), StyleId(0));
    }
    (book, id)
}
fn formula(book: &Workbook, id: SheetId, text: &str) -> Formula {
    formula::read(book, id, text, Grammar::ENGLISH).unwrap()
}
fn rule(area: &str, when: When, fill: Colour) -> Rule {
    Rule { areas: vec![Area::parse(area).unwrap()], when, look: Look { fill: Some(fill), ..Look::default() }, order: 1, stop: false }
}
/// The cells of column A that a rule colours.
fn hit(book: &mut Workbook, id: SheetId, rules: Vec<Rule>) -> Vec<u32> {
    book.sheet_mut(id).unwrap().rules = rules;
    let sheet = book.sheet(id).unwrap();
    let facts = Facts::new(book, sheet);
    (0..12).filter(|&row| facts.look(book, sheet, At::new(row, 0)).is_some_and(|f| f.look.fill.is_some())).map(|r| r + 1).collect()
}

#[test]
fn compares_like_a_formula() {
    let (mut b, id) = book(&[("A1", Value::Number(1.0)), ("A2", Value::Number(5.0)), ("A3", Value::Text("x".into())), ("A4", Value::Bool(true)), ("C1", Value::Number(5.0)), ("C2", Value::Number(9.0))]);
    let is = |b: &Workbook, how, list: &[&str]| vec![rule("A1:A5", When::Is(how, list.iter().map(|t| formula(b, id, t)).collect()), RED)];
    let one = is(&b, Relation::Greater, &["$C$1-1"]);
    // Texts are more than any number
    assert_eq!(hit(&mut b, id, one), [2, 3, 4]);
    let below = is(&b, Relation::Less, &["2"]);
    // An empty cell is 0
    assert_eq!(hit(&mut b, id, below), [1, 5]);
    // Relative to the first cell: A1 with C1, A2 with C2
    let moved = is(&b, Relation::Less, &["C1"]);
    assert_eq!(hit(&mut b, id, moved), [1, 2]);
    let turned = is(&b, Relation::Between, &["5", "1"]);
    assert_eq!(hit(&mut b, id, turned), [1, 2]);
    // One formula is missing
    let broken = is(&b, Relation::Between, &["5"]);
    assert_eq!(hit(&mut b, id, broken), []);
}

#[test]
fn formulas_and_texts() {
    let (mut b, id) = book(&[("A1", Value::Text("Berlin".into())), ("A2", Value::Text("bern".into())), ("A3", Value::Number(12.0)), ("B2", Value::Number(1.0))]);
    let f = formula(&b, id, "$B1=1");
    assert_eq!(hit(&mut b, id, vec![rule("A1:A3", When::Formula(f), RED)]), [2]);
    let mut text = |how, t: &str| hit(&mut b, id, vec![rule("A1:A4", When::Text(how, t.into()), RED)]);
    assert_eq!(text(Compare::Begins, "BER"), [1, 2]);
    assert_eq!(text(Compare::Ends, "n"), [1, 2]);
    assert_eq!(text(Compare::Contains, "1"), [3]);
    assert_eq!(text(Compare::Lacks, "er"), [3, 4]);
}

#[test]
fn ranks_means_and_repeats() {
    let (mut b, id) = numbers(&[1.0, 2.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0]);
    let mut on = |when| hit(&mut b, id, vec![rule("A1:A12", when, RED)]);
    assert_eq!(on(When::Top { count: 2, largest: true, percent: false }), [9, 10]);
    assert_eq!(on(When::Top { count: 2, largest: false, percent: false }), [1, 2, 3]);
    assert_eq!(on(When::Top { count: 10, largest: true, percent: true }), [10]);
    // The mean is 4.7
    assert_eq!(on(When::Average { above: true }), [6, 7, 8, 9, 10]);
    assert_eq!(on(When::Average { above: false }), [1, 2, 3, 4, 5]);
    assert_eq!(on(When::Twice), [2, 3]);
    assert_eq!(on(When::Once), [1, 4, 5, 6, 7, 8, 9, 10]);
}

#[test]
fn colours_between_values() {
    let (mut b, id) = numbers(&[0.0, 25.0, 50.0, 100.0]);
    let mut colours = |stops: Vec<(Stop, Colour)>| -> Vec<u32> {
        b.sheet_mut(id).unwrap().rules = vec![rule("A1:A4", When::Scale(stops), RED)];
        let sheet = b.sheet(id).unwrap();
        let facts = Facts::new(&b, sheet);
        (0..4).map(|r| facts.look(&b, sheet, At::new(r, 0)).unwrap().look.fill.unwrap().rgb).collect()
    };
    assert_eq!(colours(vec![(Stop::Lowest, RED), (Stop::Highest, BLUE)]), [0xff0000, 0xbf0040, 0x800080, 0x0000ff]);
    // The middle value is 37.5
    assert_eq!(colours(vec![(Stop::Lowest, RED), (Stop::Percentile(50.0), Colour::rgb(0)), (Stop::Highest, BLUE)])[0], 0xff0000);
    assert_eq!(colours(vec![(Stop::Number(25.0), RED), (Stop::Percent(50.0), BLUE)]), [0xff0000, 0xff0000, 0x0000ff, 0x0000ff]);
}

#[test]
fn bars_and_the_order_of_rules() {
    let (mut b, id) = numbers(&[0.0, 50.0, 100.0]);
    let bar = rule("A1:A3", When::Bar { low: Stop::Lowest, high: Stop::Highest, colour: BLUE }, RED);
    let large = formula(&b, id, "40");
    let mut first = rule("A1:A3", When::Is(Relation::Greater, vec![large.clone()]), RED);
    first.stop = true;
    let mut last = rule("A1:A3", When::Is(Relation::Greater, vec![formula(&b, id, "-1")]), BLUE);
    last.look.bold = Some(true);
    last.order = 2;
    b.sheet_mut(id).unwrap().rules = vec![last, bar, first];
    let sheet = b.sheet(id).unwrap();
    let facts = Facts::new(&b, sheet);
    let look = |row| facts.look(&b, sheet, At::new(row, 0)).unwrap();
    assert_eq!((look(0).look.fill, look(0).look.bold), (Some(BLUE), Some(true)));
    assert_eq!((look(1).look.fill, look(1).look.bold), (Some(RED), None));
    assert_eq!(look(1).bar.map(|b| b.length), Some(0.5));
    assert!(facts.look(&b, sheet, At::new(3, 0)).is_none());
}

#[test]
fn typed_values() {
    let (book, id) = numbers(&[1.0]);
    let text = |typed: &str| edit::operand(&book, id, typed, Grammar::ENGLISH).unwrap().map(|f| f.text(&book, Grammar::ENGLISH));
    assert_eq!(text(""), None);
    for (typed, wanted) in [("100", "100"), ("-5", "-5"), ("50%", "0.5"), ("Open", "\"Open\""), ("'100", "\"100\""), ("TRUE", "TRUE"), ("=$B$1*2", "$B$1*2")] {
        assert_eq!(text(typed).as_deref(), Some(wanted));
    }
    assert!(edit::operand(&book, id, "=1+", Grammar::ENGLISH).is_err());
}

#[test]
fn added_changed_and_deleted() {
    let (book, id) = numbers(&[1.0, 5.0, 9.0]);
    let over = |book: &Workbook, n: &str| When::Is(Relation::Greater, vec![edit::operand(book, id, n, Grammar::ENGLISH).unwrap().unwrap()]);
    let mut doc = Document::new(book);
    let fills = |doc: &Document| {
        let sheet = doc.book().sheet(id).unwrap();
        let facts = Facts::new(doc.book(), sheet);
        (0..3).map(|row| facts.look(doc.book(), sheet, At::new(row, 0)).and_then(|f| f.look.fill)).collect::<Vec<_>>()
    };
    doc.add_rule(id, rule("A1:A3", over(doc.book(), "4"), RED));
    assert_eq!(fills(&doc), [None, Some(RED), Some(RED)]);
    // The newer one counts first
    doc.add_rule(id, rule("A1:A3", over(doc.book(), "8"), BLUE));
    assert_eq!(fills(&doc), [None, Some(RED), Some(BLUE)]);
    doc.change_rule(id, 0, Rule { areas: vec![], ..rule("A1", over(doc.book(), "0"), BLUE) });
    assert_eq!(fills(&doc), [Some(BLUE); 3]);
    doc.delete_rule(id, 0);
    assert_eq!(fills(&doc), [None, Some(RED), Some(RED)]);
    for wanted in [[Some(BLUE); 3], [None, Some(RED), Some(BLUE)], [None, Some(RED), Some(RED)], [None; 3]] {
        doc.undo().unwrap();
        assert_eq!(fills(&doc), wanted);
    }
    // Numbers that are not there change nothing
    doc.delete_rule(id, 7);
    assert!(!doc.can_undo());
}

/// A formula belongs to the top left cell, also if the areas were selected from below.
#[test]
fn formulas_follow_the_cells() {
    let (book, id) = numbers(&[1.0, 5.0, 9.0, 2.0]);
    let mut doc = Document::new(book);
    let mut new = rule("A3:A4", When::Formula(formula(doc.book(), id, "A1>4")), RED);
    new.areas.push(Area::parse("A1:A2").unwrap());
    assert_eq!(edit::corner(&new.areas), at("A1"));
    doc.add_rule(id, new);
    let rules = doc.book().sheet(id).unwrap().rules.clone();
    assert_eq!(hit(doc.book_mut(), id, rules), [2, 3]);
}
