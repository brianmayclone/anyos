//! A graphics driver that did not work, with the way to try it again. Without
//! one the page has no such card.
use crate::layout;
use alloc::format;
use anyos_std::{i18n::t, process, sys};
use libanyui_client as ui;
use libdevices::about::{self, Shown};
use ui::Widget;

pub(super) fn build(panel: &ui::View) {
    let failed = sys::driver_targets().into_iter().filter(|d| !d.usb && d.class[0] == 3).filter_map(|d| {
        (about::shown(d.place, d.id) == Shown::Failed).then(|| Some((d.place, about::about(d.id)?)))?
    });
    for ([bus, slot, function], about) in failed {
        let card = layout::build_auto_card(panel);
        let name = format!("{} {}", about.provider, about.version);
        layout::build_info_row(&card, t("Graphics driver switched off"), name.trim(), true);
        layout::build_separator(&card);
        let row = layout::build_setting_row(&card, t("anyOS uses the previous display."), false);
        let word = t("Try again");
        let button = ui::Button::new(word);
        button.set_dock(ui::DOCK_RIGHT);
        button.set_margin(0, 8, 0, 8);
        button.set_size((ui::measure_text(word, 0, 13).0 + 32).max(104), 28);
        button.on_click(move |_| {
            let command = format!("Settings --graphics-driver {bus:02x}:{slot:02x}.{function}");
            let window = process::spawn("/Applications/Settings.app/Settings", &command);
            if window != 0 && window != u32::MAX {
                process::detach(window);
            }
        });
        row.add(&button);
    }
}
