use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::i18n::t;

use crate::events::ColorSelectedEvent;
use crate::{events, lib, theme, Button, ColorPickerDialog, Control, View, Widget, Window, KIND_COLOR_WELL};
use crate::{KEY_ESCAPE, WIN_FLAG_NOT_RESIZABLE, WIN_FLAG_NO_MAXIMIZE, WIN_FLAG_NO_MINIMIZE};

leaf_control!(ColorWell, KIND_COLOR_WELL);

/// For letters and lines: greys, then strong and dark ones in the same order.
const STRONG: [u32; 24] = [
    0x000000, 0x404040, 0x6B6B6B, 0x969696, 0xC4C4C4, 0xFFFFFF, 0xD92D20, 0xE8710A, 0xB58900, 0x2E8B3D, 0x1866DE, 0x7A3FC0,
    0x8F1D14, 0x9A4A06, 0x7A5C00, 0x1D5C28, 0x0F4496, 0x512A80, 0xC2185B, 0x00838F, 0x5D4037, 0x37474F, 0x558B2F, 0x3949AB,
];
/// Light ones that text can be read on.
const LIGHT: [u32; 12] = [
    0xFFF27A, 0xFFD699, 0xFFC2BD, 0xF7C1DC, 0xDCCBF5, 0xBFD9FF, 0xB5EAEA, 0xC3EBC0, 0xE3EFA8, 0xEADCCB, 0xE4E7EB, 0xFFFFFF,
];
const COLUMNS: usize = 6;
const MARGIN: i32 = 20;

/// The colours that a color well offers.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Palette {
    /// For text and lines
    Strong,
    /// For what is behind a text
    Light,
    /// Both
    All,
}

impl ColorWell {
    pub fn new() -> Self {
        let id = (lib().create_control)(KIND_COLOR_WELL, core::ptr::null(), 0);
        Self {
            ctrl: Control { id },
        }
    }

    pub fn set_selected_color(&self, color: u32) {
        (lib().set_state)(self.ctrl.id, color);
    }

    pub fn get_selected_color(&self) -> u32 {
        (lib().get_state)(self.ctrl.id)
    }

    /// Runs on a click, with the color that is shown. The program asks for a new one
    /// itself. With `on_color_chosen` the color well does that.
    pub fn on_color_selected(&self, mut f: impl FnMut(&ColorSelectedEvent) + 'static) {
        let (thunk, ud) = events::register(move |id, _| {
            let color = Control::from_id(id).get_state();
            f(&ColorSelectedEvent { id, color });
        });
        (lib().on_click_fn)(self.ctrl.id, thunk, ud);
    }

    /// A click opens a window with colors. `f` runs when one was chosen, with its
    /// 0xFFRRGGBB value, and the color well shows it.
    pub fn on_color_chosen(&self, title: &str, palette: Palette, f: impl Fn(u32) + 'static) {
        let title = String::from(title);
        let well = *self;
        let chosen: Rc<dyn Fn(u32)> = Rc::new(move |color| {
            well.set_selected_color(color);
            f(color);
        });
        let (thunk, ud) = events::register(move |_, _| choose(&title, palette, well, chosen.clone()));
        (lib().on_click_fn)(self.ctrl.id, thunk, ud);
    }
}

fn choose(title: &str, palette: Palette, well: ColorWell, chosen: Rc<dyn Fn(u32)>) {
    let tc = theme::colors();
    let colors: Vec<u32> = match palette {
        Palette::Strong => STRONG.to_vec(),
        Palette::Light => LIGHT.to_vec(),
        Palette::All => [&STRONG[..], &LIGHT[..]].concat(),
    };
    let height = colors.len().div_ceil(COLUMNS) as i32 * 38 + 18;
    let width = 2 * MARGIN as u32 + COLUMNS as u32 * 44 - 8;
    let flags = WIN_FLAG_NOT_RESIZABLE | WIN_FLAG_NO_MINIMIZE | WIN_FLAG_NO_MAXIMIZE;
    let win = Window::new_with_flags(title, -1, -1, width, height as u32 + 50, flags);
    win.set_color(tc.window_bg);
    (lib().set_modal)(win.id(), well.id());
    let now = well.get_selected_color();
    let mut first = None;
    for (n, color) in colors.iter().enumerate() {
        let color = 0xFF00_0000 | color;
        let (x, y) = (MARGIN + (n % COLUMNS) as i32 * 44, 18 + (n / COLUMNS) as i32 * 38);
        // Arrow keys lead from cell to cell, which shows the focus around the ring.
        let cell = View::new();
        cell.set_position(x - 4, y - 4);
        cell.set_size(44, 36);
        // The ring shows the color of now, and light colors on white.
        let ring = View::new();
        ring.set_position(2, 2);
        ring.set_size(40, 32);
        ring.set_color(if color == now { tc.accent } else { tc.separator });
        cell.add(&ring);
        let swatch = View::new();
        swatch.set_position(2, 2);
        swatch.set_size(36, 28);
        swatch.set_color(color);
        ring.add(&swatch);
        let chosen = chosen.clone();
        cell.on_click(move |_| {
            win.destroy();
            chosen(color);
        });
        win.add(&cell);
        if n == 0 || color == now {
            first = Some(cell);
        }
    }
    let other = Button::new(t("Other Color..."));
    other.set_position(MARGIN, height);
    other.set_size(width - 2 * MARGIN as u32, 30);
    win.add(&other);
    other.on_click(move |_| {
        win.destroy();
        let chosen = chosen.clone();
        ColorPickerDialog::show(&format!("#{:08X}", 0xFF00_0000 | now), move |value| {
            let Ok(color) = u32::from_str_radix(value.trim().trim_start_matches('#'), 16) else { return false };
            chosen(0xFF00_0000 | color);
            true
        });
    });
    if let Some(cell) = first {
        cell.focus();
    }
    win.on_key_down(move |key| {
        if key.keycode == KEY_ESCAPE {
            win.destroy();
        }
    });
}
