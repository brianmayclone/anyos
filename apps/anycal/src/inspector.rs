//! The looks of the selected cells, at the right side of the window.
use crate::{app, bar, commands, fonts, menu, numbers, ui};
use alloc::{format, string::{String, ToString}, sync::Arc, vec::Vec};
use anyos_std::i18n::t;
use libsheet::{style::{Across, Border, Borders, Colour, Down, Stroke, Underline}, Area, At, Style};
use ui::Widget;

pub const WIDTH: u32 = 244;
pub const LEFT: i32 = 16;
pub const INNER: u32 = WIDTH - 2 * LEFT as u32;
/// Sizes in points.
const SIZES: [u32; 14] = [8, 9, 10, 11, 12, 14, 16, 18, 20, 24, 28, 36, 48, 72];

struct Toggle {
    button: ui::IconButton,
    glyph: &'static str,
    is: fn(&Style) -> bool,
    on: bool,
}

pub struct Inspector {
    /// Around the panel, for low windows
    scroll: ui::ScrollView,
    panel: ui::View,
    pub open: bool,
    number: ui::DropDown,
    font: ui::DropDown,
    size: ui::DropDown,
    ink: ui::ColorWell,
    fill: ui::ColorWell,
    wrap: ui::Checkbox,
    toggles: Vec<Toggle>,
    labels: Vec<(ui::Label, bool)>,
    fonts: Vec<String>,
    /// 1/100 points
    sizes: Vec<u32>,
    shown: Option<Style>,
}

/// Puts controls below each other.
pub struct Page<'a> {
    panel: &'a ui::View,
    pub y: i32,
    /// `true` for titles
    pub labels: Vec<(ui::Label, bool)>,
}
impl<'a> Page<'a> {
    pub fn new(panel: &'a ui::View) -> Self {
        Page { panel, y: 14, labels: Vec::new() }
    }
    fn label(&mut self, text: &str, title: bool, at: (i32, i32), width: u32) {
        let label = ui::Label::new(text);
        label.set_position(at.0, at.1);
        label.set_size(width, 18);
        label.set_font_size(if title { 13 } else { 12 });
        self.panel.add(&label);
        self.labels.push((label, title));
    }
    pub fn title(&mut self, text: &str) {
        self.label(text, true, (LEFT, self.y), INNER);
        self.y += 24;
    }
    pub fn put(&self, control: &impl Widget, x: i32, y: i32, w: u32) {
        let control = ui::Control::from_id(control.id());
        control.set_position(x, y);
        control.set_size(w, ui::bars::FIELD_H);
        self.panel.add_child(control.id());
    }
}

fn button(glyph: &str, tip: &str, run: impl Fn() + 'static) -> ui::IconButton {
    let button = ui::IconButton::new("");
    button.set_flat_style(true);
    button.set_system_icon(glyph, ui::IconType::Outline, ui::theme::colors().text, 19);
    button.set_tooltip(t(tip));
    button.on_click(move |_| {
        if crate::writing::finish() {
            run();
            app().board.canvas.focus();
        }
    });
    button
}

/// Changes the look, then the keys belong to the cells again.
fn look(change: impl FnMut(&mut Style)) {
    if crate::writing::finish() {
        commands::restyle(change);
    }
    app().board.canvas.focus();
}

