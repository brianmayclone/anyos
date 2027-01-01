//! Colors that follow the values: the list of a sheet, and the window for a new or changed one.
use crate::{app, changed, question, ui};
use alloc::{format, rc::Rc, string::{String, ToString}, sync::Arc, vec::Vec};
use anyos_std::i18n::{t, tf};
use core::cell::{Cell, RefCell};
use libsheet::{edit, sheet::{Compare, Look, Relation, Rule, Stop, When}, style::Colour, Area};
use ui::Widget;

const WIDTH: u32 = 420;
const MARGIN: i32 = 20;
const INNER: u32 = WIDTH - 2 * MARGIN as u32;
const HEIGHT: u32 = 306;
const FLAGS: u32 = ui::WIN_FLAG_NOT_RESIZABLE | ui::WIN_FLAG_NO_MINIMIZE | ui::WIN_FLAG_NO_MAXIMIZE;

/// What a rule can ask for, in the order of the list.
#[derive(Clone, Copy, PartialEq)]
enum Ask {
    Is(Relation),
    Text(Compare),
    Top(bool),
    Average(bool),
    Twice,
    Once,
    Formula,
    Scale,
    Bar,
}

const ASKS: [(Ask, &str); 18] = [
    (Ask::Is(Relation::Greater), "Greater than"),
    (Ask::Is(Relation::GreaterEqual), "Greater than or equal to"),
    (Ask::Is(Relation::Less), "Less than"),
    (Ask::Is(Relation::LessEqual), "Less than or equal to"),
    (Ask::Is(Relation::Between), "Between"),
    (Ask::Is(Relation::Equal), "Equal to"),
    (Ask::Is(Relation::Not), "Not equal to"),
    (Ask::Text(Compare::Contains), "Text contains"),
    (Ask::Text(Compare::Begins), "Text begins with"),
    (Ask::Top(true), "Largest values"),
    (Ask::Top(false), "Smallest values"),
    (Ask::Average(true), "Above average"),
    (Ask::Average(false), "Below average"),
    (Ask::Twice, "Values that occur more than once"),
    (Ask::Once, "Values that occur once"),
    (Ask::Formula, "Own formula"),
    (Ask::Scale, "Color scale"),
    (Ask::Bar, "Bars in the cells"),
];

/// Background and letters that go together.
const LOOKS: [(Option<u32>, u32); 6] = [
    (Some(0xFFC7CE), 0x9C0006), (Some(0xFFEB9C), 0x7A4B00), (Some(0xC6EFCE), 0x006100), (Some(0xBFD9FF), 0x0F4496), (Some(0xDCCBF5), 0x512A80), (None, 0xD92D20),
];
/// From the lowest to the highest value.
const SCALES: [&[u32]; 6] = [
    &[0xF8696B, 0xFFEB84, 0x63BE7B], &[0x63BE7B, 0xFFEB84, 0xF8696B], &[0xFFFFFF, 0x5A8AC6], &[0xFFFFFF, 0x63BE7B], &[0xFFFFFF, 0xF8696B], &[0x5A8AC6, 0xFFFFFF, 0xF8696B],
];
const BARS: [u32; 6] = [0x5B9BD5, 0x63BE7B, 0xF8696B, 0xFFB628, 0xB28DD9, 0x8A949E];

/// The kind of a rule in the list above. `None`: it has more to it than the window offers.
fn asks(when: &When) -> Option<Ask> {
    let ask = match when {
        When::Is(relation, _) => Ask::Is(*relation),
        When::Text(compare, _) => Ask::Text(*compare),
        When::Top { largest, percent: false, .. } => Ask::Top(*largest),
        When::Average { above } => Ask::Average(*above),
        When::Twice => Ask::Twice,
        When::Once => Ask::Once,
        When::Formula(_) => Ask::Formula,
        _ => return None,
    };
    ASKS.iter().any(|a| a.0 == ask).then_some(ask)
}

