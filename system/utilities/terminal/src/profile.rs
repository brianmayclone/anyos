//! Profiles: colours, font, window size, start folder and start command, and
//! their file in the home folder.

use anyos_std::{String, Vec, format, fs};
use libterminal::*;

use crate::recovery::SavedTab;
use crate::style::{
    COLOR_BG, COLOR_DIM, COLOR_PROMPT, COLOR_SELECT_BG, COLOR_SELECT_FG, COLOR_TITLE,
    DEFAULT_FONT_SIZE, THEMES,
};

#[derive(Clone)]
pub(crate) struct Profile {
    pub(crate) name: String,
    pub(crate) color_bg: u32,
    pub(crate) color_fg: u32,
    pub(crate) color_prompt: u32,
    pub(crate) color_title: u32,
    pub(crate) color_dim: u32,
    pub(crate) color_select_bg: u32,
    pub(crate) color_select_fg: u32,
    pub(crate) win_w: u32,
    pub(crate) win_h: u32,
    pub(crate) scrollback: usize,
    pub(crate) is_default: bool,
    pub(crate) saved_tabs: Vec<SavedTab>,
    pub(crate) font_size: u16,
    pub(crate) bg_alpha: u8,
    pub(crate) theme_name: String,
    pub(crate) cursor_blink_ms: u32, // 0 = no blink, default 500ms
}

impl Profile {
    pub(crate) fn default_profile() -> Self {
        Self {
            name: String::from("Default"),
            color_bg: COLOR_BG,
            color_fg: COLOR_FG,
            color_prompt: COLOR_PROMPT,
            color_title: COLOR_TITLE,
            color_dim: COLOR_DIM,
            color_select_bg: COLOR_SELECT_BG,
            color_select_fg: COLOR_SELECT_FG,
            win_w: 640,
            win_h: 400,
            scrollback: 10000,
            is_default: true,
            saved_tabs: Vec::new(),
            font_size: DEFAULT_FONT_SIZE,
            bg_alpha: 255,
            theme_name: String::from("Default"),
            cursor_blink_ms: 500,
        }
    }

    /// Get the ANSI standard 8 colors from the current theme.
    pub(crate) fn ansi_colors(&self) -> [u32; 8] {
        for theme in THEMES {
            if theme.name == self.theme_name.as_str() {
                return theme.ansi_colors;
            }
        }
        THEMES[0].ansi_colors
    }

    /// Get the ANSI bright 8 colors from the current theme.
    pub(crate) fn ansi_bright(&self) -> [u32; 8] {
        for theme in THEMES {
            if theme.name == self.theme_name.as_str() {
                return theme.ansi_bright;
            }
        }
        THEMES[0].ansi_bright
    }

    fn to_json(&self) -> anyos_std::json::Value {
        use anyos_std::json::Value;
        let mut obj = Value::new_object();
        obj.set("name", Value::from(self.name.as_str()));
        obj.set(
            "color_bg",
            Value::from(format!("{:08X}", self.color_bg).as_str()),
        );
        obj.set(
            "color_fg",
            Value::from(format!("{:08X}", self.color_fg).as_str()),
        );
        obj.set(
            "color_prompt",
            Value::from(format!("{:08X}", self.color_prompt).as_str()),
        );
        obj.set(
            "color_title",
            Value::from(format!("{:08X}", self.color_title).as_str()),
        );
        obj.set(
            "color_dim",
            Value::from(format!("{:08X}", self.color_dim).as_str()),
        );
        obj.set(
            "color_select_bg",
            Value::from(format!("{:08X}", self.color_select_bg).as_str()),
        );
        obj.set(
            "color_select_fg",
            Value::from(format!("{:08X}", self.color_select_fg).as_str()),
        );
        obj.set("win_w", Value::from(self.win_w as i64));
        obj.set("win_h", Value::from(self.win_h as i64));
        obj.set("scrollback", Value::from(self.scrollback as i64));
        obj.set("is_default", Value::from(self.is_default));
        obj.set("font_size", Value::from(self.font_size as i64));
        obj.set("bg_alpha", Value::from(self.bg_alpha as i64));
        obj.set("cursor_blink_ms", Value::from(self.cursor_blink_ms as i64));
        obj.set("theme", Value::from(self.theme_name.as_str()));
        if !self.saved_tabs.is_empty() {
            let mut tabs_arr = Value::new_array();
            for t in &self.saved_tabs {
                tabs_arr.push(t.to_json());
            }
            obj.set("tabs", tabs_arr);
        }
        obj
    }

