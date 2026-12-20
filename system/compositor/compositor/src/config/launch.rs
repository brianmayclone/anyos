//! Login and autostart launch sections.

use anyos_std::println;
use anyos_std::process;
use anyos_std::Vec;

use super::file::{read_string, register_manifest};

fn collect_program_lines<'a>(text: &'a str, section_name: &str) -> Vec<&'a str> {
    let has_sections = text.lines().any(|line| line.trim_start().starts_with('['));
    let mut in_target_section = !has_sections;
    let mut lines = Vec::new();

    for line in text.split('\n') {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') {
            in_target_section = line == section_name;
            continue;
        }
        if in_target_section {
            lines.push(line);
        }
    }

    lines
}

pub fn launch_login_services() {
    // Keep an explicitly empty list. Use the schema default if confd is unavailable.
    let text = read_string("login/programs_blob")
        .unwrap_or_else(|| alloc::string::String::from(super::file::DEFAULT_LOGIN_PROGRAMS));

    for line in collect_program_lines(&text, "[login]") {
        let tid = process::spawn(line, "");
        if tid != 0 && tid != u32::MAX {
            println!("compositor: [login] launched '{}' (TID={})", line, tid);
        } else {
            println!("compositor: [login] FAILED to launch '{}'", line);
        }
    }
}

pub fn launch_autostart() -> alloc::vec::Vec<u32> {
    register_manifest();
    let text = match read_string("autostart/programs_blob") {
        Some(t) => t,
        None => alloc::string::String::from(super::file::DEFAULT_AUTOSTART_PROGRAMS),
    };

    let mut tids = alloc::vec::Vec::new();

    for line in collect_program_lines(&text, "[autostart]") {
        let tid = process::spawn(line, "");
        if tid != 0 && tid != u32::MAX {
            if line == "/System/audiomon" {
                anyos_std::audio::bind_capture_monitor(tid);
            }
            println!("compositor: launched '{}' (TID={})", line, tid);
            tids.push(tid);
        } else {
            println!("compositor: FAILED to launch '{}'", line);
        }
    }
    // This is a one-shot login check. Skip it before setup, including
    // sessions with no stored profile. Use the bundle so grants still apply.
    let mut name = [0u8; 64];
    let len = process::getusername(process::getuid(), &mut name) as usize;
    if let Some(user) = name.get(..len).and_then(|b| core::str::from_utf8(b).ok()) {
        let path = alloc::format!("/Users/{user}/.assistant.json");
        if !user.is_empty() && anyos_std::fs::stat(&path, &mut [0; 7]) == 0 {
            let tid = process::spawn("/Applications/Assistant.app", "Assistant --devices");
            if tid != 0 && tid < 0x8000_0000 {
                tids.push(tid);
            }
        }
    }
    // The helper reads per-user opt-in flags and exits without opening a window.
    let mut home = [0u8; 512];
    let home_len = process::gethomedir(process::getuid(), &mut home) as usize;
    if let Some(home) = home.get(..home_len).and_then(|b| core::str::from_utf8(b).ok()) {
        let definitions = alloc::format!("{}/.config/anysonar/shares.json", home.trim_end_matches('/'));
        if anyos_std::fs::stat(&definitions, &mut [0; 7]) == 0 {
            let tid = process::spawn("/Applications/anysonar.app", "anysonar --reconnect");
            if tid != 0 && tid < 0x8000_0000 { tids.push(tid); }
        }
    }
    tids
}
