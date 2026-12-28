//! Which program a command means, and the command given when the terminal was
//! started.

use anyos_std::{String, Vec, process};
use libshellcommon;

use crate::app;

/// Load system and user env files. Returns collected aliases as (name, value) tuples.
pub(crate) fn load_dotenv() -> Vec<(String, String)> {
    let alias_defs = libshellcommon::load_dotenv();
    alias_defs.into_iter().map(|a| (a.name, a.value)).collect()
}

/// Resolve a bare command name via PATH — delegates to anyos_std::shell.
fn resolve_from_path(cmd: &str) -> Option<String> {
    anyos_std::shell::resolve_from_path(cmd)
}

/// Resolve a bare command name to a GUI app bundle if one exists under
/// /Applications/ (case-insensitive stem match).
fn resolve_from_applications(cmd: &str) -> Option<String> {
    anyos_std::shell::resolve_from_applications(cmd)
}

/// Full command resolution: PATH → /Applications/ → /System/bin/ fallback.
pub(crate) fn resolve_cmd(cmd: &str, cwd: &str) -> String {
    anyos_std::shell::resolve_cmd_path(cmd, cwd)
}

pub(crate) fn startup_command() -> String {
    let mut args_buf = [0u8; anyos_std::process::ARGS_MAX];
    let raw = process::args(&mut args_buf).trim();
    if raw.is_empty() {
        return String::new();
    }
    if let Some(pos) = raw.find("--run ") {
        return String::from(raw[pos + 6..].trim());
    }
    String::new()
}

pub(crate) fn run_startup_command(command: &str) {
    if command.is_empty() {
        return;
    }
    let Some(sess) = app().active_session_mut() else {
        return;
    };
    sess.buf.write_str(command);
    sess.buf.write_str("\n");
    let (_cont, foreground, _su) = sess.shell.execute_single_command(command, &mut sess.buf);
    if let Some(fp) = foreground {
        sess.fg_proc = Some(fp);
    }
}
