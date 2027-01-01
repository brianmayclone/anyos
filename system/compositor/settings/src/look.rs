//! The pictures of the light and the dark design.
//!
//! The setup and the Display page offer the same choice with them.

use crate::keep_focus::{self, Choice};
use anyos_std::i18n::t;
use libanyui_client as ui;
use ui::Widget;

/// The height of a picture.
pub fn height(wide: u32) -> u32 {
    wide * 142 / 220
}

/// Two pictures beside each other with their names below, each `wide`. The
/// first one is at `x`, `y`. `ground` is the colour behind them.
pub fn choice(page: &ui::View, (x, y): (i32, i32), wide: u32, gap: u32, ground: u32, pick: fn(bool)) {
    for (n, light) in [true, false].into_iter().enumerate() {
        picture(page, (x + n as i32 * (wide + gap) as i32, y), wide, ground, light, pick);
    }
}

/// The picture of the light or of the dark design with its name below.
pub fn picture(page: &ui::View, (x, y): (i32, i32), wide: u32, ground: u32, value: bool, pick: fn(bool)) {
    let tc = ui::theme::colors();
    let size = (wide, height(wide));
    let (name, bytes): (&str, &[u8]) = if value {
        ("Light", include_bytes!("introduction/look-light.png"))
    } else {
        ("Dark", include_bytes!("introduction/look-dark.png"))
    };
    let chosen = value == ui::theme::is_light();
    // A ring around the chosen picture
    for (edge, radius, color) in [(5, 14, if chosen { tc.accent } else { ground }), (2, 12, ground)] {
        let ring = ui::View::new();
        ring.set_position(x - edge, y - edge);
        ring.set_size(size.0 + 2 * edge as u32, size.1 + 2 * edge as u32);
        ring.set_style(ui::STYLE_RADIUS, radius);
        ring.set_color(color);
        page.add(&ring);
    }
    let image = ui::ImageView::new(size.0, size.1);
    image.set_position(x, y);
    if let Some(picture) = ui::Icon::from_bytes(bytes) {
        picture.apply_to(&image);
    }
    image.set_scale_mode(ui::SCALE_STRETCH);
    page.add(&image);
    let caption = ui::Label::new(t(name));
    caption.set_position(x, y + 16 + size.1 as i32);
    caption.set_size(size.0, 24);
    caption.set_font_size(15);
    caption.set_text_align(ui::TEXT_ALIGN_CENTER);
    caption.set_text_color(if chosen { tc.text } else { tc.text_secondary });
    page.add(&caption);
    let choose = move || {
        if ui::theme::is_light() != value {
            pick(value);
        }
    };
    let hit = ui::Label::new("");
    hit.set_position(x, y);
    hit.set_size(size.0, size.1 + 14);
    hit.on_click(move |_| choose());
    page.add(&hit);
    // The name is a button, so the keyboard reaches the choice.
    let name = ui::IconButton::new("");
    name.set_flat_style(true);
    name.set_position(x, y + 14 + size.1 as i32);
    name.set_size(size.0, 28);
    name.on_click(move |_| choose());
    page.add(&name);
    keep_focus::add(Choice::Design, name.id(), chosen);
}
