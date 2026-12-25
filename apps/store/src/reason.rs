//! Why an installation failed, in a sentence for the user. The log keeps the
//! messages of the tools.
use alloc::string::String;

pub const OFFLINE: &str = "Check your internet connection and try again.";

/// Skip the final generic worker summary and look for the actual diagnostic of
/// the tool.
fn diagnostic(log: &str) -> Option<&str> {
    log.lines().rev().find_map(|line| {
        let text = line.trim();
        let reason = text
            .strip_prefix("[ERROR]")
            .or_else(|| text.strip_prefix("axe:"))
            .or_else(|| text.strip_prefix("mxe:"))
            .or_else(|| text.strip_prefix("[FATAL]"))?
            .trim();
        let reason = reason
            .strip_prefix("lxe desktop-remove: ")
            .or_else(|| reason.strip_prefix("lxe apt remove: "))
            .unwrap_or(reason);
        (!reason.is_empty() && !reason.starts_with("Administrator approval")).then_some(reason)
    })
}

/// LXE tries wget first and libhttp last. Status 0 means that no server ever
/// answered. AXE has no catalog yet if none could be loaded.
fn offline(log: &str, reason: &str) -> bool {
    matches!(reason, "Android HTTPS download failed" | "Refresh the app catalog first")
        || log.lines().any(|line| {
            line.starts_with("[ERROR]") && line.contains("libhttp failed with status 0")
        })
}

pub fn of(log: &str) -> Option<String> {
    let reason = diagnostic(log)?;
    Some(if offline(log, reason) { OFFLINE.into() } else { reason.chars().take(180).collect() })
}

#[test]
fn a_missing_network_is_named() {
    let setup = |status| std::format!(
        "[OK]\tdownload: url http://example.org/a\n\
         [ERROR]\tdownload: failed after 4 attempts: wget exited with status 4\n\
         [ERROR]\tdownload: failed after 4 attempts: libhttp failed with status {status} error 2\n\
         [ERROR]\tlxe init: bootstrap incomplete; see diagnostics above\n\
         ERROR: LXE could not complete installation.\n");
    assert_eq!(of(&setup(0)).as_deref(), Some(OFFLINE));
    assert_eq!(of(&setup(404)).as_deref(), Some("lxe init: bootstrap incomplete; see diagnostics above"));
    assert_eq!(of("axe: Refresh the app catalog first\n").as_deref(), Some(OFFLINE));
}

#[test]
fn other_reasons_stay() {
    // The second way of downloading worked.
    let log = "[ERROR]\tdownload: failed after 4 attempts: wget exited with status 4\n\
               [ERROR]\tlxe apt remove: vim is needed by git\n[ERROR]\tAdministrator approval missing\n";
    assert_eq!(of(log).as_deref(), Some("vim is needed by git"));
    assert_eq!(of("all good\n"), None);
}