impl Inspector {
    pub fn new(win: &ui::Window, open: bool) -> Self {
        let panel = ui::View::new();
        panel.set_position(0, 0);
        let mut page = Page::new(&panel);
        let mut toggles = Vec::new();

        page.title(t("Number"));
        let number = ui::DropDown::new(&kinds(false));
        page.put(&number, LEFT, page.y, INNER - 76);
        page.put(&button("minus", "Fewer decimals", || decimals(false)), LEFT + INNER as i32 - 68, page.y, 32);
        page.put(&button("plus", "More decimals", || decimals(true)), LEFT + INNER as i32 - 32, page.y, 32);
        number.on_selection_changed(|e| {
            let kind = e.index as usize;
            if kind < numbers::KINDS.len() {
                let code: Arc<str> = numbers::code(kind, app().doc.book().locale).into();
                look(|s| s.format = code.clone());
            }
        });

        page.y += 46;
        page.title(t("Font"));
        let font = ui::DropDown::new(&fonts::NAMES.join("|"));
        page.put(&font, LEFT, page.y, INNER - 76);
        font.on_selection_changed(|e| {
            if let Some(name) = app().inspector.fonts.get(e.index as usize).map(|n| Arc::<str>::from(n.as_str())) {
                look(|s| s.font.name = name.clone());
            }
        });
        let size = ui::DropDown::new("11");
        page.put(&size, LEFT + INNER as i32 - 68, page.y, 68);
        size.on_selection_changed(|e| {
            if let Some(&size) = app().inspector.sizes.get(e.index as usize) {
                look(|s| s.font.size = size);
            }
        });
        page.y += 38;
        let mut row = |page: &Page, x: i32, glyph: &'static str, tip: &str, is: fn(&Style) -> bool, run: fn()| {
            let button = button(glyph, tip, run);
            page.put(&button, LEFT + x, page.y, 32);
            toggles.push(Toggle { button, glyph, is, on: false });
        };
        row(&page, 0, "bold", "Bold (Ctrl+B)", |s| s.font.bold, || commands::run(menu::BOLD));
        row(&page, 36, "italic", "Italic (Ctrl+I)", |s| s.font.italic, || commands::run(menu::ITALIC));
        row(&page, 72, "underline", "Underline (Ctrl+U)", |s| s.font.underline != Underline::None, || commands::run(menu::UNDERLINE));
        row(&page, 108, "strikethrough", "Strikethrough", |s| s.font.strike, || commands::run(menu::STRIKE));
        page.y += 40;
        page.label(t("Text color"), false, (LEFT, page.y + 7), INNER - 52);
        let ink = ui::ColorWell::new();
        page.put(&ink, LEFT + INNER as i32 - 44, page.y, 44);
        ink.on_color_chosen(t("Text color"), ui::Palette::Strong, |colour| {
            let colour = colour & 0xff_ffff;
            look(|s| s.font.colour = Some(Colour::rgb(colour)));
        });
        page.y += 36;
        page.label(t("Fill colour"), false, (LEFT, page.y + 7), INNER - 88);
        let fill = ui::ColorWell::new();
        page.put(&button("x", "No background", || commands::restyle(|s| s.fill = None)), LEFT + INNER as i32 - 80, page.y, 32);
        page.put(&fill, LEFT + INNER as i32 - 44, page.y, 44);
        fill.on_color_chosen(t("Fill colour"), ui::Palette::Light, |colour| {
            let colour = colour & 0xff_ffff;
            look(|s| s.fill = Some(Colour::rgb(colour)));
        });

        page.y += 46;
        page.title(t("Borders"));
        let kinds: [(&str, &str, fn()); 5] = [
            ("border-all", "All borders", || borders(Lines::All)),
            ("border-outer", "Outer borders", || borders(Lines::Outer)),
            ("border-top", "Top border", || borders(Lines::Top)),
            ("border-bottom", "Bottom border", || borders(Lines::Bottom)),
            ("border-none", "No borders", || borders(Lines::None)),
        ];
        for (n, (glyph, tip, run)) in kinds.into_iter().enumerate() {
            page.put(&button(glyph, tip, run), LEFT + n as i32 * 36, page.y, 32);
        }

        page.y += 46;
        page.title(t("Alignment"));
        let mut row = |page: &Page, x: i32, glyph: &'static str, tip: &str, is: fn(&Style) -> bool, run: fn()| {
            let button = button(glyph, tip, run);
            page.put(&button, LEFT + x, page.y, 32);
            toggles.push(Toggle { button, glyph, is, on: false });
        };
        // A second click takes it back
        row(&page, 0, "align-left", "Align left", |s| s.align.across == Across::Left, || across(Across::Left));
        row(&page, 36, "align-center", "Center", |s| s.align.across == Across::Centre, || across(Across::Centre));
        row(&page, 72, "align-right", "Align right", |s| s.align.across == Across::Right, || across(Across::Right));
        page.y += 36;
        row(&page, 0, "layout-align-top", "Align top", |s| s.align.down == Down::Top, || commands::restyle(|s| s.align.down = Down::Top));
        row(&page, 36, "layout-align-middle", "Align middle", |s| s.align.down == Down::Middle, || commands::restyle(|s| s.align.down = Down::Middle));
        row(&page, 72, "layout-align-bottom", "Align bottom", |s| s.align.down == Down::Bottom, || commands::restyle(|s| s.align.down = Down::Bottom));
        page.y += 38;
        let wrap = ui::Checkbox::new(t("Wrap Text"));
        page.put(&wrap, LEFT, page.y, INNER);
        wrap.on_checked_changed(|e| {
            let on = e.checked;
            look(|s| s.align.wrap = on);
        });

        // Beside the scroll bar, below the last control
        panel.set_size(WIDTH - 12, page.y as u32 + 42);
        let scroll = ui::ScrollView::new();
        scroll.set_dock(ui::DOCK_RIGHT);
        scroll.set_size(WIDTH, 300);
        scroll.add(&panel);
        win.add(&scroll);
        let inspector = Inspector { scroll, panel, open, number, font, size, ink, fill, wrap, toggles, labels: page.labels, fonts: Vec::new(), sizes: Vec::new(), shown: None };
        inspector.paint();
        inspector
    }
    fn paint(&self) {
        paint(&self.scroll, &self.panel, &self.labels);
    }
    /// After the design changed between light and dark.
    pub fn colours(&mut self) {
        self.paint();
        app().charts.paint();
        self.shown = None;
    }
}

pub fn paint(scroll: &ui::ScrollView, panel: &ui::View, labels: &[(ui::Label, bool)]) {
    let c = ui::theme::colors();
    scroll.set_color(c.sidebar_bg);
    panel.set_color(c.sidebar_bg);
    for (label, title) in labels {
        label.set_text_color(if *title { c.text } else { c.text_secondary });
    }
}