/// What stands in the fields for the values.
fn values(when: &When) -> Vec<String> {
    let a = app();
    let text = |f: &libsheet::Formula| {
        let text = f.text(a.doc.book(), a.grammar);
        match f.tree() {
            Some(libsheet::formula::Expr::Text(own)) if matches!(edit::operand(a.doc.book(), a.sheet, own, a.grammar), Ok(Some(o)) if o == *f) => own.to_string(),
            Some(libsheet::formula::Expr::Text(own)) => format!("'{own}"),
            Some(libsheet::formula::Expr::Number(_) | libsheet::formula::Expr::Bool(_)) => text,
            Some(libsheet::formula::Expr::Minus(one)) if matches!(**one, libsheet::formula::Expr::Number(_)) => text,
            _ => format!("={text}"),
        }
    };
    match when {
        When::Is(_, list) => list.iter().map(text).collect(),
        When::Formula(f) => Vec::from([text(f)]),
        When::Text(_, own) => Vec::from([own.to_string()]),
        When::Top { count, percent, .. } => Vec::from([if *percent { format!("{count} %") } else { count.to_string() }]),
        _ => Vec::new(),
    }
}

/// One line that says when the rule counts.
fn describe(when: &When) -> String {
    let name = match when {
        When::Is(Relation::Outside, _) => "Not between",
        When::Text(Compare::Ends, _) => "Text ends with",
        When::Text(Compare::Lacks, _) => "Text does not contain",
        When::Top { largest: true, .. } => "Largest values",
        When::Top { .. } => "Smallest values",
        When::Scale(_) => "Color scale",
        When::Bar { .. } => "Bars in the cells",
        other => asks(other).and_then(|ask| ASKS.iter().find(|a| a.0 == ask)).map_or("Custom", |a| a.1),
    };
    let values = values(when);
    if values.is_empty() { t(name).into() } else { tf("{}: {}", &[&t(name), &values.join(" – ")]) }
}

fn names(areas: &[Area]) -> String {
    let list: Vec<String> = areas.iter().take(6).map(Area::to_string).collect();
    list.join(", ") + if areas.len() > 6 { ", …" } else { "" }
}

/// From the menu: the rules of the sheet, or a new one if there is none.
pub fn open() {
    if app().sheet().rules.is_empty() { change(None) } else { list() }
}

pub fn close(win: ui::Window) {
    win.destroy();
    app().board.canvas.focus();
}

pub fn label(text: &str, size: u32, colour: u32, [x, y, w]: [i32; 3], to: &impl Widget) {
    let label = ui::Label::new(text);
    label.set_position(x, y);
    label.set_size(w as u32, 20);
    label.set_font_size(size);
    label.set_text_color(colour);
    ui::Control::from_id(to.id()).add_child(label.id());
}

/// Buttons at the lower right, the first one is the suggested one.
pub fn buttons(win: &ui::Window, height: u32, texts: [&str; 2]) -> [ui::Button; 2] {
    let mut right = WIDTH as i32 - MARGIN;
    let mut first = true;
    texts.map(|text| {
        let button = ui::Button::new(text);
        let width = (ui::measure_text(text, 0, 13).0 + 32).max(90);
        right -= width as i32;
        button.set_position(right, height as i32 - 48);
        button.set_size(width, 30);
        right -= 10;
        if core::mem::take(&mut first) {
            button.set_color(ui::theme::colors().accent);
        }
        win.add(&button);
        button
    })
}

