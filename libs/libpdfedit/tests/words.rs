use libpdf::Letter;
use libpdfedit::words;

/// Letters of one unit width; `_` is a gap without a letter.
fn letters(lines: &[&str]) -> Vec<Letter> {
    let mut out = Vec::new();
    for (row, line) in lines.iter().enumerate() {
        for (x, c) in line.chars().enumerate().filter(|c| c.1 != '_') {
            out.push(Letter { text: c.into(), at: [x as f64, -2. * row as f64], along: [1., 0.], up: [0., 0.8], down: [0., -0.2], run: 0 });
        }
    }
    out
}

#[test]
fn text_with_its_gaps() {
    let l = letters(&["Der_Hund ", "läuft"]);
    assert_eq!(words::text(&l, 0..l.len()), "Der Hund\nläuft");
    assert_eq!(words::text(&l, 1..4), "er H");
    let q = words::quads(&l, 1..10);
    assert_eq!(q, [[[1., -0.2], [9., -0.2], [9., 0.8], [1., 0.8]], [[0., -2.2], [2., -2.2], [2., -1.2], [0., -1.2]]]);
}

#[test]
fn places_and_words() {
    let l = letters(&["Der_Hund", "läuft"]);
    assert_eq!((words::nearest(&l, [0.2, 0.]), words::nearest(&l, [0.9, 0.]), words::nearest(&l, [99., 0.1])), (0, 1, 7));
    assert_eq!((words::nearest(&l, [-5., -2.]), words::nearest(&[], [0., 0.])), (7, 0));
    assert_eq!((words::word(&l, 5), words::word(&l, 8), words::word(&[], 3)), (3..7, 7..12, 0..0));
    assert!(words::on_text(&l, [1.5, 0.3]) && !words::on_text(&l, [1.5, 5.]));
}

#[test]
fn found_regardless_of_case_and_gaps() {
    let l = letters(&["Der_Hund", "LÄUFT der"]);
    assert_eq!(words::find(&l, "der"), [0..3, 13..16]);
    assert_eq!(words::find(&l, " hund  läuft"), [3..12]);
    assert!(words::find(&l, "  ").is_empty() && words::find(&l, "derhund").is_empty());
}
