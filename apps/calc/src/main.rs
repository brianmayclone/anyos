#![no_std]
#![no_main]

mod calculator;

use calculator::Calculator;
use libanyui_client as ui;
use ui::Widget;

anyos_std::entry!(main);

// ---- Layout ----
// Four columns. The title has room beside the button for a second screen.
const WIN_W: u32 = 4 * BTN_W + 3 * GAP as u32 + 2 * PAD as u32;
const WIN_H: u32 = 340;
const PAD: i32 = 8;
const DISPLAY_H: u32 = 76;
const GRID_Y: i32 = PAD + DISPLAY_H as i32 + 4;
const BTN_W: u32 = 58;
const BTN_H: u32 = 44;
const GAP: i32 = 4;

// The display, window and number keys inherit the anyUI palette.
const COL_FN: u32 = 0xFFA5A5A5;
const COL_OP: u32 = 0xFFFF9500;

// ---- Button definitions ----
#[derive(Clone, Copy, PartialEq)]
enum BKind {
    Num,
    Fn,
    Op,
}

struct BtnDef {
    label: &'static str,
    col: i32,
    row: i32,
    span: i32,
    kind: BKind,
}

const BUTTONS: [BtnDef; 19] = [
    BtnDef {
        label: "AC",
        col: 0,
        row: 0,
        span: 1,
        kind: BKind::Fn,
    },
    BtnDef {
        label: "+/-",
        col: 1,
        row: 0,
        span: 1,
        kind: BKind::Fn,
    },
    BtnDef {
        label: "%",
        col: 2,
        row: 0,
        span: 1,
        kind: BKind::Fn,
    },
    BtnDef {
        label: "/",
        col: 3,
        row: 0,
        span: 1,
        kind: BKind::Op,
    },
    BtnDef {
        label: "7",
        col: 0,
        row: 1,
        span: 1,
        kind: BKind::Num,
    },
    BtnDef {
        label: "8",
        col: 1,
        row: 1,
        span: 1,
        kind: BKind::Num,
    },
    BtnDef {
        label: "9",
        col: 2,
        row: 1,
        span: 1,
        kind: BKind::Num,
    },
    BtnDef {
        label: "x",
        col: 3,
        row: 1,
        span: 1,
        kind: BKind::Op,
    },
    BtnDef {
        label: "4",
        col: 0,
        row: 2,
        span: 1,
        kind: BKind::Num,
    },
    BtnDef {
        label: "5",
        col: 1,
        row: 2,
        span: 1,
        kind: BKind::Num,
    },
    BtnDef {
        label: "6",
        col: 2,
        row: 2,
        span: 1,
        kind: BKind::Num,
    },
    BtnDef {
        label: "-",
        col: 3,
        row: 2,
        span: 1,
        kind: BKind::Op,
    },
    BtnDef {
        label: "1",
        col: 0,
        row: 3,
        span: 1,
        kind: BKind::Num,
    },
    BtnDef {
        label: "2",
        col: 1,
        row: 3,
        span: 1,
        kind: BKind::Num,
    },
    BtnDef {
        label: "3",
        col: 2,
        row: 3,
        span: 1,
        kind: BKind::Num,
    },
    BtnDef {
        label: "+",
        col: 3,
        row: 3,
        span: 1,
        kind: BKind::Op,
    },
    BtnDef {
        label: "0",
        col: 0,
        row: 4,
        span: 2,
        kind: BKind::Num,
    },
    BtnDef {
        label: ".",
        col: 2,
        row: 4,
        span: 1,
        kind: BKind::Num,
    },
    BtnDef {
        label: "=",
        col: 3,
        row: 4,
        span: 1,
        kind: BKind::Op,
    },
];

struct AppState {
    calc: Calculator,
    display_label: ui::Label,
    btns: [ui::Button; 19],
}

anyos_std::global_app_state!(AppState);

fn press(key: &str) {
    let a = app();
    a.calc.press(key);
    let text = a.calc.display();
    a.display_label.set_font_size(match text.len() {
        0..=10 => 36,
        11..=14 => 24,
        _ => 18,
    });
    a.display_label.set_text(&text);
    a.btns[0].set_text(a.calc.clear_label());
    a.btns[17].set_text(a.calc.decimal_label());
    refresh_operators(a);
}

