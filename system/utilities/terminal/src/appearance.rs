//! The commands `theme`, `opacity` and `profile`.

use anyos_std::{String, format};
use libterminal::*;

use crate::{app, redraw};
use crate::profile::{Profile, parse_hex_color, save_profiles};
use crate::style::THEMES;
use crate::tab_labels::update_tab_labels;

pub(crate) fn cmd_theme(args: &str, buf: &mut TerminalBuffer) {
    let name = args.trim();
    let a = app();
    if name.is_empty() || name == "list" {
        buf.current_fg = a.active_profile.color_title;
        buf.write_str(anyos_std::i18n::t("Available themes:\n"));
        buf.current_fg = a.active_profile.color_fg;
        for theme in THEMES {
            buf.write_str("  ");
            if a.theme_name == theme.name {
                buf.write_str("* ");
            } else {
                buf.write_str("  ");
            }
            buf.write_str(theme.name);
            buf.write_char('\n');
        }
        buf.write_str(anyos_std::i18n::t("\nUsage: theme <name>\n"));
        return;
    }
    // Find theme (case-insensitive)
    let name_lower: String = name
        .chars()
        .map(|c| {
            if c >= 'A' && c <= 'Z' {
                (c as u8 + 32) as char
            } else {
                c
            }
        })
        .collect();
    if let Some(theme) = THEMES.iter().find(|t| {
        let tn: String = t
            .name
            .chars()
            .map(|c| {
                if c >= 'A' && c <= 'Z' {
                    (c as u8 + 32) as char
                } else {
                    c
                }
            })
            .collect();
        tn == name_lower
    }) {
        a.apply_theme(theme);
        if a.bg_alpha < 255 {
            a.apply_bg_alpha();
        }
        buf.current_fg = a.active_profile.color_fg;
        buf.write_str("Theme: ");
        buf.write_str(theme.name);
        buf.write_char('\n');
        redraw();
    } else {
        buf.current_fg = a.active_profile.color_fg;
        buf.write_str(anyos_std::i18n::t("Unknown theme: "));
        buf.write_str(name);
        buf.write_str(anyos_std::i18n::t("\nUse 'theme list' for a list.\n"));
    }
}

pub(crate) fn cmd_opacity(args: &str, buf: &mut TerminalBuffer) {
    let val = args.trim();
    let a = app();
    if val.is_empty() {
        buf.current_fg = a.active_profile.color_fg;
        let pct = (a.bg_alpha as u32 * 100) / 255;
        buf.write_str(&format!("Opacity: {}% ({})\n", pct, a.bg_alpha));
        buf.write_str(anyos_std::i18n::t("Usage: opacity <0-100>\n"));
        return;
    }
    if let Ok(pct) = val.parse::<u32>() {
        let pct = pct.min(100);
        a.bg_alpha = ((pct * 255 + 50) / 100) as u8;
        a.apply_bg_alpha();
        buf.current_fg = a.active_profile.color_fg;
        buf.write_str(&format!("Opacity: {}%\n", pct));
        redraw();
    } else {
        buf.current_fg = a.active_profile.color_fg;
        buf.write_str(anyos_std::i18n::t("Usage: opacity <0-100>\n"));
    }
}

/// Count leaf panes in a layout JSON.
fn count_panes(layout: &anyos_std::json::Value) -> usize {
    let typ = layout["type"].as_str().unwrap_or("leaf");
    match typ {
        "hsplit" => count_panes(&layout["left"]) + count_panes(&layout["right"]),
        "vsplit" => count_panes(&layout["top"]) + count_panes(&layout["bottom"]),
        _ => 1,
    }
}

