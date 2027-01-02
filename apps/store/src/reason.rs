//! Why an installation failed, in a sentence for the user. The log keeps the
//! messages of the tools.
use alloc::string::String;

pub const UNREADABLE_DEB: &str = "Cannot read this package. Download the .deb file again or choose another one.";

/// Keep completed steps in Details, but only diagnose the current step.
pub struct InstallLog {
    pub text: String,
    completed: usize,
}

impl InstallLog {
    pub const fn new() -> Self {
        Self { text: String::new(), completed: 0 }
    }

    pub fn clear(&mut self) {
        self.text.clear();
        self.completed = 0;
    }

    pub fn command_succeeded(&mut self) {
        self.completed = self.text.len();
    }

    pub fn trim(&mut self, limit: usize) {
        if self.text.len() > limit {
            let mut cut = self.text.len() - limit / 2;
            while !self.text.is_char_boundary(cut) {
                cut += 1;
            }
            self.text.drain(..cut);
            self.completed = self.completed.saturating_sub(cut);
        }
    }

    pub fn failure_reason(&self) -> Option<String> {
        of(&self.text[self.completed..])
    }
}

#[test]
fn successful_command_keeps_details_without_masking_the_next_failure() {
    let mut log = InstallLog::new();
    let network = "[ERROR] download: failed after 4 attempts: libhttp failed with status 0 error 2\n";
    log.text.push_str(network);
    assert_eq!(log.failure_reason().as_deref(), Some(OFFLINE));
    log.command_succeeded();
    assert_eq!(log.text, network);
    assert_eq!(log.failure_reason(), None);
    log.text.push_str("[ERROR] Authorization service is busy.\n");
    let busy = Some("Authorization service is busy.");
    assert_eq!(log.failure_reason().as_deref(), busy);
    log.trim(100);
    assert_eq!(log.failure_reason().as_deref(), busy);
    log.command_succeeded();
    log.text.push_str(&"ä".repeat(80));
    log.text.push_str("\n[ERROR] Authorization service is busy.\n");
    log.trim(102);
    assert_eq!(log.failure_reason().as_deref(), busy);
    log.command_succeeded();
    log.clear();
    log.text.push_str(network);
    assert_eq!(log.failure_reason().as_deref(), Some(OFFLINE));
}

pub const OFFLINE: &str = "Check your internet connection and try again.";

pub const NOT_APPROVED: &str = "Administrator approval was not granted. Choose Get to try again.";

const UPDATE_NOT_APPROVED: &str = "Administrator approval was not granted. Choose Update to try again.";
const FILE_NOT_APPROVED: &str = "Administrator approval was not granted. Select the file again to retry.";
pub const APPROVAL_MISSING: &str = "Administrator approval was not granted.";

// A declined or expired prompt offers a retry without a failure alert.
pub fn approval_missing(error: &str) -> bool {
    matches!(error, NOT_APPROVED | UPDATE_NOT_APPROVED | FILE_NOT_APPROVED | APPROVAL_MISSING)
}

#[test]
fn approval_outcomes_keep_their_retry_action() {
    assert!(approval_missing(linux_install(NOT_APPROVED, false, false)));
    assert!(approval_missing(linux_install(NOT_APPROVED, true, false)));
    assert!(approval_missing(APPROVAL_MISSING));
    assert_ne!(linux_install(NOT_APPROVED, true, false), NOT_APPROVED);
    assert!(!approval_missing("Failed to remove"));
    assert!(!approval_missing("Installation cancelled"));
}

