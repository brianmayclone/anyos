//! The editor for formatted text with whole documents: RTF, tables, measures.
use crate::control::*;
use crate::rich_text_editor::*;

fn editor(rtf: &str) -> RichTextEditor {
    crate::draw::FIXED.set(true);
    let mut base = TextControlBase::new(ControlBase::new(1, 0, 0, 0, 656, 400));
    base.text_style.font_size = 16;
    let mut editor = RichTextEditor::new(base);
    editor.set_prop(PROP_DOCUMENT, 1);
    if !rtf.is_empty() {
        assert!(editor.set_rtf(rtf.as_bytes()).is_ok());
    }
    editor
}

fn again(editor: &RichTextEditor) -> RichTextEditor {
    let data = editor.to_rtf();
    let next = self::editor(core::str::from_utf8(&data).unwrap());
    assert_eq!(next.to_rtf(), data, "a second round changes nothing");
    next
}

const TABLE: &str = r"{\rtf1\ansi before\par\trowd\cellx4000\cellx8000\pard\intbl a\cell b\cell\row\trowd\cellx4000\cellx8000\pard\intbl c\par d\cell e\cell\row\pard after}";

fn select(editor: &mut RichTextEditor, from: usize, to: usize) {
    editor.move_cursor(from, false);
    editor.move_cursor(to, true);
}

#[test]
fn formatting_survives_the_file() {
    let mut e = editor("");
    e.insert_text("Grüße \u{1F600} und mehr\nzweite\tZeile");
    select(&mut e, 0, 5);
    e.set_prop(PROP_BOLD, 1);
    e.set_prop(PROP_BACKGROUND, 0xFFFFFF00);
    e.set_prop(PROP_HALF_POINTS, 27);
    e.set_font_name("EB Garamond");
    e.set_prop(PROP_ALIGN, 3);
    e.set_prop(PROP_LINE, 360);
    e.set_prop(PROP_INDENT, 2);
    e.move_cursor(20, false);
    e.set_prop(PROP_LIST, 3);
    let mut e = again(&e);
    assert_eq!(e.lines(), "Grüße \u{1F600} und mehr\nzweite\tZeile");
    select(&mut e, 0, 5);
    for (prop, value) in [(PROP_BOLD, 1), (PROP_BACKGROUND, 0xFFFFFF00u32 as i32), (PROP_HALF_POINTS, 27),
        (PROP_ALIGN, 3), (PROP_LINE, 360), (PROP_INDENT, 2), (PROP_LIST, 0)] {
        assert_eq!(e.get_prop(prop), value, "{prop}");
    }
    assert_eq!(e.font_name(), "EB Garamond");
    e.move_cursor(20, false);
    assert_eq!(e.get_prop(PROP_LIST), 3);
    assert_eq!(e.get_prop(PROP_WORDS), 5);
}

#[test]
fn cells_stand_beside_each_other() {
    let e = editor(TABLE);
    assert_eq!(e.lines(), "before\na\nb\nc\nd\ne\nafter");
    e.ensure_layout();
    let layout = e.layout.borrow();
    let y: Vec<i32> = layout.lines.iter().map(|l| l.y).collect();
    assert!(y[1] == y[2] && y[3] == y[5] && y[4] > y[3] && y[6] > y[4]);
    assert_eq!(layout.boxes.len(), 4);
    let b = layout.lines[2].clone();
    drop(layout);
    assert_eq!(e.hit_at(b.x + 9, b.y + 3), b.end);
    again(&e);
}

#[test]
fn cells_stay_when_text_goes() {
    // From the first cell of a row to its last one
    let mut e = editor(TABLE);
    select(&mut e, 7, 10);
    e.handle_key_down(KEY_DELETE, 0, 0);
    assert_eq!(e.lines(), "before\n\n\nc\nd\ne\nafter");
    // A row with its end goes, of the next one only the text
    let mut e = editor(TABLE);
    select(&mut e, 7, 15);
    e.handle_key_down(KEY_DELETE, 0, 0);
    assert_eq!(e.lines(), "before\n\ne\nafter");
    // Backspace at the start of a cell and behind the table
    let mut e = editor(TABLE);
    for at in [7, 9, 18] {
        let at = at.min(e.doc.chars.len() - 5);
        e.move_cursor(at, false);
        let before = e.lines();
        if e.doc.chars[at - 1] == '\n' {
            e.handle_key_down(KEY_BACKSPACE, 0, 0);
            assert_eq!(e.lines(), before);
        }
    }
    // Everything
    let mut e = editor(TABLE);
    e.edit_op(OP_SELECT_ALL);
    e.handle_key_down(KEY_DELETE, 0, 0);
    assert_eq!((e.lines().as_str(), e.doc.paras.len()), ("", 1));
    assert!(e.doc.paras[0].cell.is_none());
    assert_eq!(e.edit_op(OP_UNDO), 1);
    assert_eq!(e.lines(), "before\na\nb\nc\nd\ne\nafter");
    // Text around the table with the table
    let end = e.doc.chars.len() - 3;
    select(&mut e, 3, end);
    e.handle_key_down(KEY_BACKSPACE, 0, 0);
    assert_eq!((e.lines().as_str(), e.doc.paras.len()), ("befter", 1));
}

