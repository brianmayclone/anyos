//! The first lines of the blocks around the text stay at the top.
use crate::control::{Control, ControlBase};
use crate::text_editor::TextEditor;
use crate::text_headings::around;

fn rows(text: &str, row: usize) -> Vec<usize> {
    around(&text.split('\n').map(|l| l.as_bytes().to_vec()).collect::<Vec<_>>(), row, 4)
}

#[test]
fn the_blocks_around_a_line_are_found() {
    let c = "class A\n{\npublic:\n    void f(int a,\n           int b)\n    {\n#ifdef X\n        // note\n        if (a) {\n\n            b;\n        }\n    }\n};\nint c;";
    assert_eq!(rows(c, 10), [0, 3, 8]);
    assert_eq!(rows(c, 9), [0, 3, 8]);
    assert_eq!(rows(c, 13), []);
    assert_eq!(rows(c, 14), []);
    let rust = "impl A {\n    fn f(\n        a: u32,\n    ) -> u32 {\n        a\n    }\n}";
    assert_eq!(rows(rust, 4), [0, 1]);
    assert_eq!(rows(rust, 5), [0]);
    let python = "class A:\n\tdef f(self):\n\t\t# note\n\t\treturn 1\n\nx = 2";
    assert_eq!(rows(python, 3), [0, 1]);
    assert_eq!(rows(python, 4), []);
    assert_eq!(rows("", 0), []);
    assert_eq!(rows("a\n", 7), []);
}

fn editor(lines: usize) -> TextEditor {
    let mut e = TextEditor::new(ControlBase::new(1, 0, 0, 0, 600, 402));
    let body: String = (0..lines).map(|n| format!("        call({n});\n")).collect();
    e.set_text(format!("mod a {{\n    fn f() {{\n{body}    }}\n}}\nfn last() {{}}\n").as_bytes());
    e.set_line_colors(0, 0, &[0, 0, 0]);
    e.keeps_headings = true;
    e
}

#[test]
fn headings_show_while_their_block_is_read() {
    let mut e = editor(60);
    assert!(e.headings().is_empty());
    e.handle_scroll(-10);
    assert_eq!(e.headings(), [0, 1]);
    // The caret does not hide below them.
    e.set_cursor(11, 0);
    let (_, bottom) = e.caret_position();
    assert!(bottom >= 3 * e.line_height as i32, "{bottom}");
    // Moving up reaches every line.
    for row in (0..11).rev() {
        e.set_cursor(row, 0);
        assert!(e.caret_position().1 >= e.line_height as i32);
        assert!(!e.headings().contains(&row));
    }
    e.keeps_headings = false;
    e.handle_scroll(-10);
    assert!(e.headings().is_empty());
}

#[test]
fn a_click_on_a_heading_goes_there() {
    let mut e = editor(60);
    e.handle_scroll(-20);
    e.handle_mouse_down(200, 1 + e.line_height as i32 + 3, 1);
    e.handle_mouse_up(200, 1 + e.line_height as i32 + 3, 1);
    assert_eq!(e.cursor(), (1, 4));
    assert!(!e.headings().contains(&1));
}

#[test]
fn headings_are_drawn_over_the_text() {
    let _theme = crate::keep_theme();
    let mut e = editor(60);
    e.set_palette([0xFF101010, 0xFFE0E0E0, 0xFF303030, 0xFF202020, 0xFF808080]);
    e.handle_scroll(-10);
    let mut paint = |on| {
        e.keeps_headings = on;
        let mut pixels = vec![0u32; 600 * 402];
        e.render(&crate::draw::Surface(pixels.as_mut_ptr(), 600, 402), 0, 0);
        pixels
    };
    let (with, without) = (paint(true), paint(false));
    let row = |y: usize| y * 600 + 100..y * 600 + 500;
    assert!((0..42).any(|y| with[row(y)] != without[row(y)]));
    assert!((60..400).all(|y| with[row(y)] == without[row(y)]));
}

#[test]
fn only_text_that_can_be_changed_shows_the_caret() {
    let mut e = editor(3);
    e.handle_focus();
    assert!(e.shows_caret());
    e.read_only = true;
    assert!(!e.shows_caret());
    e.reads_with_caret = true;
    assert!(e.shows_caret());
}