pub fn linux_install(error: &'static str, local_file: bool, update: bool) -> &'static str {
    match error {
        NOT_APPROVED if local_file => FILE_NOT_APPROVED,
        NOT_APPROVED if update => UPDATE_NOT_APPROVED,
        _ => error,
    }
}

// wget returns 8 for an HTTP error or a redirect without a location.
fn server_answered(failure: &str) -> bool {
    failure.ends_with(": wget exited with status 8")
        || failure.split_once(": libhttp failed with status ")
            .and_then(|(_, tail)| tail.split_whitespace().next())
            .and_then(|status| status.parse::<u16>().ok())
            .is_some_and(|status| (100..600).contains(&status))
}

// Read transfers backwards. A response supersedes earlier attempts only
// across explicit downloader switches. Keep the final error itself.
fn recent_lines(log: &str) -> impl Iterator<Item = &str> {
    let mut answered = false;
    let mut fallback = false;
    log.lines().rev().filter(move |line| {
        let (level, text) = line.split_once(char::is_whitespace).unwrap_or(("", ""));
        let text = text.trim_start();
        if level == "[OK]" && text.starts_with("download: received ") {
            answered = true;
        } else if level == "[ERROR]" && text.starts_with("download: failed after ") {
            let superseded = fallback;
            answered = superseded || server_answered(text);
            fallback = false;
            return !superseded;
        } else if !text.starts_with("download: ") {
            answered = false;
        }
        fallback = answered && level == "[WARN]" && text.starts_with("download: falling back to ");
        true
    })
}

/// Skip the final generic worker summary and look for the actual diagnostic of
/// the tool.
fn diagnostics(log: &str) -> impl Iterator<Item = &str> {
    recent_lines(log).filter_map(|line| {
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

/// LXE reports status 0 when no server answered. AXE may report individual source failures before the summary.
fn offline(log: &str, reason: &str) -> bool {
    reason == "Android HTTPS download failed"
        || (reason == REFRESH && log.lines().any(|line| {
            line.starts_with("axe: ") && line.trim_end().ends_with(": Android HTTPS download failed")
        }))
        || recent_lines(log).any(|line| {
            line.starts_with("[ERROR]") && line.contains("libhttp failed with status 0")
        })
}

const REFRESH: &str = "Refresh the app catalog first";
const INCOMPLETE: &str = "Linux package setup is incomplete. See Details and try installing again in the Store.";

pub fn of(log: &str) -> Option<String> {
    let mut errors = diagnostics(log);
    let reason = errors.next()?;
    let incomplete = reason.starts_with("lxe ")
        && (reason.contains(": incomplete setup. Retry with lxe ")
            || reason.ends_with(": missing runtime files or desktop caches"));
    // The setup summary can follow the actual error. Ignore older attempts.
    let cause = if incomplete { errors.next().unwrap_or(reason) } else { reason };
    // A fallback transfer can run out of space after a network error.
    if cause.starts_with("lxe apt: Not enough disk space on ") {
        return Some(plain(cause).chars().take(180).collect());
    }
    if cause.starts_with("lxe ldconfig: ") && cause.contains(" exited with status ") {
        return Some(INCOMPLETE.into());
    }
    if let Some(detail) = reason.strip_prefix("lxe pkg: ") {
        match detail {
            "cannot read the file" => return Some("Could not read the file. Select the .deb file again to retry.".into()),
            "this is not a Debian package, or it is damaged" | "the package has no valid name or version" => {
                return Some(UNREADABLE_DEB.into());
            }
            "the package is for another kind of processor" => return Some("The package is for another processor.".into()),
            "package name does not match" => {
                return Some("This file is for a different package. Choose the file for this app.".into());
            }
            _ => {}
        }
    }
    if offline(log, reason) {
        return Some(OFFLINE.into());
    }
    if incomplete {
        return Some(INCOMPLETE.into());
    }
    Some(plain(reason).chars().take(180).collect())
}

const NOT_OURS: &str = "The app is not installed, or the Store did not install it.";

/// The tools name themselves in their messages. The user knows the systems.
fn plain(reason: &str) -> String {
    let known = match reason {
        "Package absent from signed index" => REFRESH,
        "Another AXE transaction is running" => "Another Android installation is running.",
        "The app is not installed, or LXE did not install it." => NOT_OURS,
        _ if reason.ends_with(" is not an application installed by MXE") => NOT_OURS,
        "the image contains an installer package of an old kind, which MXE does not support" => {
            "The image contains an installer package of an old kind that is not supported."
        }
        _ if reason.starts_with("lxe init: bootstrap incomplete") => INCOMPLETE,
        _ => "",
    };
    if !known.is_empty() {
        return known.into();
    }
    // Leave out the command, as in `lxe apt: `.
    let text = match reason.split_once(": ") {
        Some((command, text)) if command.starts_with("lxe ") && command.split(' ').count() == 2 => text,
        _ => reason,
    };
    let mut out = String::new();
    for part in text.split_inclusive(|c: char| !c.is_ascii_alphanumeric()) {
        let word = part.trim_end_matches(|c: char| !c.is_ascii_alphanumeric());
        out.push_str(match word {
            "LXE" => "Linux",
            "AXE" => "Android",
            "MXE" => "macOS",
            "WXE" => "Windows",
            _ => word,
        });
        out.push_str(&part[word.len()..]);
    }
    out
}

#[test]
fn reasons_name_the_system_and_not_the_tool() {
    let told = |line: &str| of(&std::format!("{line}\n")).unwrap();
    assert_eq!(told("axe: Another AXE transaction is running"), "Another Android installation is running.");
    assert_eq!(told("[ERROR] lxe apt: disk is full"), "disk is full");
    assert_eq!(told("mxe: a.app is not an application installed by MXE"), NOT_OURS);
    assert_eq!(told("[ERROR] AXE: größer, LXE!"), "Android: größer, Linux!");
    assert_eq!(told("[ERROR] file RELAXED: gone"), "file RELAXED: gone");
}

#[test]
fn damaged_debian_metadata_keeps_the_file_retry_hint() {
    for cause in ["this is not a Debian package, or it is damaged", "the package has no valid name or version"] {
        let log = std::format!("[ERROR] libhttp failed with status 0\n[ERROR] lxe pkg: {cause}\nlxe exited with code 1\n");
        assert_eq!(of(&log).as_deref(), Some(UNREADABLE_DEB));
    }
}

#[test]
fn unreadable_local_file_offers_reselection_without_assuming_damage() {
    let log = "[ERROR] libhttp failed with status 0\n[ERROR] lxe pkg: cannot read the file\n";
    assert_eq!(of(log).as_deref(), Some("Could not read the file. Select the .deb file again to retry."));
    assert_eq!(of("[ERROR] lxe apt: cannot read the file").as_deref(), Some("cannot read the file"));
}

#[test]
fn processor_mismatch_takes_priority_over_earlier_transfer_errors() {
    let log = "[ERROR] libhttp failed with status 0\n\
               [ERROR] lxe pkg: the package is for another kind of processor\n\
               lxe exited with code 1\nERROR: The installation failed.\n";
    assert_eq!(of(log).as_deref(), Some("The package is for another processor."));
}

#[test]
fn a_different_package_requires_another_file() {
    let log = "[ERROR] libhttp failed with status 0\n\
               [ERROR] lxe pkg: package name does not match\n\
               lxe exited with code 1\nERROR: The installation failed.\n";
    assert_eq!(of(log).as_deref(), Some("This file is for a different package. Choose the file for this app."));
}

#[test]
fn busy_approval_is_an_error_and_keeps_its_reason() {
    for log in [
        "mxe: Authorization service is busy.\nmxe exited with code 1\n",
        "[ERROR] Authorization service is busy.\nlxe exited with code 1\n",
    ] {
        let reason = of(log).unwrap();
        assert_eq!(reason, "Authorization service is busy.");
        assert!(!approval_missing(&reason));
    }
}

#[test]
fn a_missing_network_is_named() {
    let setup = |status| std::format!(
        "[OK]\tdownload: url http://example.org/a\n\
         [ERROR]\tdownload: failed after 4 attempts: wget exited with status 4\n\
         [ERROR]\tdownload: failed after 4 attempts: libhttp failed with status {status} error 2\n\
         [ERROR]\tlxe init: bootstrap incomplete; see diagnostics above\n\
         ERROR: The installation failed.\n");
    assert_eq!(of(&setup(0)).as_deref(), Some(OFFLINE));
    assert_eq!(of(&setup(404)).as_deref(), Some(INCOMPLETE));
    assert_eq!(of("axe: Android HTTPS download failed\n").as_deref(), Some(OFFLINE));
}

#[test]
fn android_catalog_errors_keep_the_refresh_action() {
    let refresh = "Refresh the app catalog first";
    for message in [refresh, "Package absent from signed index"] {
        let log = std::format!("axe: {message}\naxe exited with code 1\n");
        assert_eq!(of(&log).as_deref(), Some(refresh));
    }
    let log = "axe: F-Droid: Android HTTPS download failed\naxe: Refresh the app catalog first\n";
    assert_eq!(of(log).as_deref(), Some(OFFLINE));
    let invalid = "The catalog does not match its signature";
    assert_eq!(of(&std::format!("axe: {invalid}")).as_deref(), Some(invalid));
}

#[test]
fn incomplete_linux_setup_offers_a_store_retry() {
    for log in [
        "[ERROR] lxe blender: incomplete setup. Retry with lxe blender --setup.\n",
        "[ERROR] lxe libreoffice: incomplete setup. Retry with lxe libreoffice --setup.\n",
        "[ERROR] lxe gimp: missing runtime files or desktop caches\n",
    ] {
        assert_eq!(of(log).as_deref(), Some(INCOMPLETE));
        let cache = "[ERROR]\tlxe ldconfig: '/sbin/ldconfig' exited with status 1\n";
        assert_eq!(of(cache).as_deref(), Some(INCOMPLETE));
        assert_eq!(of(&std::format!("{cache}{log}")).as_deref(), Some(INCOMPLETE));
        let earlier = "[ERROR] libhttp failed with status 0\n";
        assert_eq!(of(&std::format!("{earlier}{cache}{log}")).as_deref(), Some(INCOMPLETE));
        let offline = std::format!("[ERROR] libhttp failed with status 0\n{log}");
        assert_eq!(of(&offline).as_deref(), Some(OFFLINE));
    }
}

#[test]
fn linux_disk_space_failure_after_network_fallback() {
    let transfer = "[ERROR]\tdownload: failed after 4 attempts: libhttp failed with status 0 error 2\n";
    let retry = "[WARN]\tdownload: falling back to wget\n";
    let space = "Not enough disk space on /. Need at least 8 MiB, 2 MiB free. Target: /cache/file";
    let disk = std::format!("[ERROR]\tlxe apt: {space}\n");
    let setup = "[ERROR]\tlxe gimp: missing runtime files or desktop caches\n";
    for suffix in ["", setup] {
        let log = std::format!("{transfer}{retry}{disk}{suffix}");
        assert_eq!(of(&log).as_deref(), Some(space));
    }
    assert_eq!(of(&std::format!("{disk}{transfer}")).as_deref(), Some(OFFLINE));
}

#[test]
fn a_server_response_on_fallback_supersedes_the_initial_network_failure() {
    let offline = "[ERROR]\tdownload: failed after 4 attempts: libhttp failed with status 0 error 2\n";
    let wget = "[WARN]\tdownload: falling back to wget\n";
    let server = "[ERROR]\tdownload: failed after 4 attempts: wget exited with status 8\n";
    let retry = "[ERROR]\tdownload: failed after 4 attempts: wget exited with status 4\n\
                 [WARN]\tdownload: falling back to libhttp\n";
    let response = "[ERROR]\tdownload: failed after 4 attempts: libhttp failed with status 404 error 1\n";
    let setup = "[ERROR]\tlxe init: bootstrap incomplete; see diagnostics above\n";
    for result in [server.into(), std::format!("{retry}{response}")] {
        let log = std::format!("{offline}{wget}{result}{setup}");
        assert_eq!(of(&log).as_deref(), Some(INCOMPLETE));
        assert_eq!(of(&std::format!("{offline}{log}")).as_deref(), Some(OFFLINE));
    }
    let log = std::format!("{offline}{wget}{retry}{offline}{setup}");
    assert_eq!(of(&log).as_deref(), Some(OFFLINE));
}

#[test]
fn a_recovered_transfer_does_not_hide_later_failures() {
    let failed = "[ERROR]\tdownload: failed after 4 attempts: libhttp failed with status 0 error 2\n";
    let received = "[WARN]\tdownload: falling back to wget\n[OK]\tdownload: received 512 bytes in 20 ms\n";
    let setup = "[ERROR]\tlxe gimp: missing runtime files or desktop caches\n";
    let recovered = std::format!("{failed}{received}");
    assert_eq!(of(&recovered), None);
    assert_eq!(of(&std::format!("{recovered}{setup}")).as_deref(), Some(INCOMPLETE));
    assert_eq!(of(&std::format!("{recovered}{failed}{setup}")).as_deref(), Some(OFFLINE));
    let other = "[ERROR]\tlxe apt remove: vim is needed by git\n";
    assert_eq!(of(&std::format!("{other}{recovered}")).as_deref(), Some("vim is needed by git"));
}

#[test]
fn a_successful_seed_does_not_clear_another_packages_network_failure() {
    let failed = "[ERROR]\tdownload: failed after 4 attempts: libhttp failed with status 0 error 2\n";
    let next = "[ERROR]\tlxe init: bootstrap seed 'one' failed\n\
                [OK]\tlxe init: bootstrap installing missing seed 'two'\n";
    let received = "[OK]\tdownload: received 512 bytes in 20 ms\n";
    let summary = "[ERROR]\tlxe init: bootstrap incomplete; see diagnostics above\n";
    let retry = "[WARN]\tdownload: falling back to wget\n[OK]\tdownload: url https://example.org/two\n";
    for second in [received.into(), std::format!("{failed}{retry}{received}")] {
        assert_eq!(of(&std::format!("{failed}{next}{second}{summary}")).as_deref(), Some(OFFLINE));
    }
    let wget = "[ERROR]\tdownload: failed after 4 attempts: wget exited with status 4\n";
    let last = "[WARN]\tdownload: falling back to libhttp\n";
    assert_eq!(of(&std::format!("{failed}{retry}{wget}{last}{received}")), None);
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