fn refresh_operators(a: &AppState) {
    let active = a.calc.active_operator();
    // Invert the pending key against the window. anyUI chooses contrasting
    // caption colors for custom button backgrounds.
    let selected = ui::theme::colors().text;
    for (button, def) in a.btns.iter().zip(BUTTONS.iter()) {
        if def.kind == BKind::Op && def.label != "=" {
            button.set_color(if active == Some(def.label) {
                selected
            } else {
                COL_OP
            });
        }
    }
}

fn handle_button(index: usize) {
    let label = match BUTTONS[index].label {
        "AC" => app().calc.clear_label(),
        "." => app().calc.decimal_label(),
        label => label,
    };
    press(label);
}

fn handle_key(ke: &ui::KeyEvent) {
    match ke.keycode {
        ui::KEY_ENTER => press("="),
        ui::KEY_ESCAPE => press("AC"),
        ui::KEY_DELETE => press("C"),
        ui::KEY_BACKSPACE => press("Backspace"),
        _ => {
            if let Some(c) = char::from_u32(ke.char_code) {
                press(c.encode_utf8(&mut [0; 4]));
            }
        }
    }
}

/// The calculator has no file access by design, so it cannot read the system
/// translations. Its three texts travel with it.
fn text(key: &'static str) -> &'static str {
    match (anyos_std::i18n::lang(), key) {
        ("de", "Calculator") => "Taschenrechner",
        ("de", "About Calculator") => "Über Taschenrechner",
        ("de", "Quit Calculator") => "Taschenrechner beenden",
        _ => anyos_std::i18n::t(key),
    }
}

// ---- Main ----
fn main() {
    if !ui::init() {
        return;
    }
    anyos_std::i18n::init();

    let win = ui::Window::new_with_flags(
        text("Calculator"),
        -1,
        -1,
        WIN_W,
        WIN_H,
        ui::WIN_FLAG_NOT_RESIZABLE | ui::WIN_FLAG_NO_MAXIMIZE,
    );

    // Menu
    let mut mb = ui::MenuBarBuilder::new()
        .menu(text("Calculator"))
        .item(100, text("About Calculator"), 0)
        .separator()
        .item(101, text("Quit Calculator"), 0)
        .end_menu();
    let menu_data = mb.build();
    let menu = ui::MenuBar::set(win.id(), menu_data);
    menu.on_item(|e| {
        match e.item_id {
            100 => ui::show_about(),
            101 => ui::quit(),
            _ => {}
        }
    });

    // Display label (right-aligned)
    let display_label = ui::Label::new("0");
    display_label.set_position(PAD, PAD);
    display_label.set_size(WIN_W - PAD as u32 * 2, DISPLAY_H);
    display_label.set_font_size(36);
    display_label.set_text_align(ui::TEXT_ALIGN_RIGHT);
    win.add(&display_label);

    // Use the session locale without requesting filesystem privileges.
    let mut lang = [0; 16];
    let len = anyos_std::env::get("LANG", &mut lang) as usize;
    let comma = matches!(
        lang.get(..len).and_then(|s| s.get(..2)),
        Some(b"de" | b"fr" | b"it" | b"es")
    );
    let calc = Calculator::new(comma);

    // Create buttons
    let dummy = ui::Button::new("");
    let mut btns = [dummy; 19];
    for i in 0..19 {
        let b = &BUTTONS[i];
        let x = PAD + b.col * (BTN_W as i32 + GAP);
        let y = GRID_Y + b.row * (BTN_H as i32 + GAP);
        let w = b.span as u32 * BTN_W + (b.span - 1) as u32 * GAP as u32;

        let label = if b.label == "." {
            calc.decimal_label()
        } else {
            match b.label {
                "/" => "\u{F7}",
                "x" => "\u{D7}",
                "-" => "\u{2212}",
                "+/-" => "\u{B1}",
                other => other,
            }
        };
        let btn = ui::Button::new(label);
        btn.set_position(x, y);
        btn.set_size(w, BTN_H);
        btn.set_font_size(18);

        match b.kind {
            BKind::Num => {}
            BKind::Fn => btn.set_color(COL_FN),
            BKind::Op => btn.set_color(COL_OP),
        }

        btns[i] = btn;
        win.add(&btn);

        let idx = i;
        btn.on_click(move |_| {
            handle_button(idx);
        });
    }

    // Initialize global state
    unsafe {
        APP = Some(AppState {
            calc,
            display_label,
            btns,
        });
    }

    win.on_theme_changed(|_| refresh_operators(app()));

    // Keyboard input
    win.on_key_down(|ke| {
        handle_key(ke);
    });

    win.on_close(|_| {
        ui::quit();
    });

    ui::run();
}
