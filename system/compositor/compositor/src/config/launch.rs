//! Login and autostart launch sections.

use anyos_std::println;
use anyos_std::process;
use anyos_std::{String, Vec};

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

/// The programs of the login screen. Asks ConfD, so do not call it from the
/// thread that moves the pointer.
pub fn login_programs() -> Vec<Program> {
    // Keep an explicitly empty list. Use the schema default if confd is unavailable.
    let text = read_string("login/programs_blob")
        .unwrap_or_else(|| String::from(super::file::DEFAULT_LOGIN_PROGRAMS));
    collect_program_lines(&text, "[login]").into_iter().map(|line| Program::new(line, "")).collect()
}

/// A program of the session
pub struct Program {
    pub path: String,
    pub args: &'static str,
}
impl Program {
    pub fn new(path: &str, args: &'static str) -> Self {
        Self { path: String::from(path), args }
    }
    pub fn launch(&self) -> Option<u32> {
        let tid = process::spawn(&self.path, self.args);
        if tid == 0 || tid >= 0x8000_0000 {
            println!("compositor: FAILED to launch '{}'", self.path);
            return None;
        }
        if self.path == "/System/audiomon" {
            anyos_std::audio::bind_capture_monitor(tid);
        }
        println!("compositor: launched '{}' (TID={})", self.path, tid);
        Some(tid)
    }
}

/// The programs that start with the desktop. Asks ConfD, so do not call it
/// from the thread that moves the pointer.
pub fn autostart() -> Vec<Program> {
    register_manifest();
    let text = read_string("autostart/programs_blob")
        .unwrap_or_else(|| String::from(super::file::DEFAULT_AUTOSTART_PROGRAMS));
    let mut programs: Vec<Program> =
        collect_program_lines(&text, "[autostart]").into_iter().map(|line| Program::new(line, "")).collect();
    // Not part of the stored list, so that updated systems have it, too.
    programs.push(Program::new("/System/storekeeper", ""));
    // Messages for Android apps. Ends at once unless the user allowed them.
    programs.push(Program::new("/System/bin/axe", "axe keep login"));
    // The index for the search, with the rights of this user.
    programs.push(Program::new("/System/bin/searchd", ""));
    // This is a one-shot login check. Skip it before setup, including
    // sessions with no stored profile. Use the bundle so grants still apply.
    let mut name = [0u8; 64];
    let len = process::getusername(process::getuid(), &mut name) as usize;
    if let Some(user) = name.get(..len).and_then(|b| core::str::from_utf8(b).ok()) {
        let path = alloc::format!("/Users/{user}/.assistant.json");
        if !user.is_empty() && anyos_std::fs::stat(&path, &mut [0; 7]) == 0 {
            programs.push(Program::new("/Applications/Assistant.app", "Assistant --devices"));
        }
    }
    // The helper reads per-user opt-in flags and exits without opening a window.
    let mut home = [0u8; 512];
    let home_len = process::gethomedir(process::getuid(), &mut home) as usize;
    if let Some(home) = home.get(..home_len).and_then(|b| core::str::from_utf8(b).ok()) {
        let definitions = alloc::format!("{}/.config/anysonar/shares.json", home.trim_end_matches('/'));
        if anyos_std::fs::stat(&definitions, &mut [0; 7]) == 0 {
            programs.push(Program::new("/Applications/anysonar.app", "anysonar --reconnect"));
        }
    }
    programs
}
