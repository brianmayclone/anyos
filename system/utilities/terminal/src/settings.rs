//! The settings window with profiles, colours, aliases and variables.

use anyos_std::{String, Vec, format};
use libanyui_client::Widget;
use libanyui_client as anyui;

use crate::{app, redraw};
use crate::profile::{Profile, parse_hex_color, save_profiles};
use crate::style::THEMES;
use crate::tab_labels::{destroy_window, update_tab_labels, window_from_id};

/// Helper: read text from a control into a String.
fn read_ctrl_text(id: u32) -> String {
    let mut buf = [0u8; 512];
    let len = anyui::Control::from_id(id).get_text(&mut buf);
    if len > 0 && len != u32::MAX {
        if let Ok(s) = core::str::from_utf8(&buf[..len as usize]) {
            return String::from(s.trim());
        }
    }
    String::new()
}

/// Build pipe-separated list of alias names for a DropDown.
fn build_alias_items(aliases: &[(String, String)]) -> String {
    let mut s = String::new();
    for (i, (name, _)) in aliases.iter().enumerate() {
        if i > 0 {
            s.push('|');
        }
        s.push_str(name);
    }
    s
}

/// Build pipe-separated list of environment variables for a DropDown.
fn build_env_items() -> (String, Vec<(String, String)>) {
    let mut buf = [0u8; 4096];
    let n = anyos_std::env::list(&mut buf);
    let mut entries = Vec::new();
    let mut items = String::new();
    if n > 0 && n != u32::MAX {
        let data = &buf[..n as usize];
        for entry in data.split(|&b| b == 0) {
            if entry.is_empty() {
                continue;
            }
            if let Ok(s) = core::str::from_utf8(entry) {
                if let Some(eq) = s.find('=') {
                    let key = &s[..eq];
                    let val = &s[eq + 1..];
                    if !items.is_empty() {
                        items.push('|');
                    }
                    items.push_str(key);
                    entries.push((String::from(key), String::from(val)));
                }
            }
        }
    }
    (items, entries)
}

/// Build pipe-separated profile names for a DropDown.
fn build_profile_items(profiles: &[Profile]) -> String {
    let mut s = String::new();
    for (i, p) in profiles.iter().enumerate() {
        if i > 0 {
            s.push('|');
        }
        s.push_str(&p.name);
        if p.is_default {
            s.push_str(" *");
        }
    }
    s
}

/// Build pipe-separated theme names for a DropDown.
fn build_theme_items(current: &str) -> (String, usize) {
    let mut s = String::new();
    let mut sel = 0;
    for (i, t) in THEMES.iter().enumerate() {
        if i > 0 {
            s.push('|');
        }
        s.push_str(t.name);
        if t.name == current {
            sel = i;
        }
    }
    (s, sel)
}

/// Result of an action in the settings window
fn settings_note(label: u32, mark: anyui::Mark, text: &str) {
    let label = anyui::Control::from_id(label);
    label.set_mark(mark);
    label.set_text(text);
}

