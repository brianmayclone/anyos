//! Formats that follow the values, added in anyCal.
use libsheet::{Area, At, Grammar, StyleId, Value, Workbook};
use libxlsx::{read, write, Kind as File};

/// Rules as the window of anyCal makes them.
#[test]
fn new_rules_survive() {
    use libsheet::{edit::{operand, Document}, rules::Facts, sheet::{Compare, Look, Relation, Rule, Stop, When}, style::Colour};
    let mut book = Workbook::new();
    let id = book.add_sheet("Regeln").unwrap();
    for row in 0..12u32 {
        for column in 0..11u32 {
            let value = if column == 4 { Value::text(["offen", "fertig", "offen, eilig"][row as usize % 3]) } else { Value::Number((row * 7 % 12) as f64 - 2.0) };
            book.load_value(id, At::new(row, column), value, StyleId(0));
        }
    }
    let is = |relation, list: &[&str]| When::Is(relation, list.iter().map(|text| operand(&book, id, text, Grammar::ENGLISH).unwrap().unwrap()).collect());
    let all = vec![
        is(Relation::Greater, &["5"]), is(Relation::LessEqual, &["-1"]), is(Relation::Between, &["6", "2"]), is(Relation::Equal, &["=$A$1+3"]),
        is(Relation::Equal, &["Offen"]), When::Top { count: 3, largest: true, percent: false }, When::Average { above: false }, When::Twice,
        When::Formula(operand(&book, id, "=MOD(ROW(I1),2)=0", Grammar::ENGLISH).unwrap().unwrap()),
        When::Scale(vec![(Stop::Lowest, Colour::rgb(0xF8696B)), (Stop::Percentile(50.0), Colour::rgb(0xFFEB84)), (Stop::Highest, Colour::rgb(0x63BE7B))]),
        When::Bar { low: Stop::Lowest, high: Stop::Highest, colour: Colour::rgb(0x5B9BD5) },
    ];
    let mut doc = Document::new(book);
    for (column, when) in all.into_iter().enumerate() {
        let look = if matches!(when, When::Scale(_) | When::Bar { .. }) { Look::default() } else { Look { fill: Some(Colour::rgb(0xFFC7CE)), colour: Some(Colour::rgb(0x9C0006)), bold: (column % 2 == 0).then_some(true), ..Look::default() } };
        doc.add_rule(id, Rule { areas: vec![Area { first: At::new(0, column as u32), last: At::new(11, column as u32) }], when, look, order: 1, stop: false });
    }
    let text = When::Text(Compare::Begins, "offen,".into());
    doc.add_rule(id, Rule { areas: vec![Area { first: At::new(0, 4), last: At::new(11, 4) }], when: text, look: Look { fill: Some(Colour::rgb(0xBFD9FF)), ..Look::default() }, order: 1, stop: false });
    let seen = |book: &Workbook| {
        let sheet = &book.sheets()[0];
        let facts = Facts::new(book, sheet);
        (0..132).map(|n| format!("{:?}", facts.look(book, sheet, At::new(n / 11, n % 11)))).collect::<Vec<_>>()
    };
    let (bytes, losses) = write(doc.book(), File::Xlsx).unwrap();
    assert_eq!(losses, []);
    if let Ok(name) = std::env::var("KEEP") {
        std::fs::write(name, &bytes).unwrap();
    }
    let again = read(&bytes).unwrap();
    assert_eq!(again.losses, []);
    for (n, (one, two)) in seen(doc.book()).iter().zip(seen(&again.book)).enumerate() {
        assert_eq!(*one, two, "{}", At::new(n as u32 / 11, n as u32 % 11));
    }
}