#[test]
fn any_range_can_be_deleted() {
    let length = editor(TABLE).doc.chars.len();
    for from in 0..length {
        for to in from + 1..=length {
            let mut e = editor(TABLE);
            select(&mut e, from, to);
            e.handle_key_down(KEY_DELETE, 0, 0);
            let lines = e.doc.chars.iter().filter(|c| **c == '\n').count() + 1;
            assert_eq!((e.doc.paras.len(), e.doc.styles.len()), (lines, e.doc.chars.len()), "{from} {to}");
            assert!(e.doc.paras.last().unwrap().cell.is_none(), "{from} {to}");
            let cells = e.doc.paras.iter().filter(|p| p.cell.is_some()).count();
            assert!(matches!(cells, 0 | 2 | 3 | 4 | 5), "{from} {to}: {cells}");
            e.ensure_layout();
            again(&e);
        }
    }
}

#[test]
fn a_new_table_can_be_filled_with_the_keyboard() {
    let mut e = editor("");
    e.insert_text("ab");
    e.move_cursor(1, false);
    assert!(e.insert_table(2, 2));
    assert!(!e.insert_table(1, 1), "no table in a table");
    let tab = |e: &mut RichTextEditor, shift| e.handle_key_down(KEY_TAB, 9, if shift { MOD_SHIFT } else { 0 });
    for text in ["1", "2", "3", "4", "5"] {
        e.insert_text(text);
        tab(&mut e, false);
    }
    assert_eq!(e.lines(), "a\n1\n2\n3\n4\n5\n\nb");
    assert_eq!(e.get_prop(PROP_IN_TABLE), 1);
    tab(&mut e, true);
    tab(&mut e, true);
    e.insert_text("x");
    assert_eq!(e.lines(), "a\n1\n2\n3\nx4\n5\n\nb");
    e.vertical_move(-1, false);
    e.insert_text("y");
    assert_eq!(e.lines(), "a\n1\n2y\n3\nx4\n5\n\nb");
    assert_eq!(e.edit_op(OP_DELETE_ROW), 1);
    assert_eq!(e.lines(), "a\n3\nx4\n5\n\nb");
    let mut e = again(&e);
    e.move_cursor(3, false);
    assert_eq!(e.edit_op(OP_DELETE_TABLE), 1);
    assert_eq!(e.lines(), "a\nb");
}

#[test]
fn the_caret_finds_every_place() {
    let text = r"{\rtf1\ansi\qj One two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen sixteen\tab x\line y\par\pard\li720\fi-360 {\pntext *\tab}item\tab more\par\pard\qr right}";
    let mut e = editor(text);
    for at in 0..=e.doc.chars.len() {
        e.move_cursor(at, false);
        e.ensure_layout();
        let line = e.layout.borrow().lines[e.line_index_of(at)].clone();
        let x = e.x_in_line(&line, at);
        assert_eq!(e.pos_in_line(&line, x), at, "{at}");
    }
    let layout = e.layout.borrow();
    let first = &layout.lines[0];
    assert_eq!(e.x_in_line(first, first.end - 1), crate::theme::scale_i32(656 - 28), "straight edge");
}

#[test]
fn what_is_unknown_is_kept_and_seen() {
    let e = editor(r"{\rtf1\ansi A{\footnote note}B{\field{\*\fldinst PAGE}{\fldrslt 7}}\page C{\pict\wmetafile8\picw100\pich100 0100}}");
    let again = String::from_utf8(again(&e).to_rtf()).unwrap();
    for part in ["\\footnote", "PAGE", "\\page", "wmetafile8"] {
        assert!(again.contains(part), "{part} {again}");
    }
    let mut pixels = vec![0u32; 700 * 500];
    e.render(&crate::draw::Surface(pixels.as_mut_ptr(), 700, 500), 0, 0);
}

