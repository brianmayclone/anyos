//! Search disclosure and per-account privacy settings. Only activating the
//! current query sends it to the online catalog. Editing the field stays local.
use super::*;

pub(super) fn search(state: &AppState, x: i32, y: i32, w: u32) {
    if !state.market.enabled || state.search.trim().is_empty() || w == 0 {
        return;
    }
    let idle = !state.market.busy() && state.market.message.is_empty();
    let retry = !state.market.busy()
        && matches!(
            state.market.message,
            "Microsoft Store unavailable" | "Microsoft Store search timed out"
        );
    let caption = if idle {
        t("Search Microsoft Store")
    } else if state.market.message.is_empty() {
        t("Cancelling search…")
    } else {
        t(state.market.message)
    };
    let retry_text;
    let caption = if retry {
        retry_text = format!("{} · {}", t("Retry"), caption);
        &retry_text
    } else {
        caption
    };
    let actionable = idle || retry;
    let available = if actionable { w.saturating_sub(20) } else { w };
    let size = if ui::measure_text(caption, 0, 13).0 > available { 12 } else { 13 };
    let shown = fit(caption, available, size);
    if actionable {
        let button = ui::Button::new(&shown);
        button.set_position(x, y);
        button.set_font_size(size.into());
        button.set_size((ui::measure_text(&shown, 0, size).0 + 20).min(w), 27);
        button.set_tooltip(caption);
        let query = state.search.clone();
        button.on_click(move |_| {
            let state = crate::app();
            if state.search == query
                && state.market.enabled
                && !state.market.busy()
                && (state.market.message.is_empty() || retry)
                && state.detail.is_none()
            {
                state.market.start(&state.search);
                state.filter();
            }
        });
        state.content.add(&button);
    } else {
        let label = text(&shown, x, y, w, size.into(), ui::theme::colors().text_secondary, false);
        label.set_size(w, 27);
        label.set_tooltip(caption);
        state.content.add(&label);
    }
}

fn dismiss_settings(id: u32) {
    let settings = &mut crate::app().market_settings;
    if settings.as_ref().is_some_and(|win| win.id() == id) {
        *settings = None;
        ui::Window::from_id(id).destroy();
    }
}

pub fn settings() {
    let state = crate::app();
    if let Some(window) = &state.market_settings {
        window.move_to(-1, -1);
        return;
    }

    let tc = ui::theme::colors();
    let notice = t("Searches start on this device. Clicking “Search Microsoft Store” sends your search term to Microsoft and searches the German catalog.");
    let lines = crate::layout::wrap(notice, 392, |s| ui::measure_text(s, 0, 13).0);
    let height = 158 + lines.len() as u32 * 19;
    let win = ui::Window::new(t("Store settings"), -1, -1, 456, height);
    win.set_color(tc.window_bg);
    win.set_min_size(456, height);
    win.set_modal(&state.win);
    let option = ui::Checkbox::new(t("Allow Microsoft Store searches"));
    option.set_position(21, 15);
    option.set_size(414, 27);
    option.set_state(state.market.enabled as u32);
    win.add(&option);
    for (n, line) in lines.iter().enumerate() {
        win.add(&text(
            line,
            43,
            46 + 19 * n as i32,
            392,
            13,
            tc.text_secondary,
            false,
        ));
    }
    option.on_checked_changed(|event| {
        let state = crate::app();
        if event.checked == state.market.enabled {
            return;
        }
        if !state.market.enable(event.checked) {
            ui::Control::from_id(event.id).set_state(state.market.enabled as u32);
            ui::MessageBox::show(
                ui::MessageBoxType::Alert,
                t("Could not save search settings."),
                None,
            );
            return;
        }
        let page = state.page;
        let detail = state.shown();
        state.filter();
        state.page = page;
        if detail.is_some() {
            state.show(detail);
        } else if page != 0 {
            state.render();
        }
    });
    let terms = ui::Button::new(t("Terms of use"));
    terms.set_size((ui::measure_text(t("Terms of use"), 0, 13).0 + 28).max(120), 28);
    terms.set_position(21, height as i32 - 93);
    let owner = win.clone();
    terms.on_click(move |_| libstoreterms::show(&owner));
    win.add(&terms);
    let close = ui::Button::new(t("Close"));
    close.set_size(100, 28);
    close.set_position(335, height as i32 - 49);
    win.add(&close);
    let id = win.id();
    close.on_click(move |_| dismiss_settings(id));
    win.on_key_down(move |event| {
        if event.keycode == ui::KEY_ESCAPE {
            dismiss_settings(id);
        }
    });
    win.on_close(move |_| {
        let settings = &mut crate::app().market_settings;
        if settings.as_ref().is_some_and(|win| win.id() == id) {
            *settings = None;
        }
    });
    state.market_settings = Some(win);
}