/// How cells with the rule look, in a small field.
fn sample(canvas: &ui::Canvas, (width, height): (u32, u32), when: &When, look: &Look) {
    // As fine as the display, so that the digits are not enlarged
    let scale = ui::theme::get_scale_factor().max(100);
    let fine = |points: u32| points * scale / 100;
    canvas.set_size(width, height);
    canvas.set_pixel_size(fine(width), fine(height));
    let (tc, w, h) = (ui::theme::colors(), canvas.get_stride(), canvas.get_height());
    let opaque = |c: u32| 0xFF00_0000 | c;
    canvas.clear(look.fill.map_or(tc.editor_bg, |c| opaque(c.rgb)));
    match when {
        When::Scale(stops) => {
            let part = w / stops.len().max(1) as u32;
            for (n, (_, colour)) in stops.iter().enumerate() {
                canvas.fill_rect((n as u32 * part) as i32, 0, part + 1, h, opaque(colour.rgb));
            }
        }
        When::Bar { colour, .. } => canvas.fill_rect(0, fine(3) as i32, w * 2 / 3, h - 2 * fine(3), opaque(colour.rgb)),
        _ => {
            let bold = look.bold.unwrap_or(false) as u16;
            // As the cells show it: black on a bright filling
            let bright = look.fill.is_some_and(|c| libsheetview::frame::brightness(c.rgb) > 140);
            let usual = if bright { 0xFF1A_1A1A } else { tc.text };
            let (width, _) = ui::measure_text("123", bold, fine(13) as u16);
            canvas.draw_text((w.saturating_sub(width) / 2) as i32, h as i32 / 2 - fine(8) as i32, look.colour.map_or(usual, |c| opaque(c.rgb)), bold as u32, fine(13) as u16, "123");
        }
    }
}

fn list() {
    const ROW: i32 = 50;
    let a = app();
    let tc = ui::theme::colors();
    let mut order: Vec<usize> = (0..a.sheet().rules.len()).collect();
    order.sort_by_key(|&n| a.sheet().rules[n].order);
    let inside = (order.len() as i32 * ROW).clamp(ROW * 2, ROW * 6) as u32;
    let height = inside + 80;
    let win = ui::Window::new_with_flags(t("Colors by Value"), -1, -1, WIDTH, height, FLAGS);
    win.set_color(tc.window_bg);
    win.set_modal(&a.win);
    let scroll = ui::ScrollView::new();
    scroll.set_position(MARGIN, 14);
    scroll.set_size(INNER, inside);
    win.add(&scroll);
    let rows = ui::View::new();
    rows.set_position(0, 0);
    rows.set_size(INNER - 12, (order.len() as i32 * ROW) as u32);
    scroll.add(&rows);
    for (place, number) in order.into_iter().enumerate() {
        let rule = &a.sheet().rules[number];
        let y = place as i32 * ROW;
        let canvas = ui::Canvas::new(48, 30);
        canvas.set_position(0, y + 7);
        sample(&canvas, (48, 30), &rule.when, &rule.look);
        rows.add(&canvas);
        label(&describe(&rule.when), 13, tc.text, [60, y + 4, INNER as i32 - 152], &rows);
        label(&names(&rule.areas), 12, tc.text_secondary, [60, y + 24, INNER as i32 - 152], &rows);
        let tool = |x: i32, glyph: &str, tip: &str, run: fn(usize)| {
            let button = ui::IconButton::new("");
            button.set_flat_style(true);
            button.set_system_icon(glyph, ui::IconType::Outline, tc.text, 18);
            button.set_tooltip(t(tip));
            button.set_position(x, y + 7);
            button.set_size(32, 30);
            button.on_click(move |_| {
                win.destroy();
                run(number);
            });
            rows.add(&button);
        };
        if asks(&rule.when).is_some() {
            tool(INNER as i32 - 84, "pencil", "Edit Rule", |n| change(Some(n)));
        }
        tool(INNER as i32 - 48, "trash", "Delete", |n| {
            let a = app();
            a.doc.delete_rule(a.sheet, n);
            changed();
            if a.sheet().rules.is_empty() { a.board.canvas.focus() } else { list() }
        });
    }
    let [new, done] = buttons(&win, height, [t("New Rule..."), t("Done")]);
    new.on_click(move |_| {
        win.destroy();
        change(None);
    });
    done.on_click(move |_| close(win));
    win.on_key_down(move |k| if k.keycode == ui::KEY_ESCAPE {
        close(win);
    });
}