    fn from_json(val: &anyos_std::json::Value) -> Self {
        let mut p = Self::default_profile();
        if let Some(s) = val["name"].as_str() {
            p.name = String::from(s);
        }
        if let Some(s) = val["color_bg"].as_str() {
            if let Some(c) = parse_hex_color(s) {
                p.color_bg = c;
            }
        }
        if let Some(s) = val["color_fg"].as_str() {
            if let Some(c) = parse_hex_color(s) {
                p.color_fg = c;
            }
        }
        if let Some(s) = val["color_prompt"].as_str() {
            if let Some(c) = parse_hex_color(s) {
                p.color_prompt = c;
            }
        }
        if let Some(s) = val["color_title"].as_str() {
            if let Some(c) = parse_hex_color(s) {
                p.color_title = c;
            }
        }
        if let Some(s) = val["color_dim"].as_str() {
            if let Some(c) = parse_hex_color(s) {
                p.color_dim = c;
            }
        }
        if let Some(s) = val["color_select_bg"].as_str() {
            if let Some(c) = parse_hex_color(s) {
                p.color_select_bg = c;
            }
        }
        if let Some(s) = val["color_select_fg"].as_str() {
            if let Some(c) = parse_hex_color(s) {
                p.color_select_fg = c;
            }
        }
        if let Some(n) = val["win_w"].as_i64() {
            p.win_w = n as u32;
        }
        if let Some(n) = val["win_h"].as_i64() {
            p.win_h = n as u32;
        }
        if let Some(n) = val["scrollback"].as_i64() {
            p.scrollback = n as usize;
        }
        if let Some(b) = val["is_default"].as_bool() {
            p.is_default = b;
        }
        if let Some(n) = val["font_size"].as_i64() {
            p.font_size = n as u16;
        }
        if let Some(n) = val["bg_alpha"].as_i64() {
            p.bg_alpha = n as u8;
        }
        if let Some(n) = val["cursor_blink_ms"].as_i64() {
            p.cursor_blink_ms = n as u32;
        }
        if let Some(s) = val["theme"].as_str() {
            p.theme_name = String::from(s);
        }
        if let Some(arr) = val["tabs"].as_array() {
            for item in arr {
                p.saved_tabs.push(SavedTab::from_json(item));
            }
        }
        p
    }
}

pub(crate) fn parse_hex_color(s: &str) -> Option<u32> {
    let s = s.trim();
    let s = if s.starts_with("0x") || s.starts_with("0X") {
        &s[2..]
    } else {
        s
    };
    if s.len() != 8 {
        return None;
    }
    let mut val = 0u32;
    for b in s.bytes() {
        let digit = match b {
            b'0'..=b'9' => b - b'0',
            b'a'..=b'f' => b - b'a' + 10,
            b'A'..=b'F' => b - b'A' + 10,
            _ => return None,
        };
        val = (val << 4) | digit as u32;
    }
    Some(val)
}

fn profiles_config_path() -> String {
    let mut home_buf = [0u8; 128];
    let hlen = anyos_std::env::get("HOME", &mut home_buf);
    let home = if hlen != u32::MAX {
        core::str::from_utf8(&home_buf[..hlen as usize]).unwrap_or("/")
    } else {
        "/"
    };
    format!("{}/.config/terminal/profiles.json", home)
}

pub(crate) fn load_profiles() -> Vec<Profile> {
    let path = profiles_config_path();
    let fd = fs::open(&path, 0);
    if fd == u32::MAX {
        return alloc::vec![Profile::default_profile()];
    }
    let mut buf = [0u8; 32768];
    let n = fs::read(fd, &mut buf);
    fs::close(fd);
    if n == 0 || n == u32::MAX {
        return alloc::vec![Profile::default_profile()];
    }
    let text = match core::str::from_utf8(&buf[..n as usize]) {
        Ok(s) => s.trim(),
        Err(_) => return alloc::vec![Profile::default_profile()],
    };
    let val = match anyos_std::json::Value::parse(text) {
        Ok(v) => v,
        Err(_) => return alloc::vec![Profile::default_profile()],
    };
    let arr = match val["profiles"].as_array() {
        Some(a) => a,
        None => return alloc::vec![Profile::default_profile()],
    };
    let mut profiles = Vec::new();
    for item in arr {
        profiles.push(Profile::from_json(item));
    }
    if profiles.is_empty() {
        profiles.push(Profile::default_profile());
    }
    profiles
}

/// Recursively create directories (like mkdir -p).
pub(crate) fn mkdir_p(path: &str) {
    let mut accumulated = String::new();
    for component in path.split('/') {
        if component.is_empty() {
            accumulated.push('/');
            continue;
        }
        if !accumulated.is_empty() && !accumulated.ends_with('/') {
            accumulated.push('/');
        }
        accumulated.push_str(component);
        fs::mkdir(&accumulated);
    }
}

pub(crate) fn save_profiles(profiles: &[Profile]) {
    use anyos_std::json::Value;
    let path = profiles_config_path();

    // Ensure directory exists (recursive)
    if let Some(pos) = path.rfind('/') {
        mkdir_p(&path[..pos]);
    }

    let mut root = Value::new_object();
    let mut arr = Value::new_array();
    for p in profiles {
        arr.push(p.to_json());
    }
    root.set("profiles", arr);
    let json = root.to_json_string_pretty();
    let _ = fs::write_bytes(&path, json.as_bytes());
}

pub(crate) fn find_default_profile(profiles: &[Profile]) -> Profile {
    for p in profiles {
        if p.is_default {
            return p.clone();
        }
    }
    profiles
        .first()
        .cloned()
        .unwrap_or_else(Profile::default_profile)
}