/// `other` adds a line for a format that has no name.
fn kinds(other: bool) -> String {
    let mut names: Vec<&str> = numbers::KINDS.iter().map(|k| t(k)).collect();
    if other {
        names.push(t("Custom"));
    }
    names.join("|")
}

fn decimals(more: bool) {
    let code = &app().style().format;
    let code: Arc<str> = numbers::decimals(code, more).into();
    commands::restyle(|s| s.format = code.clone());
}

fn across(to: Across) {
    let to = if app().style().align.across == to { Across::General } else { to };
    commands::restyle(|s| s.align.across = to);
}

#[derive(Clone, Copy, PartialEq)]
enum Lines {
    All,
    Outer,
    Top,
    Bottom,
    None,
}

fn borders(lines: Lines) {
    let a = app();
    let line = Some(Border { stroke: Stroke::Thin, colour: None });
    let areas = a.board.selection.areas.clone();
    let sheet = a.sheet;
    a.doc.together(|doc| draw_borders(doc, sheet, areas, lines, line));
    crate::changed();
}

fn draw_borders(doc: &mut libsheet::edit::Document, sheet: libsheet::SheetId, areas: Vec<Area>, lines: Lines, line: Option<Border>) {
    let mut set = |areas: &[Area], change: &mut dyn FnMut(&mut Borders)| doc.restyle(sheet, areas, &mut |s| change(&mut s.borders));
    match lines {
        Lines::None => set(&areas, &mut |b| *b = Borders::default()),
        Lines::All => set(&areas, &mut |b| *b = Borders { left: line, right: line, top: line, bottom: line }),
        _ => {
            for area in areas {
                let (f, l) = (area.first, area.last);
                if lines != Lines::Bottom {
                    set(&[Area::new(f, At::new(f.row, l.column))], &mut |b| b.top = line);
                }
                if lines != Lines::Top {
                    set(&[Area::new(At::new(l.row, f.column), l)], &mut |b| b.bottom = line);
                }
                if lines == Lines::Outer {
                    set(&[Area::new(f, At::new(l.row, f.column))], &mut |b| b.left = line);
                    set(&[Area::new(At::new(f.row, l.column), l)], &mut |b| b.right = line);
                }
            }
        }
    }
}

pub fn toggle() {
    let i = &mut app().inspector;
    i.open = !i.open;
    crate::moved();
}

/// Shows the look of the active cell.
pub fn refresh() {
    let a = app();
    // A chart has looks of its own
    let chart = a.inspector.open && crate::chart_panel::refresh();
    a.charts.scroll.set_visible(chart);
    a.inspector.scroll.set_visible(a.inspector.open && !chart);
    let style = a.style().clone();
    let i = &mut a.inspector;
    if !i.open || i.shown.as_ref() == Some(&style) {
        return;
    }
    let kind = numbers::kind(&style.format);
    i.number.set_items(&kinds(kind.is_none()));
    i.number.set_selected_index(kind.unwrap_or(numbers::KINDS.len()) as u32);

    // A font of the file that is not installed is named all the same
    i.fonts = fonts::NAMES.iter().map(|n| n.to_string()).collect();
    // Files name it like this too when nothing was chosen
    let name = if style.font.name.is_empty() { "Calibri" } else { &style.font.name };
    let font = i.fonts.iter().position(|n| n.eq_ignore_ascii_case(name)).unwrap_or_else(|| {
        i.fonts.push(name.to_string());
        i.fonts.len() - 1
    });
    i.font.set_items(&i.fonts.iter().map(|n| n.replace('|', " ")).collect::<Vec<_>>().join("|"));
    i.font.set_selected_index(font as u32);

    i.sizes = SIZES.iter().map(|s| s * 100).collect();
    let size = i.sizes.binary_search(&style.font.size).unwrap_or_else(|at| {
        i.sizes.insert(at, style.font.size);
        at
    });
    let point = a.doc.book().locale.decimal;
    let name = |s: &u32| match s % 100 {
        0 => format!("{}", s / 100),
        rest => format!("{}{point}{}", s / 100, format!("{rest:02}").trim_end_matches('0')),
    };
    i.size.set_items(&i.sizes.iter().map(name).collect::<Vec<_>>().join("|"));
    i.size.set_selected_index(size as u32);

    let c = ui::theme::colors();
    i.ink.set_selected_color(style.font.colour.map_or(c.text, |c| 0xff00_0000 | c.rgb));
    i.fill.set_selected_color(style.fill.map_or(0xffff_ffff, |c| 0xff00_0000 | c.rgb));
    i.wrap.set_state(style.align.wrap as u32);
    for toggle in &mut i.toggles {
        let on = (toggle.is)(&style);
        if toggle.on != on || i.shown.is_none() {
            toggle.on = on;
            bar::mark(&toggle.button, toggle.glyph, on);
        }
    }
    i.shown = Some(style);
}
