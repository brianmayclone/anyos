//! Why an installation failed, in a sentence for the user. The log keeps the
//! messages of the tools.
use alloc::string::String;

pub const OFFLINE: &str = "Check your internet connection and try again.";

pub const NOT_APPROVED: &str = "Administrator approval was not granted. Choose Get to try again.";

pub fn linux_install(error: &'static str, local_file: bool) -> &'static str {
    match error {
        NOT_APPROVED if local_file => "Administrator approval was not granted. Select the file again to retry.",
        _ => error,
    }
}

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

/// Keep library diagnostics in the worker log. Only these translation keys
/// reach the status bar and alert, including for previously unknown errors.
pub fn windows(error: &str, removing: bool) -> &'static str {
    match error {
        "Installation cancelled" => "Installation cancelled",
        "Administrator approval required" => "Administrator approval is required.",
        "Restart required" => "Restart required",
        "Invalid MSI checksum" | "Original MSI package not found"
        | "Windows installation has changed" | "Windows product not installed" =>
            "This installation could not be verified.",
        _ if removing => "The app could not be removed.",
        "Installer checksum mismatch" => "The download could not be verified. Try again.",
        "Download failed" => "The download failed. Check your internet connection and try again.",
        "Cannot allocate download name" | "Cannot create download" | "Cannot publish download"
        | "Cannot save download" => "The installer could not be saved. Check the available space.",
        "Already installed" | "Already installed from another listing"
        | "Another version is installed" => "This app is already installed.",
        "Ambiguous application bundle" | "Ambiguous or unchanged registration"
        | "Ambiguous registration" | "Application bundle not found"
        | "Conflicting bundle path" | "Conflicting installation metadata"
        | "Conflicting registration" | "No installation change detected"
        | "Windows Installer package was not registered" =>
            "The installer finished, but the app could not be identified.",
        _ => "The app could not be installed.",
    }
}

#[test]
fn windows_errors_keep_technical_details_out_of_alerts() {
    assert_eq!(windows("Installation cancelled", true), "Installation cancelled");
    assert_eq!(windows("Already installed from another listing", false), "This app is already installed.");
    assert_eq!(windows("Conflicting installation metadata", false),
        "The installer finished, but the app could not be identified.");
    assert_eq!(windows("Installer checksum mismatch", false), "The download could not be verified. Try again.");
    assert_eq!(windows("Unknown failure", true), "The app could not be removed.");
    assert_eq!(windows("Unknown failure", false), "The app could not be installed.");
}
