//! A page for computers whose own keyboard or touchpad stays silent. It comes
//! up by itself while nothing has been typed or moved, so it needs no input,
//! and holds everything a photo has to show. It never lists serial numbers.
use crate::{app, helpers, state::*, tools, view};
use anyos_std::{format, i18n::t, sys, String, Vec};
use core::cell::RefCell;
use libanyui_client as ui;
use ui::Widget;

/// Seconds without any input before the page comes up
const PATIENCE_MS: u32 = 20_000;
const LINES: usize = 15;
/// Sizes on a small screen. The window grows with the screen, so that a photo
/// of the whole screen stays legible.
const LINE_H: i32 = 17;
const SMALL: u32 = 12;
const LEFT: i32 = 28;
const WIDTH: u32 = WIN_W - 2 * LEFT as u32;

/// Percent of the usual size of the window that this screen has room for
fn room(screen: (u32, u32)) -> u32 {
    (screen.0 * 92 / WIN_W).min(screen.1.saturating_sub(80) * 100 / WIN_H).clamp(100, 400)
}

/// Bits of sysinfo 21 beyond the state of the PS/2 controller
const KEY_SEEN: u32 = 1 << 7;
const KEYBOARD: u32 = 1 << 5;
const PAD_FOUND: u32 = 1 << 19;
const PAD_READY: u32 = 1 << 20;
const PAD_MOVED: u32 = 1 << 21;
const USB_KEYBOARD: u32 = 1 << 22;
const USB_POINTER: u32 = 1 << 23;
const ANY_INPUT: u32 = 1 << 24;

struct Check {
    page: ui::View,
    scale: u32,
    title: ui::Label,
    hint: [ui::Label; 4],
    rows: [(ui::ImageView, ui::Label); 3],
    details: Vec<ui::Label>,
    close: ui::Button,
    /// Opened from the menu, so it stays until it is closed.
    asked: bool,
    open: bool,
    /// Also in German
    both: bool,
    shown: [Option<bool>; 3],
    last: String,
}

struct Shared(RefCell<Option<Check>>);
// The user interface has one thread.
unsafe impl Sync for Shared {}
static CHECK: Shared = Shared(RefCell::new(None));

fn flags() -> Option<u32> {
    Some(sys::sysinfo(21, &mut [])).filter(|&f| f != u32::MAX)
}

fn label(page: &ui::View, color: u32) -> ui::Label {
    let v = ui::Label::new("");
    v.set_color(0);
    v.set_text_color(color);
    page.add(&v);
    v
}

/// Add the page above everything else in the window and start to watch.
pub fn install(win: &ui::Window) {
    if flags().is_none() {
        return;
    }
    let tc = ui::theme::colors();
    let page = ui::View::new();
    page.set_color(tc.window_bg);
    page.set_visible(false);
    win.add(&page);
    let title = label(&page, tc.text);
    title.set_font(1);
    let hint = core::array::from_fn(|_| label(&page, tc.text));
    let rows = core::array::from_fn(|_| {
        let mark = ui::ImageView::new(18, 18);
        page.add(&mark);
        (mark, label(&page, tc.text))
    });
    let details = (0..LINES).map(|_| label(&page, tc.text)).collect();
    let close = ui::Button::new(t("Close"));
    close.on_click(|_| hide());
    page.add(&close);
    *CHECK.0.borrow_mut() = Some(Check {
        page,
        scale: 100,
        title,
        hint,
        rows,
        details,
        close,
        asked: false,
        open: false,
        both: false,
        shown: [None; 3],
        last: String::new(),
    });
    let start = sys::uptime_ms();
    ui::set_timer(500, move || tick(start));
}

fn tick(start: u32) {
    let Some(flags) = flags() else { return };
    let mut check = CHECK.0.borrow_mut();
    let Some(c) = check.as_mut() else { return };
    if c.open {
        if !c.asked && flags & ANY_INPUT != 0 {
            c.hide();
        } else {
            c.update(flags);
        }
    } else if flags & ANY_INPUT == 0
        && app().page == Page::Welcome
        && sys::uptime_ms().wrapping_sub(start) >= PATIENCE_MS
    {
        c.show(flags, false);
    }
}

fn hide() {
    if let Some(c) = CHECK.0.borrow_mut().as_mut() {
        c.hide();
    }
}

/// Keys pressed to try the keyboard must not reach the page below.
pub fn testing() -> bool {
    CHECK.0.borrow().as_ref().is_some_and(|c| c.open && c.asked)
}

/// Tab stays on this page, and Escape leaves it.
pub fn key(code: u32) {
    if code == ui::KEY_ESCAPE {
        hide();
    } else if let Some(c) = CHECK.0.borrow().as_ref() {
        c.close.focus();
    }
}

/// From the menu, for example with a USB mouse
pub fn open() {
    let Some(flags) = flags() else { return };
    if let Some(c) = CHECK.0.borrow_mut().as_mut() {
        c.show(flags, true);
    }
}

impl Check {
    fn hide(&mut self) {
        if core::mem::take(&mut self.open) {
            self.page.set_visible(false);
            self.resize(100);
        }
    }

    /// Size of the window in percent, in the middle of the screen
    fn resize(&mut self, scale: u32) {
        let (w, h) = (WIN_W * scale / 100, WIN_H * scale / 100);
        let screen = ui::screen_size();
        app().win.resize(w, h);
        app().win.move_to((screen.0.saturating_sub(w) / 2) as i32, (screen.1.saturating_sub(h) / 2) as i32);
        self.scale = scale;
        self.page.set_size(w, h);
    }

