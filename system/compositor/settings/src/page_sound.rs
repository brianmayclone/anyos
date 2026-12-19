//! Sound preferences for the current system output.
use alloc::format;
use anyos_std::{audio, i18n::t};
use libanyui_client as ui;
use ui::Widget;

use crate::layout;

pub fn build(parent: &ui::ScrollView, watch: &mut Option<MixerWatch>) -> u32 {
    let panel = ui::View::new();
    panel.set_dock(ui::DOCK_TOP);
    panel.set_auto_size(true);
    panel.set_color(layout::bg());
    layout::build_page_header(&panel, t("Sound"), t("Output, volume and audio devices"));

    let available = audio::audio_is_available();
    let card = layout::build_auto_card(&panel);
    let output = if available {
        t("System output")
    } else {
        t("No audio device available")
    };
    layout::build_info_row(&card, t("Output Device"), output, true);
    if available {
        layout::build_separator(&card);
        layout::build_info_row(&card, t("Sample Rate"), "48 kHz", false);
        layout::build_separator(&card);
        let status_row = layout::build_setting_row(&card, t("Status"), false);
        let status = ui::Label::new("");
        status.set_dock(ui::DOCK_FILL);
        status.set_margin(196, 12, 0, 12);
        status.set_text_color(layout::text_dim());
        status_row.add(&status);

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
                if current > 0 {
                    last_volume = current.min(100);
                }
                0
            } else {
                last_volume
            };
            audio::audio_set_volume(percent);
            slider.set_state(percent as u32);
            value.set_text(&format!("{} %", percent));
        });

        let title = ui::Label::new(t("Applications"));
        title.set_dock(ui::DOCK_TOP);
        title.set_size(600, 22);
        title.set_margin(26, 12, 24, 0);
        title.set_font_size(15);
        title.set_text_color(layout::text());
        panel.add(&title);
        let mut mixer = MixerWatch {
            timer: ui::set_timer_raw(400, refresh, 0),
            panel_id: panel.id(),
            status,
            playing: None,
            card: None,
            streams: alloc::vec::Vec::new(),
        };
        mixer.update();
        *watch = Some(mixer);
    }

    parent.add(&panel);
    panel.id()
}

struct Stream {
    pid: u32,
    slider: ui::Slider,
    value: ui::Label,
}

pub struct MixerWatch {
    timer: u32,
    panel_id: u32,
    status: ui::Label,
    playing: Option<bool>,
    card: Option<ui::Card>,
    streams: alloc::vec::Vec<Stream>,
}

impl Drop for MixerWatch {
    fn drop(&mut self) {
        ui::kill_timer(self.timer);
    }
}

extern "C" fn refresh(_: u32, _: u32, _: u64) {
    if let Some(watch) = crate::app().mixer_watch.as_mut() {
        watch.update();
    }
}

impl MixerWatch {
    fn update(&mut self) {
        let playing = audio::audio_is_playing();
        if self.playing != Some(playing) {
            self.status
                .set_text(if playing { t("Playing") } else { t("Idle") });
            self.playing = Some(playing);
        }

        let streams: alloc::vec::Vec<_> = (0..audio::MIXER_SLOTS)
            .filter_map(audio::mixer_stream)
            .collect();
        if self.card.is_some()
            && self
                .streams
                .iter()
                .map(|s| s.pid)
                .eq(streams.iter().map(|s| s.0))
        {
            for (s, (_, gain)) in self.streams.iter().zip(streams) {
                if s.slider.get_state() != gain as u32 {
                    s.slider.set_state(gain as u32);
                    s.value.set_text(&format!("{} %", gain));
                }
            }
            return;
        }

        if let Some(old) = self.card.take() {
            ui::Control::from_id(old.id()).remove();
        }
        let card = layout::build_auto_card(&ui::View::from_id(self.panel_id));
        self.streams.clear();
        if streams.is_empty() {
            layout::build_info_row(&card, t("Playback"), t("Idle"), true);
        } else {
            // Resolve display names only when the list changes. The kernel
            // checks the PID and user again on every gain change.
            const ENTRY: usize = 80;
            let mut list = alloc::vec![0u8; ENTRY * 512];
            let count = anyos_std::sys::sysinfo(1, &mut list);
            for (pid, gain) in streams {
                let name = list
                    .chunks_exact(ENTRY)
                    .take(count as usize)
                    .find(|e| e[..4] == pid.to_le_bytes())
                    .and_then(|e| core::str::from_utf8(e[8..32].split(|b| *b == 0).next()?).ok())
                    .filter(|s| !s.is_empty())
                    .unwrap_or("PID");
                let first = self.streams.is_empty();
                if !first {
                    layout::build_separator(&card);
                }
                let row = layout::build_setting_row(&card, &format!("{} · {}", name, pid), first);
                let value = ui::Label::new(&format!("{} %", gain));
                value.set_dock(ui::DOCK_RIGHT);
                value.set_size(52, 20);
                value.set_margin(12, 12, 0, 12);
                value.set_text_color(layout::text_dim());
                row.add(&value);
                let slider = ui::Slider::new(gain as u32);
                slider.set_dock(ui::DOCK_FILL);
                slider.set_margin(196, 10, 0, 10);
                row.add(&slider);
                let id = value.id();
                slider.on_value_changed(move |event| {
                    let gain = event.value.min(100) as u8;
                    if audio::mixer_set_gain(pid, gain) {
                        ui::Control::from_id(id).set_text(&format!("{} %", gain));
                    }
                });
                self.streams.push(Stream { pid, slider, value });
            }
        }
        self.card = Some(card);
    }
}
