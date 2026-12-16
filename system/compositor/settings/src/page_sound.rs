//! Sound preferences for the current system output.
use alloc::format;
use anyos_std::{audio, i18n::t};
use libanyui_client as ui;
use ui::Widget;

use crate::layout;

pub fn build(parent: &ui::ScrollView) -> u32 {
    let panel = ui::View::new();
    panel.set_dock(ui::DOCK_TOP);
    panel.set_auto_size(true);
    panel.set_color(layout::bg());
    layout::build_page_header(&panel, t("Sound"), t("Output, volume and audio devices"));

    let available = audio::audio_is_available();
    let card = layout::build_auto_card(&panel);
    let output = if available { t("System output") } else { t("No audio device available") };
    layout::build_info_row(&card, t("Output Device"), output, true);
    if available {
        layout::build_separator(&card);
        layout::build_info_row(&card, t("Sample Rate"), "48 kHz", false);
        layout::build_separator(&card);
        let playback = if audio::audio_is_playing() { t("Playing") } else { t("Idle") };
        layout::build_info_row(&card, t("Status"), playback, false);

        let card = layout::build_auto_card(&panel);
        let row = layout::build_setting_row(&card, t("Volume"), true);
        let volume = audio::audio_get_volume().min(100);
        let value = ui::Label::new(&format!("{} %", volume));
        value.set_dock(ui::DOCK_RIGHT);
        value.set_size(52, 20);
        value.set_margin(12, 12, 0, 12);
        value.set_text_color(layout::text_dim());
        row.add(&value);
        let slider = ui::Slider::new(volume as u32);
        slider.set_dock(ui::DOCK_FILL);
        slider.set_margin(196, 10, 0, 10);
        row.add(&slider);
        layout::build_separator(&card);
        let row = layout::build_setting_row(&card, t("Mute"), false);
        let mute = layout::add_toggle_to_row(&row, volume == 0);
        slider.on_value_changed(move |event| {
            let percent = event.value.min(100);
            audio::audio_set_volume(percent as u8);
            value.set_text(&format!("{} %", percent));
            mute.set_state(u32::from(percent == 0));
        });
        let mut last_volume = if volume == 0 { 50 } else { volume };
        mute.on_checked_changed(move |event| {
            let percent = if event.checked {
                let current = audio::audio_get_volume();
                if current > 0 { last_volume = current.min(100); }
                0
            } else {
                last_volume
            };
            audio::audio_set_volume(percent);
            slider.set_state(percent as u32);
            value.set_text(&format!("{} %", percent));
        });
    }

    parent.add(&panel);
    panel.id()
}
