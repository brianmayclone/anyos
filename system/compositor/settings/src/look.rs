//! The pictures of the light and the dark design.
//!
//! The setup and the Display page offer the same choice with them.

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
    let tc = ui::theme::colors();
    let light = ui::theme::is_light();
    let size = (wide, height(wide));
    let looks: [(&str, &[u8], bool); 2] = [
        ("Light", include_bytes!("introduction/look-light.png"), true),
        ("Dark", include_bytes!("introduction/look-dark.png"), false),
    ];
    for (n, (name, picture, value)) in looks.into_iter().enumerate() {
        let x = x + n as i32 * (wide + gap) as i32;
        let chosen = value == light;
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
        if let Some(picture) = ui::Icon::from_bytes(picture) {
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
        let hit = ui::Label::new("");
        hit.set_position(x, y);
        hit.set_size(size.0, size.1 + 40);
        hit.on_click(move |_| {
            if ui::theme::is_light() != value {
                pick(value);
            }
        });
        page.add(&hit);
    }
}