pub(crate) fn cmd_profile(args: &str, buf: &mut TerminalBuffer) {
    let args = args.trim();
    let a = app();
    let prof = &a.active_profile;

    if args.is_empty() || args == "list" {
        buf.current_fg = prof.color_title;
        buf.write_str(anyos_std::i18n::t("Terminal profiles:\n"));
        buf.current_fg = prof.color_fg;
        for p in a.profiles.iter() {
            buf.write_str("  ");
            if p.name == a.active_profile.name {
                buf.write_str("* ");
            } else {
                buf.write_str("  ");
            }
            buf.write_str(&p.name);
            let mut info = String::new();
            if p.is_default {
                info.push_str(anyos_std::i18n::t(" (default)"));
            }
            if !p.saved_tabs.is_empty() {
                let tab_count = p.saved_tabs.len();
                let pane_count: usize = p.saved_tabs.iter().map(|t| count_panes(&t.layout)).sum();
                info.push_str(&anyos_std::i18n::tf(" [{} tabs, {} panes]", &[&(tab_count), &(pane_count)]));
            }
            if !info.is_empty() {
                buf.current_fg = prof.color_dim;
                buf.write_str(&info);
                buf.current_fg = prof.color_fg;
            }
            buf.write_char('\n');
        }
        buf.write_str("\n");
        buf.current_fg = prof.color_dim;
        buf.write_str(anyos_std::i18n::t("Commands:\n"));
        buf.write_str(anyos_std::i18n::t("  profile save [name]      Save the current layout\n"));
        buf.write_str(anyos_std::i18n::t("  profile use <name>       Load a profile (restores tabs)\n"));
        buf.write_str(anyos_std::i18n::t("  profile new <name>       Create a profile\n"));
        buf.write_str(anyos_std::i18n::t("  profile delete <name>    Delete a profile\n"));
        buf.write_str(anyos_std::i18n::t("  profile default <name>   Set the default profile\n"));
        buf.write_str(anyos_std::i18n::t("  profile set [key] [val]  Change a setting\n"));
        buf.current_fg = prof.color_fg;
        return;
    }

    let mut parts = args.splitn(2, ' ');
    let subcmd = parts.next().unwrap_or("");
    let rest = parts.next().unwrap_or("").trim();

    match subcmd {
        "use" => {
            if rest.is_empty() {
                buf.current_fg = prof.color_fg;
                buf.write_str(anyos_std::i18n::t("Usage: profile use <name>\n"));
                return;
            }
            let a = app();
            if let Some(p) = a.profiles.iter().find(|p| p.name == rest) {
                let profile = p.clone();
                a.active_profile = profile.clone();
                a.set_font_size_all(profile.font_size);
                a.bg_alpha = profile.bg_alpha;
                a.theme_name = profile.theme_name.clone();
                if a.bg_alpha < 255 {
                    a.apply_bg_alpha();
                }
                // Restore tabs if the profile has saved layout
                if !profile.saved_tabs.is_empty() {
                    a.restore_tabs(&profile.saved_tabs);
                    a.update_pane_sizes();
                    update_tab_labels();
                }
                buf.current_fg = a.active_profile.color_fg;
                buf.write_str(anyos_std::i18n::t("Profile loaded: "));
                buf.write_str(rest);
                if !profile.saved_tabs.is_empty() {
                    buf.write_str(&anyos_std::i18n::tf(" ({} tabs restored)", &[&(profile.saved_tabs.len())]));
                }
                buf.write_char('\n');
                redraw();
            } else {
                buf.current_fg = prof.color_fg;
                buf.write_str(anyos_std::i18n::t("Profile not found: "));
                buf.write_str(rest);
                buf.write_char('\n');
            }
        }
        "save" => {
            let a = app();
            let name = if rest.is_empty() {
                a.active_profile.name.as_str()
            } else {
                rest
            };
            // Snapshot current tabs into profile
            let saved_tabs = a.snapshot_tabs();
            a.active_profile.saved_tabs = saved_tabs;
            a.active_profile.font_size = a.active_font_size();
            a.active_profile.bg_alpha = a.bg_alpha;
            a.active_profile.theme_name = a.theme_name.clone();
            // Update or add to profiles list
            if let Some(p) = a.profiles.iter_mut().find(|p| p.name == name) {
                *p = a.active_profile.clone();
                p.name = String::from(name);
            } else {
                let mut new_p = a.active_profile.clone();
                new_p.name = String::from(name);
                a.profiles.push(new_p);
            }
            save_profiles(&a.profiles);
            buf.current_fg = a.active_profile.color_fg;
            buf.write_str(anyos_std::i18n::t("Profile saved: "));
            buf.write_str(name);
            buf.write_str(&anyos_std::i18n::tf(" ({} tabs, {} panes)", &[&(a.active_profile.saved_tabs.len()), &(a.active_profile
                    .saved_tabs
                    .iter()
                    .map(|t| count_panes(&t.layout))
                    .sum::<usize>())]));
            buf.write_char('\n');
        }
        "new" => {
            if rest.is_empty() {
                buf.current_fg = prof.color_fg;
                buf.write_str(anyos_std::i18n::t("Usage: profile new <name>\n"));
                return;
            }
            let a = app();
            if a.profiles.iter().any(|p| p.name == rest) {
                buf.current_fg = a.active_profile.color_fg;
                buf.write_str(anyos_std::i18n::t("Profile already exists: "));
                buf.write_str(rest);
                buf.write_char('\n');
                return;
            }
            let mut new_p = Profile::default_profile();
            new_p.name = String::from(rest);
            new_p.is_default = false;
            // Snapshot current tabs into new profile
            new_p.saved_tabs = a.snapshot_tabs();
            a.profiles.push(new_p.clone());
            a.active_profile = new_p;
            save_profiles(&a.profiles);
            buf.current_fg = a.active_profile.color_fg;
            buf.write_str(anyos_std::i18n::t("Profile created: "));
            buf.write_str(rest);
            buf.write_char('\n');
            redraw();
        }
        "delete" => {
            if rest.is_empty() {
                buf.current_fg = prof.color_fg;
                buf.write_str(anyos_std::i18n::t("Usage: profile delete <name>\n"));
                return;
            }
            let a = app();
            if a.profiles.len() <= 1 {
                buf.current_fg = a.active_profile.color_fg;
                buf.write_str(anyos_std::i18n::t("The last profile cannot be deleted.\n"));
                return;
            }
            if let Some(pos) = a.profiles.iter().position(|p| p.name == rest) {
                a.profiles.remove(pos);
                if a.active_profile.name == rest {
                    a.active_profile = a.profiles[0].clone();
                    redraw();
                }
                save_profiles(&a.profiles);
                buf.current_fg = a.active_profile.color_fg;
                buf.write_str(anyos_std::i18n::t("Profile deleted: "));
                buf.write_str(rest);
                buf.write_char('\n');
            } else {
                buf.current_fg = prof.color_fg;
                buf.write_str(anyos_std::i18n::t("Profile not found: "));
                buf.write_str(rest);
                buf.write_char('\n');
            }
        }
        "default" => {
            if rest.is_empty() {
                buf.current_fg = prof.color_fg;
                buf.write_str(anyos_std::i18n::t("Usage: profile default <name>\n"));
                return;
            }
            let a = app();
            let mut found = false;
            for p in a.profiles.iter_mut() {
                p.is_default = p.name == rest;
                if p.name == rest {
                    found = true;
                }
            }
            if found {
                save_profiles(&a.profiles);
                buf.current_fg = a.active_profile.color_fg;
                buf.write_str(anyos_std::i18n::t("Default profile: "));
                buf.write_str(rest);
                buf.write_char('\n');
            } else {
                buf.current_fg = prof.color_fg;
                buf.write_str(anyos_std::i18n::t("Profile not found: "));
                buf.write_str(rest);
                buf.write_char('\n');
            }
        }
        "set" => {
            let mut kv = rest.splitn(2, ' ');
            let key = kv.next().unwrap_or("");
            let val = kv.next().unwrap_or("").trim();
            if key.is_empty() || val.is_empty() {
                let a = app();
                let p = &a.active_profile;
                buf.current_fg = p.color_title;
                buf.write_str(anyos_std::i18n::t("Current settings:\n"));
                buf.current_fg = p.color_fg;
                buf.write_str(&format!("  color_bg       {:08X}\n", p.color_bg));
                buf.write_str(&format!("  color_fg       {:08X}\n", p.color_fg));
                buf.write_str(&format!("  color_prompt   {:08X}\n", p.color_prompt));
                buf.write_str(&format!("  color_title    {:08X}\n", p.color_title));
                buf.write_str(&format!("  color_dim      {:08X}\n", p.color_dim));
                buf.write_str(&format!("  color_sel_bg   {:08X}\n", p.color_select_bg));
                buf.write_str(&format!("  color_sel_fg   {:08X}\n", p.color_select_fg));
                buf.write_str(&format!("  win_w          {}\n", p.win_w));
                buf.write_str(&format!("  win_h          {}\n", p.win_h));
                buf.write_str(&format!("  scrollback     {}\n", p.scrollback));
                buf.write_str(&format!("  tabs           {}\n", p.saved_tabs.len()));
                buf.write_str("\n");
                buf.current_fg = p.color_dim;
                buf.write_str(anyos_std::i18n::t("Usage: profile set <key> <value>\n"));
                buf.current_fg = p.color_fg;
                return;
            }
            let a = app();
            let p = &mut a.active_profile;
            match key {
                "color_bg" => {
                    if let Some(c) = parse_hex_color(val) {
                        p.color_bg = c;
                    }
                }
                "color_fg" => {
                    if let Some(c) = parse_hex_color(val) {
                        p.color_fg = c;
                    }
                }
                "color_prompt" => {
                    if let Some(c) = parse_hex_color(val) {
                        p.color_prompt = c;
                    }
                }
                "color_title" => {
                    if let Some(c) = parse_hex_color(val) {
                        p.color_title = c;
                    }
                }
                "color_dim" => {
                    if let Some(c) = parse_hex_color(val) {
                        p.color_dim = c;
                    }
                }
                "color_sel_bg" => {
                    if let Some(c) = parse_hex_color(val) {
                        p.color_select_bg = c;
                    }
                }
                "color_sel_fg" => {
                    if let Some(c) = parse_hex_color(val) {
                        p.color_select_fg = c;
                    }
                }
                "win_w" => {
                    if let Ok(n) = val.parse::<u32>() {
                        p.win_w = n;
                    }
                }
                "win_h" => {
                    if let Ok(n) = val.parse::<u32>() {
                        p.win_h = n;
                    }
                }
                "scrollback" => {
                    if let Ok(n) = val.parse::<usize>() {
                        p.scrollback = n;
                    }
                }
                _ => {
                    buf.current_fg = p.color_fg;
                    buf.write_str(anyos_std::i18n::t("Unknown setting: "));
                    buf.write_str(key);
                    buf.write_char('\n');
                    return;
                }
            }
            buf.current_fg = a.active_profile.color_fg;
            buf.write_str("Set ");
            buf.write_str(key);
            buf.write_str(" = ");
            buf.write_str(val);
            buf.write_char('\n');
            redraw();
        }
        _ => {
            buf.current_fg = prof.color_fg;
            buf.write_str(anyos_std::i18n::t(anyos_std::i18n::t("Unknown command: ")));
            buf.write_str(subcmd);
            buf.write_str(anyos_std::i18n::t("\nUsage: profile <list|use|save|new|delete|default|set>\n"));
        }
    }
}