pub(crate) fn open_settings_dialog(win_id: u32) {
    let a = app();
    let dlg_w = 620;
    let dlg_h = 480;

    let dlg = anyui::Window::new_with_flags(
        anyos_std::i18n::t("Settings"),
        -1,
        -1,
        dlg_w,
        dlg_h,
        anyui::WIN_FLAG_NOT_RESIZABLE | anyui::WIN_FLAG_NO_MINIMIZE | anyui::WIN_FLAG_NO_MAXIMIZE,
    );
    dlg.set_modal(&window_from_id(win_id));
    let dlg_id = dlg.id();

    // ── Tab selector (top) ──
    let tabs = anyui::SegmentedControl::new(anyos_std::i18n::t("General|Themes|Profiles|Aliases|Environment"));
    tabs.set_dock(anyui::DOCK_TOP);
    tabs.set_size(dlg_w, 32);
    dlg.add(&tabs);

    // ── Bottom bar with OK button ──
    let bottom_bar = anyui::View::new();
    bottom_bar.set_dock(anyui::DOCK_BOTTOM);
    bottom_bar.set_size(dlg_w, 44);
    bottom_bar.set_color(0xFF252525);

    let btn_ok = anyui::Button::new("OK");
    btn_ok.set_position((dlg_w as i32) - 90, 8);
    btn_ok.set_size(80, 28);
    bottom_bar.add(&btn_ok);

    dlg.add(&bottom_bar);

    // ════════════════════════════════════════════════════════════════════════
    // Panel 1: Allgemein
    // ════════════════════════════════════════════════════════════════════════
    let p_general = anyui::View::new();
    p_general.set_dock(anyui::DOCK_FILL);
    p_general.set_padding(16, 16, 16, 16);

    let mut y = 12;
    let lbl_w = 140u32;
    let field_w = 200u32;

    // Font size
    let lbl_font = anyui::Label::new(anyos_std::i18n::t("Text size:"));
    lbl_font.set_position(16, y);
    lbl_font.set_size(lbl_w, 24);
    p_general.add(&lbl_font);

    let tf_font = anyui::TextField::new();
    tf_font.set_position(16 + lbl_w as i32, y);
    tf_font.set_size(80, 26);
    tf_font.set_text(&format!("{}", a.active_font_size()));
    p_general.add(&tf_font);

    let lbl_font_hint = anyui::Label::new("(8-32)");
    lbl_font_hint.set_position(16 + lbl_w as i32 + 90, y + 2);
    lbl_font_hint.set_size(60, 20);
    lbl_font_hint.set_text_color(0xFF888888);
    p_general.add(&lbl_font_hint);
    y += 36;

    // Opacity
    let lbl_opacity = anyui::Label::new(anyos_std::i18n::t("Opacity:"));
    lbl_opacity.set_position(16, y);
    lbl_opacity.set_size(lbl_w, 24);
    p_general.add(&lbl_opacity);

    let opacity_pct = (a.bg_alpha as u32 * 100) / 255;
    let sl_opacity = anyui::Slider::new(opacity_pct);
    sl_opacity.set_position(16 + lbl_w as i32, y);
    sl_opacity.set_size(field_w, 26);
    p_general.add(&sl_opacity);

    let lbl_opacity_val = anyui::Label::new(&format!("{} %", opacity_pct));
    lbl_opacity_val.set_position(16 + lbl_w as i32 + field_w as i32 + 8, y + 2);
    lbl_opacity_val.set_size(50, 20);
    p_general.add(&lbl_opacity_val);

    let lbl_opac_id = lbl_opacity_val.id();
    sl_opacity.on_value_changed(move |e| {
        anyui::Control::from_id(lbl_opac_id).set_text(&format!("{} %", e.value));
    });
    y += 36;

    // Scrollback
    let lbl_scroll = anyui::Label::new(anyos_std::i18n::t("Scrollback:"));
    lbl_scroll.set_position(16, y);
    lbl_scroll.set_size(lbl_w, 24);
    p_general.add(&lbl_scroll);

    let tf_scroll = anyui::TextField::new();
    tf_scroll.set_position(16 + lbl_w as i32, y);
    tf_scroll.set_size(100, 26);
    tf_scroll.set_text(&format!("{}", a.active_profile.scrollback));
    p_general.add(&tf_scroll);

    let lbl_scroll_hint = anyui::Label::new(anyos_std::i18n::t("Lines"));
    lbl_scroll_hint.set_position(16 + lbl_w as i32 + 110, y + 2);
    lbl_scroll_hint.set_size(60, 20);
    lbl_scroll_hint.set_text_color(0xFF888888);
    p_general.add(&lbl_scroll_hint);
    y += 36;

    // Cursor blink
    let lbl_blink = anyui::Label::new(anyos_std::i18n::t("Cursor blink:"));
    lbl_blink.set_position(16, y);
    lbl_blink.set_size(lbl_w, 24);
    p_general.add(&lbl_blink);

    let tf_blink = anyui::TextField::new();
    tf_blink.set_position(16 + lbl_w as i32, y);
    tf_blink.set_size(80, 26);
    tf_blink.set_text(&format!("{}", a.active_profile.cursor_blink_ms));
    p_general.add(&tf_blink);

    let lbl_blink_hint = anyui::Label::new(anyos_std::i18n::t("ms (0 = off)"));
    lbl_blink_hint.set_position(16 + lbl_w as i32 + 90, y + 2);
    lbl_blink_hint.set_size(100, 20);
    lbl_blink_hint.set_text_color(0xFF888888);
    p_general.add(&lbl_blink_hint);
    y += 36;

    // Window size
    let lbl_win = anyui::Label::new(anyos_std::i18n::t("Window size:"));
    lbl_win.set_position(16, y);
    lbl_win.set_size(lbl_w, 24);
    p_general.add(&lbl_win);

    let tf_win_w = anyui::TextField::new();
    tf_win_w.set_position(16 + lbl_w as i32, y);
    tf_win_w.set_size(80, 26);
    tf_win_w.set_text(&format!("{}", a.active_profile.win_w));
    p_general.add(&tf_win_w);

    let lbl_x = anyui::Label::new("x");
    lbl_x.set_position(16 + lbl_w as i32 + 86, y + 2);
    lbl_x.set_size(16, 20);
    p_general.add(&lbl_x);

    let tf_win_h = anyui::TextField::new();
    tf_win_h.set_position(16 + lbl_w as i32 + 104, y);
    tf_win_h.set_size(80, 26);
    tf_win_h.set_text(&format!("{}", a.active_profile.win_h));
    p_general.add(&tf_win_h);
    y += 46;

    // Color fields
    let color_fields = [
        (anyos_std::i18n::t("Background:"), a.active_profile.color_bg),
        (anyos_std::i18n::t("Foreground:"), a.active_profile.color_fg),
        (anyos_std::i18n::t("Prompt:"), a.active_profile.color_prompt),
        (anyos_std::i18n::t("Title:"), a.active_profile.color_title),
        (anyos_std::i18n::t("Selection:"), a.active_profile.color_select_bg),
        (anyos_std::i18n::t("Selected text:"), a.active_profile.color_select_fg),
    ];

    let mut color_field_ids: Vec<u32> = Vec::new();
    for (label, color) in &color_fields {
        let lbl = anyui::Label::new(label);
        lbl.set_position(16, y);
        lbl.set_size(lbl_w, 24);
        p_general.add(&lbl);

        let preview = anyui::View::new();
        preview.set_position(16 + lbl_w as i32, y + 2);
        preview.set_size(20, 20);
        preview.set_color(*color);
        p_general.add(&preview);

        let tf = anyui::TextField::new();
        tf.set_position(16 + lbl_w as i32 + 28, y);
        tf.set_size(120, 26);
        tf.set_text(&format!("{:08X}", color));
        p_general.add(&tf);

        color_field_ids.push(tf.id());
        y += 30;
    }

    dlg.add(&p_general);

    // ════════════════════════════════════════════════════════════════════════
    // Panel 2: Themes
    // ════════════════════════════════════════════════════════════════════════
    let p_themes = anyui::View::new();
    p_themes.set_dock(anyui::DOCK_FILL);
    p_themes.set_padding(16, 16, 16, 16);

    let lbl_theme = anyui::Label::new(anyos_std::i18n::t("Choose a theme:"));
    lbl_theme.set_position(16, 12);
    lbl_theme.set_size(200, 24);
    p_themes.add(&lbl_theme);

    let (theme_items, theme_sel) = build_theme_items(&a.theme_name);
    let dd_theme = anyui::DropDown::new(&theme_items);
    dd_theme.set_position(16, 40);
    dd_theme.set_size(250, 28);
    dd_theme.set_selected_index(theme_sel as u32);
    p_themes.add(&dd_theme);

    // Theme preview panel
    let preview_box = anyui::View::new();
    preview_box.set_position(16, 80);
    preview_box.set_size(560, 200);
    let preview_theme = &THEMES[theme_sel];
    preview_box.set_color(preview_theme.bg);
    p_themes.add(&preview_box);

    let preview_lbl1 = anyui::Label::new("user@anyos /> ls -la");
    preview_lbl1.set_position(12, 12);
    preview_lbl1.set_size(500, 20);
    preview_lbl1.set_text_color(preview_theme.prompt);
    preview_box.add(&preview_lbl1);

    let preview_lbl2 = anyui::Label::new("drwxr-xr-x  root  System");
    preview_lbl2.set_position(12, 36);
    preview_lbl2.set_size(500, 20);
    preview_lbl2.set_text_color(preview_theme.fg);
    preview_box.add(&preview_lbl2);

    let preview_lbl3 = anyui::Label::new("drwxr-xr-x  root  Applications");
    preview_lbl3.set_position(12, 56);
    preview_lbl3.set_size(500, 20);
    preview_lbl3.set_text_color(preview_theme.fg);
    preview_box.add(&preview_lbl3);

    let preview_lbl4 = anyui::Label::new(anyos_std::i18n::t("-- Selected text --"));
    preview_lbl4.set_position(12, 86);
    preview_lbl4.set_size(200, 20);
    preview_lbl4.set_text_color(preview_theme.select_fg);
    preview_lbl4.set_color(preview_theme.select_bg);
    preview_box.add(&preview_lbl4);

    let preview_lbl5 = anyui::Label::new(anyos_std::i18n::t("Dimmed text"));
    preview_lbl5.set_position(12, 116);
    preview_lbl5.set_size(200, 20);
    preview_lbl5.set_text_color(preview_theme.dim);
    preview_box.add(&preview_lbl5);

    let prev_box_id = preview_box.id();
    let prev1_id = preview_lbl1.id();
    let prev2_id = preview_lbl2.id();
    let prev3_id = preview_lbl3.id();
    let prev4_id = preview_lbl4.id();
    let prev5_id = preview_lbl5.id();

    dd_theme.on_selection_changed(move |e| {
        let idx = e.index as usize;
        if idx < THEMES.len() {
            let t = &THEMES[idx];
            anyui::Control::from_id(prev_box_id).set_color(t.bg);
            anyui::Control::from_id(prev1_id).set_text_color(t.prompt);
            anyui::Control::from_id(prev2_id).set_text_color(t.fg);
            anyui::Control::from_id(prev3_id).set_text_color(t.fg);
            anyui::Control::from_id(prev4_id).set_text_color(t.select_fg);
            anyui::Control::from_id(prev4_id).set_color(t.select_bg);
            anyui::Control::from_id(prev5_id).set_text_color(t.dim);
        }
    });

    dlg.add(&p_themes);

    // ════════════════════════════════════════════════════════════════════════
    // Panel 3: Profile
    // ════════════════════════════════════════════════════════════════════════
    let p_profiles = anyui::View::new();
    p_profiles.set_dock(anyui::DOCK_FILL);
    p_profiles.set_padding(16, 16, 16, 16);

    let lbl_prof = anyui::Label::new(anyos_std::i18n::t("Manage profiles:"));
    lbl_prof.set_position(16, 12);
    lbl_prof.set_size(200, 24);
    p_profiles.add(&lbl_prof);

    let prof_items = build_profile_items(&a.profiles);
    let dd_prof = anyui::DropDown::new(&prof_items);
    dd_prof.set_position(16, 40);
    dd_prof.set_size(300, 28);
    // Select active profile
    if let Some(idx) = a
        .profiles
        .iter()
        .position(|p| p.name == a.active_profile.name)
    {
        dd_prof.set_selected_index(idx as u32);
    }
    p_profiles.add(&dd_prof);

    let btn_prof_use = anyui::Button::new(anyos_std::i18n::t("Load"));
    btn_prof_use.set_position(16, 78);
    btn_prof_use.set_size(90, 28);
    p_profiles.add(&btn_prof_use);

    let btn_prof_save = anyui::Button::new(anyos_std::i18n::t("Save"));
    btn_prof_save.set_position(116, 78);
    btn_prof_save.set_size(90, 28);
    p_profiles.add(&btn_prof_save);

    let btn_prof_default = anyui::Button::new(anyos_std::i18n::t("Default"));
    btn_prof_default.set_position(216, 78);
    btn_prof_default.set_size(90, 28);
    p_profiles.add(&btn_prof_default);

    let btn_prof_delete = anyui::Button::new(anyos_std::i18n::t("Delete"));
    btn_prof_delete.set_position(316, 78);
    btn_prof_delete.set_size(90, 28);
    p_profiles.add(&btn_prof_delete);

    // New profile
    let lbl_new_prof = anyui::Label::new(anyos_std::i18n::t("New profile:"));
    lbl_new_prof.set_position(16, 120);
    lbl_new_prof.set_size(100, 24);
    p_profiles.add(&lbl_new_prof);

    let tf_new_prof = anyui::TextField::new();
    tf_new_prof.set_position(120, 118);
    tf_new_prof.set_size(200, 28);
    tf_new_prof.set_placeholder(anyos_std::i18n::t("Profile name"));
    p_profiles.add(&tf_new_prof);

    let btn_prof_new = anyui::Button::new(anyos_std::i18n::t("Create"));
    btn_prof_new.set_position(330, 118);
    btn_prof_new.set_size(90, 28);
    p_profiles.add(&btn_prof_new);

    // Status label for profile operations
    let lbl_prof_status = anyui::Label::new("");
    lbl_prof_status.set_position(16, 158);
    lbl_prof_status.set_size(550, 24);
    p_profiles.add(&lbl_prof_status);

    let dd_prof_id = dd_prof.id();
    let tf_new_prof_id = tf_new_prof.id();
    let lbl_prof_status_id = lbl_prof_status.id();

    // Profile: Load
    btn_prof_use.on_click(move |_| {
        let a = app();
        let idx = anyui::Control::from_id(dd_prof_id).get_state() as usize;
        if idx < a.profiles.len() {
            let profile = a.profiles[idx].clone();
            a.active_profile = profile.clone();
            a.set_font_size_all(profile.font_size);
            a.bg_alpha = profile.bg_alpha;
            a.theme_name = profile.theme_name.clone();
            if a.bg_alpha < 255 {
                a.apply_bg_alpha();
            }
            if !profile.saved_tabs.is_empty() {
                a.restore_tabs(&profile.saved_tabs);
                a.update_pane_sizes();
                update_tab_labels();
            }
            settings_note(lbl_prof_status_id, anyui::Mark::Success, &anyos_std::i18n::tf("Profile loaded: {}", &[&(profile.name)]));
            redraw();
        }
    });

    // Profile: Save current
    btn_prof_save.on_click(move |_| {
        let a = app();
        let idx = anyui::Control::from_id(dd_prof_id).get_state() as usize;
        if idx < a.profiles.len() {
            let name = a.profiles[idx].name.clone();
            let saved_tabs = a.snapshot_tabs();
            a.active_profile.saved_tabs = saved_tabs;
            a.active_profile.font_size = a.active_font_size();
            a.active_profile.bg_alpha = a.bg_alpha;
            a.active_profile.theme_name = a.theme_name.clone();
            a.profiles[idx] = a.active_profile.clone();
            a.profiles[idx].name = name.clone();
            save_profiles(&a.profiles);
            settings_note(lbl_prof_status_id, anyui::Mark::Success, &anyos_std::i18n::tf("Profile saved: {}", &[&(name)]));
        }
    });

    // Profile: Set default
    btn_prof_default.on_click(move |_| {
        let a = app();
        let idx = anyui::Control::from_id(dd_prof_id).get_state() as usize;
        if idx < a.profiles.len() {
            let name = a.profiles[idx].name.clone();
            for p in a.profiles.iter_mut() {
                p.is_default = false;
            }
            a.profiles[idx].is_default = true;
            save_profiles(&a.profiles);
            let items = build_profile_items(&a.profiles);
            anyui::Control::from_id(dd_prof_id).set_text(&items);
            settings_note(lbl_prof_status_id, anyui::Mark::Success, &anyos_std::i18n::tf("Default profile: {}", &[&(name)]));
        }
    });

    // Profile: Delete
    btn_prof_delete.on_click(move |_| {
        let a = app();
        if a.profiles.len() <= 1 {
            settings_note(lbl_prof_status_id, anyui::Mark::Error, anyos_std::i18n::t("The last profile cannot be deleted."));
            return;
        }
        let idx = anyui::Control::from_id(dd_prof_id).get_state() as usize;
        if idx < a.profiles.len() {
            let name = a.profiles[idx].name.clone();
            a.profiles.remove(idx);
            if a.active_profile.name == name {
                a.active_profile = a.profiles[0].clone();
            }
            save_profiles(&a.profiles);
            let items = build_profile_items(&a.profiles);
            anyui::Control::from_id(dd_prof_id).set_text(&items);
            anyui::Control::from_id(dd_prof_id).set_state(0);
            settings_note(lbl_prof_status_id, anyui::Mark::Success, &anyos_std::i18n::tf("Profile deleted: {}", &[&(name)]));
            redraw();
        }
    });

    // Profile: New
    btn_prof_new.on_click(move |_| {
        let name = read_ctrl_text(tf_new_prof_id);
        if name.is_empty() {
            settings_note(lbl_prof_status_id, anyui::Mark::Error, anyos_std::i18n::t("Enter a name."));
            return;
        }
        let a = app();
        if a.profiles.iter().any(|p| p.name == name) {
            settings_note(lbl_prof_status_id, anyui::Mark::Error, anyos_std::i18n::t("Profile already exists."));
            return;
        }
        let mut new_p = Profile::default_profile();
        new_p.name = name.clone();
        new_p.is_default = false;
        new_p.saved_tabs = a.snapshot_tabs();
        a.profiles.push(new_p.clone());
        a.active_profile = new_p;
        save_profiles(&a.profiles);
        let items = build_profile_items(&a.profiles);
        anyui::Control::from_id(dd_prof_id).set_text(&items);
        anyui::Control::from_id(dd_prof_id).set_state((a.profiles.len() - 1) as u32);
        anyui::Control::from_id(tf_new_prof_id).set_text("");
        settings_note(lbl_prof_status_id, anyui::Mark::Success, &anyos_std::i18n::tf("Profile created: {}", &[&(name)]));
        redraw();
    });

    dlg.add(&p_profiles);

    // ════════════════════════════════════════════════════════════════════════
    // Panel 4: Aliase
    // ════════════════════════════════════════════════════════════════════════
    let p_aliases = anyui::View::new();
    p_aliases.set_dock(anyui::DOCK_FILL);
    p_aliases.set_padding(16, 16, 16, 16);

    let lbl_alias = anyui::Label::new(anyos_std::i18n::t("Manage aliases:"));
    lbl_alias.set_position(16, 12);
    lbl_alias.set_size(200, 24);
    p_aliases.add(&lbl_alias);

    // Get aliases from active session
    let aliases: Vec<(String, String)> = if let Some(sess) = a.active_session() {
        sess.shell.aliases.clone()
    } else {
        Vec::new()
    };

    let alias_items = build_alias_items(&aliases);
    let dd_alias = anyui::DropDown::new(if alias_items.is_empty() {
        "(keine)"
    } else {
        &alias_items
    });
    dd_alias.set_position(16, 40);
    dd_alias.set_size(300, 28);
    p_aliases.add(&dd_alias);

    let btn_alias_del = anyui::Button::new(anyos_std::i18n::t("Remove"));
    btn_alias_del.set_position(326, 40);
    btn_alias_del.set_size(90, 28);
    p_aliases.add(&btn_alias_del);

    // Show selected alias value
    let lbl_alias_val = anyui::Label::new("");
    lbl_alias_val.set_position(16, 76);
    lbl_alias_val.set_size(500, 24);
    lbl_alias_val.set_text_color(anyui::theme::colors().text_secondary);
    if !aliases.is_empty() {
        lbl_alias_val.set_text(&format!("= {}", aliases[0].1));
    }
    p_aliases.add(&lbl_alias_val);

    let dd_alias_id = dd_alias.id();
    let lbl_alias_val_id = lbl_alias_val.id();

    // Show value when selection changes
    dd_alias.on_selection_changed(move |e| {
        let a = app();
        if let Some(sess) = a.active_session() {
            let idx = e.index as usize;
            if idx < sess.shell.aliases.len() {
                anyui::Control::from_id(lbl_alias_val_id)
                    .set_text(&format!("= {}", sess.shell.aliases[idx].1));
            }
        }
    });

    // New alias
    let lbl_new_alias = anyui::Label::new(anyos_std::i18n::t("New alias:"));
    lbl_new_alias.set_position(16, 112);
    lbl_new_alias.set_size(100, 24);
    p_aliases.add(&lbl_new_alias);

    let tf_alias_name = anyui::TextField::new();
    tf_alias_name.set_position(16, 138);
    tf_alias_name.set_size(140, 28);
    tf_alias_name.set_placeholder("Name");
    p_aliases.add(&tf_alias_name);

    let lbl_eq = anyui::Label::new("=");
    lbl_eq.set_position(162, 140);
    lbl_eq.set_size(16, 24);
    p_aliases.add(&lbl_eq);

    let tf_alias_val = anyui::TextField::new();
    tf_alias_val.set_position(180, 138);
    tf_alias_val.set_size(220, 28);
    tf_alias_val.set_placeholder(anyos_std::i18n::t("Command"));
    p_aliases.add(&tf_alias_val);

    let btn_alias_add = anyui::Button::new(anyos_std::i18n::t("Add"));
    btn_alias_add.set_position(410, 138);
    btn_alias_add.set_size(100, 28);
    p_aliases.add(&btn_alias_add);

    let lbl_alias_status = anyui::Label::new("");
    lbl_alias_status.set_position(16, 176);
    lbl_alias_status.set_size(500, 24);
    p_aliases.add(&lbl_alias_status);

    let tf_alias_name_id = tf_alias_name.id();
    let tf_alias_val_id = tf_alias_val.id();
    let lbl_alias_status_id = lbl_alias_status.id();

    // Alias: Add
    btn_alias_add.on_click(move |_| {
        let name = read_ctrl_text(tf_alias_name_id);
        let val = read_ctrl_text(tf_alias_val_id);
        if name.is_empty() || val.is_empty() {
            settings_note(lbl_alias_status_id, anyui::Mark::Error, anyos_std::i18n::t("Enter a name and a command."));
            return;
        }
        let a = app();
        if let Some(sess) = a.active_session_mut() {
            if let Some(existing) = sess.shell.aliases.iter_mut().find(|(n, _)| *n == name) {
                existing.1 = val.clone();
            } else {
                sess.shell.aliases.push((name.clone(), val.clone()));
            }
            let items = build_alias_items(&sess.shell.aliases);
            anyui::Control::from_id(dd_alias_id).set_text(if items.is_empty() {
                "(keine)"
            } else {
                &items
            });
            anyui::Control::from_id(tf_alias_name_id).set_text("");
            anyui::Control::from_id(tf_alias_val_id).set_text("");
            settings_note(lbl_alias_status_id, anyui::Mark::Success, &anyos_std::i18n::tf("Alias added: {}", &[&(format!("{}={}", name, val))]));
        }
    });

    // Alias: Remove
    btn_alias_del.on_click(move |_| {
        let a = app();
        if let Some(sess) = a.active_session_mut() {
            let idx = anyui::Control::from_id(dd_alias_id).get_state() as usize;
            if idx < sess.shell.aliases.len() {
                let name = sess.shell.aliases[idx].0.clone();
                sess.shell.aliases.remove(idx);
                let items = build_alias_items(&sess.shell.aliases);
                anyui::Control::from_id(dd_alias_id).set_text(if items.is_empty() {
                    "(keine)"
                } else {
                    &items
                });
                anyui::Control::from_id(dd_alias_id).set_state(0);
                anyui::Control::from_id(lbl_alias_val_id).set_text("");
                settings_note(lbl_alias_status_id, anyui::Mark::Success, &anyos_std::i18n::tf("Alias removed: {}", &[&(name)]));
            }
        }
    });

    dlg.add(&p_aliases);

    // ════════════════════════════════════════════════════════════════════════
    // Panel 5: Umgebungsvariablen
    // ════════════════════════════════════════════════════════════════════════
    let p_env = anyui::View::new();
    p_env.set_dock(anyui::DOCK_FILL);
    p_env.set_padding(16, 16, 16, 16);

    let lbl_env = anyui::Label::new(anyos_std::i18n::t("Environment variables:"));
    lbl_env.set_position(16, 12);
    lbl_env.set_size(200, 24);
    p_env.add(&lbl_env);

    let (env_items, env_entries) = build_env_items();
    let dd_env = anyui::DropDown::new(if env_items.is_empty() {
        "(keine)"
    } else {
        &env_items
    });
    dd_env.set_position(16, 40);
    dd_env.set_size(300, 28);
    p_env.add(&dd_env);

    let btn_env_del = anyui::Button::new(anyos_std::i18n::t("Remove"));
    btn_env_del.set_position(326, 40);
    btn_env_del.set_size(90, 28);
    p_env.add(&btn_env_del);

    // Show selected env value
    let lbl_env_val = anyui::Label::new("");
    lbl_env_val.set_position(16, 76);
    lbl_env_val.set_size(550, 24);
    lbl_env_val.set_text_color(anyui::theme::colors().text_secondary);
    if !env_entries.is_empty() {
        lbl_env_val.set_text(&format!("= {}", env_entries[0].1));
    }
    p_env.add(&lbl_env_val);

    let dd_env_id = dd_env.id();
    let lbl_env_val_id = lbl_env_val.id();

    dd_env.on_selection_changed(move |e| {
        let idx = e.index as usize;
        let (_, entries) = build_env_items();
        if idx < entries.len() {
            anyui::Control::from_id(lbl_env_val_id).set_text(&format!("= {}", entries[idx].1));
        }
    });

    // New env var
    let lbl_new_env = anyui::Label::new(anyos_std::i18n::t("New variable:"));
    lbl_new_env.set_position(16, 112);
    lbl_new_env.set_size(100, 24);
    p_env.add(&lbl_new_env);

    let tf_env_key = anyui::TextField::new();
    tf_env_key.set_position(16, 138);
    tf_env_key.set_size(140, 28);
    tf_env_key.set_placeholder("KEY");
    p_env.add(&tf_env_key);

    let lbl_env_eq = anyui::Label::new("=");
    lbl_env_eq.set_position(162, 140);
    lbl_env_eq.set_size(16, 24);
    p_env.add(&lbl_env_eq);

    let tf_env_val = anyui::TextField::new();
    tf_env_val.set_position(180, 138);
    tf_env_val.set_size(220, 28);
    tf_env_val.set_placeholder(anyos_std::i18n::t("Value"));
    p_env.add(&tf_env_val);

    let btn_env_add = anyui::Button::new(anyos_std::i18n::t("Set"));
    btn_env_add.set_position(410, 138);
    btn_env_add.set_size(90, 28);
    p_env.add(&btn_env_add);

    let lbl_env_status = anyui::Label::new("");
    lbl_env_status.set_position(16, 176);
    lbl_env_status.set_size(500, 24);
    p_env.add(&lbl_env_status);

    let tf_env_key_id = tf_env_key.id();
    let tf_env_val_id = tf_env_val.id();
    let lbl_env_status_id = lbl_env_status.id();

    // Env: Add/Set
    btn_env_add.on_click(move |_| {
        let key = read_ctrl_text(tf_env_key_id);
        let val = read_ctrl_text(tf_env_val_id);
        if key.is_empty() {
            settings_note(lbl_env_status_id, anyui::Mark::Error, anyos_std::i18n::t("Enter a variable name."));
            return;
        }
        anyos_std::env::set(&key, &val);
        let (items, _) = build_env_items();
        anyui::Control::from_id(dd_env_id).set_text(if items.is_empty() {
            "(keine)"
        } else {
            &items
        });
        anyui::Control::from_id(tf_env_key_id).set_text("");
        anyui::Control::from_id(tf_env_val_id).set_text("");
        settings_note(lbl_env_status_id, anyui::Mark::Success, &anyos_std::i18n::tf("Set: {}", &[&(format!("{}={}", key, val))]));
    });

    // Env: Remove
    btn_env_del.on_click(move |_| {
        let (_, entries) = build_env_items();
        let idx = anyui::Control::from_id(dd_env_id).get_state() as usize;
        if idx < entries.len() {
            let key = entries[idx].0.clone();
            anyos_std::env::unset(&key);
            let (items, _) = build_env_items();
            anyui::Control::from_id(dd_env_id).set_text(if items.is_empty() {
                "(keine)"
            } else {
                &items
            });
            anyui::Control::from_id(dd_env_id).set_state(0);
            anyui::Control::from_id(lbl_env_val_id).set_text("");
            settings_note(lbl_env_status_id, anyui::Mark::Success, &anyos_std::i18n::tf("Removed: {}", &[&(key)]));
        }
    });

    dlg.add(&p_env);

    // ── Connect tabs to panels ──
    tabs.connect_panels(&[&p_general, &p_themes, &p_profiles, &p_aliases, &p_env]);

    // ── OK button: apply all General settings and close ──
    let tf_font_id = tf_font.id();
    let sl_opacity_id = sl_opacity.id();
    let tf_scroll_id = tf_scroll.id();
    let tf_blink_id = tf_blink.id();
    let tf_win_w_id = tf_win_w.id();
    let tf_win_h_id = tf_win_h.id();
    let dd_theme_id = dd_theme.id();

    btn_ok.on_click(move |_| {
        let a = app();

        // Apply font size (to all panes)
        let font_str = read_ctrl_text(tf_font_id);
        if let Ok(sz) = font_str.parse::<u16>() {
            a.set_font_size_all(sz);
        }

        // Apply opacity
        let pct = anyui::Control::from_id(sl_opacity_id).get_state();
        let pct = pct.min(100);
        a.bg_alpha = ((pct * 255 + 50) / 100) as u8;
        a.active_profile.bg_alpha = a.bg_alpha;
        a.apply_bg_alpha();

        // Apply scrollback
        let scroll_str = read_ctrl_text(tf_scroll_id);
        if let Ok(n) = scroll_str.parse::<usize>() {
            a.active_profile.scrollback = n;
        }

        // Apply cursor blink
        let blink_str = read_ctrl_text(tf_blink_id);
        if let Ok(ms) = blink_str.parse::<u32>() {
            a.active_profile.cursor_blink_ms = ms;
            a.cursor_blink_elapsed = 0;
            if ms == 0 {
                a.cursor_blink_on = true;
            }
        }

        // Apply window size
        let ww_str = read_ctrl_text(tf_win_w_id);
        let wh_str = read_ctrl_text(tf_win_h_id);
        if let Ok(w) = ww_str.parse::<u32>() {
            a.active_profile.win_w = w;
        }
        if let Ok(h) = wh_str.parse::<u32>() {
            a.active_profile.win_h = h;
        }

        // Apply colors
        let color_setters: [(usize, fn(&mut Profile, u32)); 6] = [
            (0, |p, c| p.color_bg = c),
            (1, |p, c| p.color_fg = c),
            (2, |p, c| p.color_prompt = c),
            (3, |p, c| p.color_title = c),
            (4, |p, c| p.color_select_bg = c),
            (5, |p, c| p.color_select_fg = c),
        ];
        for (i, setter) in &color_setters {
            if *i < color_field_ids.len() {
                let hex = read_ctrl_text(color_field_ids[*i]);
                if let Some(c) = parse_hex_color(&hex) {
                    setter(&mut a.active_profile, c);
                }
            }
        }

        // Apply theme
        let theme_idx = anyui::Control::from_id(dd_theme_id).get_state() as usize;
        if theme_idx < THEMES.len() {
            a.apply_theme(&THEMES[theme_idx]);
            if a.bg_alpha < 255 {
                a.apply_bg_alpha();
            }
        }

        a.update_pane_sizes();
        redraw();
        destroy_window(dlg_id);
    });

    dlg.on_close(move |_| {
        destroy_window(dlg_id);
    });
}