#[test]
fn text_files_stay_as_they_are() {
    let mut e = editor("");
    e.set_prop(PROP_DOCUMENT, 2);
    let text = "> no quote\n\ta\tb\n\n  end \n";
    assert!(e.set_lines(text));
    assert_eq!(e.lines(), text);
    e.set_prop(PROP_BOLD, 1);
    assert_eq!(e.get_prop(PROP_BOLD), 0);
    e.set_cursor_to_end();
    e.handle_key_down(KEY_TAB, 9, 0);
    assert_eq!(e.lines(), format!("{text}\t"));
}

#[test]
fn a_copy_of_the_own_text_is_complete() {
    let mut e = editor(r"{\rtf1\ansi{\fonttbl{\f0 Arial;}{\f1 Georgia;}}\f0 a{\f1\fs27\super b}c}");
    e.edit_op(OP_SELECT_ALL);
    e.edit_op(OP_COPY);
    e.set_cursor_to_end();
    e.edit_op(OP_PASTE);
    assert_eq!(e.lines(), "abcabc");
    e.move_cursor(5, false);
    assert_eq!((e.get_prop(PROP_HALF_POINTS), e.get_prop(PROP_SUPER), e.font_name()), (27, 1, "Georgia"));
}

#[test]
fn whole_rows_are_copied_as_a_table() {
    let length = editor(TABLE).lines().chars().count();
    for at in 0..=length {
        let mut e = editor(TABLE);
        select(&mut e, 0, length);
        let part = e.doc.slice(0, length);
        e.move_cursor(at, false);
        let in_cell = e.get_prop(PROP_IN_TABLE) != 0;
        let count = |e: &RichTextEditor| e.doc.paras.iter().filter(|p| p.cell.is_some()).count();
        e.doc.splice_doc(at, &part);
        let newlines = e.doc.chars.iter().filter(|c| **c == '\n').count();
        assert_eq!(e.doc.paras.len(), newlines + 1, "at {at}");
        if !in_cell {
            assert_eq!(count(&e), 10, "both tables at {at}");
        }
        again(&e);
    }
    // One row alone, pasted behind the text, and a part of a row.
    let mut e = editor(TABLE);
    let start = "before\n".len();
    let row = e.doc.slice(start, start + 4);
    assert!(row.paras[..2].iter().all(|p| p.cell.is_some()));
    e.doc.splice_doc(length, &row);
    assert_eq!(e.doc.paras.last().unwrap().cell, None);
    again(&e);
    assert!(e.doc.slice(start, start + 3).paras.iter().all(|p| p.cell.is_none()));
    assert!(e.doc.slice(start + 1, start + 4).paras.iter().all(|p| p.cell.is_none()));
}

/// Rectangles on the printed pages of a text without pictures, in hundredths of a pixel.
fn printed_rectangles(e: &mut RichTextEditor) -> Vec<(i32, i32)> {
    let data = e.pages(600, 800);
    let number = |at: usize| i32::from_le_bytes(data[at..at + 4].try_into().unwrap());
    let (mut at, mut found) = (4, Vec::new());
    while at < data.len() {
        let rectangle = number(at) == 2;
        at += 16;
        if rectangle {
            found.push((number(at), number(at + 4)));
        }
        at += if rectangle { 12 } else { 20 };
    }
    found
}

#[test]
fn cells_without_a_colour_are_printed_white() {
    assert_eq!(printed_rectangles(&mut editor(TABLE)), []);
    let mut e = editor("");
    assert!(e.insert_table(2, 2));
    let lines = printed_rectangles(&mut e);
    assert_eq!(lines.len(), 16);
    assert!(lines.iter().all(|(w, h)| *w < 500 || *h < 500), "{lines:?}");
}

#[test]
fn a_word_as_long_as_a_file_is_broken_quickly() {
    let word = "a1".repeat(250_000);
    let mut e = editor("");
    // The best of three, a busy computer can hold up any one of them.
    let time = (0..3).map(|_| {
        e = editor("");
        let start = std::time::Instant::now();
        assert!(e.set_lines(&format!("short {word} end")));
        e.ensure_layout();
        start.elapsed()
    }).min().unwrap();
    assert!(time.as_millis() < 1000, "{time:?}");
    let layout = e.layout.borrow();
    assert!(layout.lines.len() > 1000);
    // Nothing is lost, and all lines of the word are equally full.
    assert!(layout.lines.windows(2).all(|l| l[0].end == l[1].start));
    let full = layout.lines[2].end - layout.lines[2].start;
    assert!(layout.lines[1..layout.lines.len() - 1].iter().all(|l| l.end - l.start == full));
    println!("{time:?}");
}