/// Small fields beside each other, one of them is chosen.
#[derive(Clone)]
struct Choice {
    rings: Rc<Vec<ui::View>>,
    chosen: Rc<Cell<Option<usize>>>,
}
impl Choice {
    fn new(to: &ui::View, y: i32, samples: &[(When, Look)], chosen: Option<usize>, on_choice: impl Fn(usize) + Clone + 'static) -> Choice {
        let mut rings = Vec::new();
        let mut fields = Vec::new();
        for (n, (when, look)) in samples.iter().enumerate() {
            let x = MARGIN + n as i32 * 64;
            let ring = ui::View::new();
            ring.set_position(x, y);
            ring.set_size(60, 34);
            to.add(&ring);
            rings.push(ring);
            let canvas = ui::Canvas::new(56, 30);
            canvas.set_position(x + 2, y + 2);
            canvas.set_interactive(true);
            sample(&canvas, (56, 30), when, look);
            to.add(&canvas);
            fields.push(canvas);
        }
        let choice = Choice { rings: Rc::new(rings), chosen: Rc::new(Cell::new(None)) };
        for (n, canvas) in fields.into_iter().enumerate() {
            let (choice, on_choice) = (choice.clone(), on_choice.clone());
            canvas.on_click(move |_| {
                choice.choose(Some(n));
                on_choice(n);
            });
        }
        choice.choose(chosen);
        choice
    }
    fn choose(&self, n: Option<usize>) {
        let tc = ui::theme::colors();
        self.chosen.set(n);
        self.rings.iter().enumerate().for_each(|(at, ring)| ring.set_color(if n == Some(at) { tc.accent } else { tc.separator }));
    }
}

fn scale(colours: &[u32]) -> When {
    let stops: &[Stop] = if colours.len() == 3 { &[Stop::Lowest, Stop::Percentile(50.0), Stop::Highest] } else { &[Stop::Lowest, Stop::Highest] };
    When::Scale(stops.iter().cloned().zip(colours.iter().map(|c| Colour::rgb(*c))).collect())
}
fn bar(colour: u32) -> When {
    When::Bar { low: Stop::Lowest, high: Stop::Highest, colour: Colour::rgb(colour) }
}