    fn arrange(&self) {
        let s = |v: i32| v * self.scale as i32 / 100;
        let place = |v: &ui::Label, x: i32, y: i32, size: u32| {
            v.set_position(s(x), s(y));
            v.set_size(s(LEFT + WIDTH as i32 - x) as u32, s(size as i32 + 6) as u32);
            v.set_font_size(s(size as i32) as u32);
        };
        place(&self.title, LEFT, 16, 21);
        for (i, v) in self.hint.iter().enumerate() {
            place(v, LEFT, 48 + 19 * i as i32, 13);
        }
        // Without the second language the rest moves up.
        let top = if self.both { 130 } else { 92 };
        for (i, (mark, text)) in self.rows.iter().enumerate() {
            let y = top + 23 * i as i32;
            mark.set_position(s(LEFT), s(y));
            mark.set_size(s(18) as u32, s(18) as u32);
            place(text, LEFT + 28, y, 13);
        }
        for (i, v) in self.details.iter().enumerate() {
            place(v, LEFT, top + 78 + LINE_H * i as i32, SMALL);
        }
        // Buttons keep their size, like everywhere else.
        self.close.set_size(96, 32);
        self.close.set_position(s(WIN_W as i32 - LEFT) - 96, s(16));
    }

    fn show(&mut self, flags: u32, asked: bool) {
        self.asked = asked;
        self.open = true;
        self.shown = [None; 3];
        self.last.clear();
        self.close.set_text(t("Close"));
        self.close.set_visible(asked);
        self.title.set_text(t(if asked { "Keyboard and touchpad" } else { "No input received yet" }));
        // The photo comes first: the page closes when a USB device is used.
        let help = [
            t("Press a key or move the pointer."),
            t("If nothing happens, take a photo of this page. Then connect a USB keyboard or mouse to continue."),
        ];
        // Nobody could choose a language without input.
        let german = [
            "Drücke eine Taste oder bewege den Zeiger.",
            "Passiert nichts, fotografiere diese Seite. Danach geht es mit USB-Tastatur oder -Maus weiter.",
        ];
        let both = !asked && LANGUAGE.load(core::sync::atomic::Ordering::Acquire) == 0;
        for (i, line) in help.iter().chain(&german).enumerate() {
            self.hint[i].set_text(if i < 2 || both { line } else { "" });
        }
        self.both = both;
        self.resize(room(ui::screen_size()));
        self.arrange();
        self.update(flags);
        self.page.set_visible(true);
        if asked {
            self.close.focus();
        }
    }

    fn update(&mut self, flags: u32) {
        let has = |bit| flags & bit != 0;
        let usb = match (has(USB_KEYBOARD), has(USB_POINTER)) {
            (true, true) => "USB keyboard and mouse connected",
            (true, false) => "USB keyboard connected",
            (false, true) => "USB mouse connected",
            _ => "No USB keyboard or mouse connected",
        };
        let state = [
            if has(KEY_SEEN) {
                (true, "Built-in keyboard works")
            } else if has(KEYBOARD) {
                (false, "Built-in keyboard found, but no key has arrived")
            } else {
                (false, "Built-in keyboard not found")
            },
            if has(PAD_MOVED) && has(PAD_READY) {
                (true, "Touchpad works")
            } else if has(PAD_READY) {
                (false, "Touchpad ready, but no movement has arrived")
            } else if has(PAD_FOUND) {
                (false, "Touchpad found, but it does not answer")
            } else if has(PAD_MOVED) {
                // A mouse, a pointing stick or a touchpad that acts as a mouse
                (true, "Pointer works")
            } else {
                (false, "Touchpad not found")
            },
            (has(USB_KEYBOARD | USB_POINTER), usb),
        ];
        let color = ui::theme::colors().text;
        for (((mark, text), shown), (good, what)) in self.rows.iter().zip(&mut self.shown).zip(state) {
            if *shown != Some(good) {
                *shown = Some(good);
                view::symbol(mark, if good { "circle-check" } else { "alert-circle" }, color, 18 * self.scale / 100);
            }
            text.set_text(t(what));
        }
        let report = details(flags);
        if report == self.last {
            return;
        }
        let mut lines = report.lines();
        for row in &self.details {
            row.set_text(lines.next().unwrap_or(""));
        }
        self.last = report;
    }
}

/// The technical part in small print: what decides where the input got stuck
fn details(flags: u32) -> String {
    let mut lines: Vec<String> = Vec::new();
    lines.push(format!(
        "anyOS {} · {} · input {:08X} · port 64 {:02X}",
        env!("ANYOS_VERSION"),
        if helpers::is_uefi_boot() { "UEFI" } else { "BIOS" },
        flags,
        flags >> 8 & 255
    ));
    // The most important ones first, in case there are too many.
    for (markers, limit) in [
        (&["[ACPI] events", "PS/2 keyboard set up again"][..], 2),
        (&["PS/2 FADT", "PS/2 port:", "PS/2 keyboard initialized", "PS/2 ACPI:"][..], 4),
        (&["LPSS BAR0 before UEFI"][..], 1),
        (&["I2C-HID"][..], 8),
        (&["AML region:"][..], 1),
        (&["AML attach:"][..], 1),
    ] {
        lines.extend(tools::log_lines(markers, limit));
    }
    lines.truncate(LINES);
    for line in &mut lines {
        while ui::measure_text(line, 0, SMALL as u16).0 > WIDTH {
            line.pop();
        }
    }
    lines.join("\n")
}