/// The window for a new rule, or for one that is there.
fn change(number: Option<usize>) {
    let a = app();
    let sheet = a.sheet;
    let tc = ui::theme::colors();
    let old = number.and_then(|n| a.sheet().rules.get(n).cloned());
    let areas = old.as_ref().map_or_else(|| a.board.selection.areas.clone(), |r| r.areas.clone());
    let corner = if old.is_some() { areas[0].first } else { edit::corner(&areas) };
    let win = ui::Window::new_with_flags(t("Colors by Value"), -1, -1, WIDTH, HEIGHT, FLAGS);
    win.set_color(tc.window_bg);
    win.set_modal(&a.win);
    label(&tf("Cells: {}", &[&names(&areas)]), 13, tc.text, [MARGIN, 16, INNER as i32], &win);

    let kind = ui::DropDown::new(&ASKS.iter().map(|a| t(a.1)).collect::<Vec<_>>().join("|"));
    kind.set_position(MARGIN, 44);
    kind.set_size(INNER, 30);
    win.add(&kind);
    let fields = [0, 1].map(|_| {
        let field = ui::TextField::new();
        win.add(&field);
        field
    });

    // The three ways to look, only one of them is visible
    let parts = [0, 1, 2].map(|_| {
        let part = ui::View::new();
        part.set_size(WIDTH, 124);
        part.set_color(tc.window_bg);
        label(t("Look"), 13, tc.text, [MARGIN, 0, INNER as i32], &part);
        win.add(&part);
        part
    });
    let plain = When::Twice;
    let looks = LOOKS.map(|(fill, ink)| Look { fill: fill.map(Colour::rgb), colour: Some(Colour::rgb(ink)), ..Look::default() });
    let look = Rc::new(RefCell::new(old.as_ref().map_or_else(|| looks[0].clone(), |r| r.look.clone())));
    let (ink, fill, bold) = (ui::ColorWell::new(), ui::ColorWell::new(), ui::Checkbox::new(t("Bold")));
    let show = {
        let look = look.clone();
        move || {
            let look = look.borrow();
            ink.set_selected_color(0xFF00_0000 | look.colour.map_or(tc.text, |c| c.rgb));
            fill.set_selected_color(0xFF00_0000 | look.fill.map_or(tc.editor_bg, |c| c.rgb));
            bold.set_state((look.bold == Some(true)) as u32);
        }
    };
    let same = looks.iter().position(|l| (l.fill, l.colour) == (look.borrow().fill, look.borrow().colour));
    let samples: Vec<(When, Look)> = looks.iter().map(|l| (plain.clone(), l.clone())).collect();
    let choice = {
        let (look, show) = (look.clone(), show.clone());
        Choice::new(&parts[0], 26, &samples, same, move |n| {
            let mut now = look.borrow_mut();
            (now.fill, now.colour) = (looks[n].fill, looks[n].colour);
            drop(now);
            show();
        })
    };
    let half = INNER as i32 / 2;
    for (x, name, well, palette) in [(0, "Text color", ink, ui::Palette::Strong), (half, "Fill colour", fill, ui::Palette::Light)] {
        label(t(name), 12, tc.text_secondary, [MARGIN + x, 76, half - 64], &parts[0]);
        well.set_position(MARGIN + x + half - 60, 70);
        well.set_size(44, 30);
        parts[0].add(&well);
        let (look, choice) = (look.clone(), choice.clone());
        well.on_color_chosen(t(name), palette, move |colour| {
            let colour = Some(Colour::rgb(colour & 0xFF_FFFF));
            let mut look = look.borrow_mut();
            *(if x == 0 { &mut look.colour } else { &mut look.fill }) = colour;
            choice.choose(None);
        });
    }
    bold.set_position(MARGIN, 102);
    bold.set_size(INNER, 22);
    parts[0].add(&bold);
    {
        let look = look.clone();
        bold.on_checked_changed(move |e| look.borrow_mut().bold = e.checked.then_some(true));
    }
    show();
    let samples: Vec<(When, Look)> = SCALES.iter().map(|s| (scale(s), Look::default())).collect();
    let scales = Choice::new(&parts[1], 26, &samples, Some(0), |_| {});
    label(t("From the lowest to the highest value"), 12, tc.text_secondary, [MARGIN, 70, INNER as i32], &parts[1]);
    let samples: Vec<(When, Look)> = BARS.iter().map(|c| (bar(*c), Look::default())).collect();
    let bars = Choice::new(&parts[2], 26, &samples, Some(0), |_| {});

    let place = move |ask: Ask| {
        let count = match ask {
            Ask::Is(Relation::Between) => 2,
            Ask::Is(_) | Ask::Text(_) | Ask::Top(_) | Ask::Formula => 1,
            _ => 0,
        };
        let width = if count == 2 { (INNER - 10) / 2 } else { INNER };
        for (n, field) in fields.iter().enumerate() {
            field.set_visible(n < count);
            field.set_position(MARGIN + n as i32 * (width as i32 + 10), 84);
            field.set_size(width, 30);
        }
        let hint = match ask {
            Ask::Formula => format!("={corner}>100"),
            Ask::Top(_) => t("How many").into(),
            Ask::Text(_) => t("Text").into(),
            _ => t("Value, date, text or =formula").into(),
        };
        fields[0].set_placeholder(if count == 2 { t("Lowest value") } else { &hint });
        fields[1].set_placeholder(t("Highest value"));
        let shown = match ask {
            Ask::Scale => 1,
            Ask::Bar => 2,
            _ => 0,
        };
        for (n, part) in parts.iter().enumerate() {
            part.set_visible(n == shown);
            part.set_position(0, if count > 0 { 128 } else { 88 });
        }
        if count > 0 {
            fields[0].focus();
        }
    };
    let first = old.as_ref().and_then(|r| asks(&r.when)).and_then(|ask| ASKS.iter().position(|a| a.0 == ask)).unwrap_or(0);
    kind.set_selected_index(first as u32);
    for (field, text) in fields.iter().zip(old.iter().flat_map(|r| values(&r.when))) {
        field.set_text(&text);
    }
    place(ASKS[first].0);
    kind.on_selection_changed(move |e| if let Some(ask) = ASKS.get(e.index as usize) {
        place(ask.0);
    });

    let [accept, cancel] = buttons(&win, HEIGHT, [t(if old.is_some() { "Apply" } else { "Add" }), t("Cancel")]);
    let run = Rc::new(move || {
        let Some(ask) = ASKS.get(kind.selected_index() as usize).map(|a| a.0) else { return };
        let when = match ask {
            Ask::Scale => scale(SCALES[scales.chosen.get().unwrap_or(0)]),
            Ask::Bar => bar(BARS[bars.chosen.get().unwrap_or(0)]),
            _ => match read(ask, &fields) {
                Ok(when) => when,
                Err((n, text)) => {
                    question::complain(text);
                    return fields[n].focus();
                }
            },
        };
        let look = if matches!(ask, Ask::Scale | Ask::Bar) { Look::default() } else { look.borrow().clone() };
        close(win);
        let a = app();
        if a.sheet != sheet {
            return;
        }
        let rule = Rule { areas: areas.clone(), when, look, order: 1, stop: false };
        match number {
            Some(n) => a.doc.change_rule(sheet, n, rule),
            None => a.doc.add_rule(sheet, rule),
        }
        changed();
    });
    cancel.on_click(move |_| close(win));
    for field in &fields {
        let run = run.clone();
        field.on_submit(move |_| run());
    }
    accept.on_click(move |_| run());
    win.on_key_down(move |k| if k.keycode == ui::KEY_ESCAPE {
        close(win);
    });
}

/// What the fields say, or the number of the wrong one and why.
fn read(ask: Ask, fields: &[ui::TextField; 2]) -> Result<When, (usize, &'static str)> {
    let a = app();
    let text = |n: usize| String::from(question::read(&fields[n]).trim());
    let value = |n: usize| match edit::operand(a.doc.book(), a.sheet, &text(n), a.grammar) {
        Ok(Some(formula)) => Ok(formula),
        Ok(None) => Err((n, t("Type a value first."))),
        Err(_) => Err((n, t("This formula is not complete or has a mistake."))),
    };
    Ok(match ask {
        Ask::Is(Relation::Between) => When::Is(Relation::Between, Vec::from([value(0)?, value(1)?])),
        Ask::Is(relation) => When::Is(relation, Vec::from([value(0)?])),
        Ask::Text(compare) => match text(0) {
            text if text.is_empty() => return Err((0, t("Type a value first."))),
            text => When::Text(compare, Arc::from(text)),
        },
        Ask::Top(largest) => match text(0).parse() {
            Ok(count @ 1..=1000) => When::Top { count, largest, percent: false },
            _ => return Err((0, t("Type a whole number from 1 to 1000."))),
        },
        Ask::Average(above) => When::Average { above },
        Ask::Twice => When::Twice,
        Ask::Once => When::Once,
        // The sign at the start may be missing
        Ask::Formula => match text(0) {
            text if text.is_empty() => return Err((0, t("Type a value first."))),
            text => match edit::operand(a.doc.book(), a.sheet, &format!("={}", text.trim_start_matches('=')), a.grammar) {
                Ok(Some(formula)) => When::Formula(formula),
                _ => return Err((0, t("This formula is not complete or has a mistake."))),
            },
        },
        Ask::Scale | Ask::Bar => return Err((0, "")),
    })
}
