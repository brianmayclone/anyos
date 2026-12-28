//! `sandbox_init_with_parameters`: a program gives up rights.
//!
//! macOS programs describe their rules in a language of their own. It is not
//! interpreted here. The browsers that use it, Firefox and Chromium with all
//! that is built on it, pass the same few parameters, and what these mean is
//! known: the folders to read. The kernel enforces a stricter set for all of
//! them (`kernel/src/task/confinement.rs`): nothing is written, no network, no
//! other processes, and only the named folders are read. The process of
//! Chromium for the network keeps the network and the folders of its data.
//! Other rules are not applied, and `sandbox_check` says so.
use std::ffi::{c_char, c_int, CStr, CString};
use std::sync::atomic::{AtomicBool, Ordering::*};

const CONFINE: i64 = 0x4d58_4c4b;
/// Whether this process has given up its rights.
static DONE: AtomicBool = AtomicBool::new(false);

struct Parameters(Vec<(String, String)>);

impl Parameters {
    /// Names and values in turn, up to a null pointer.
    unsafe fn read(mut at: *const *const c_char) -> Self {
        let mut all = Vec::new();
        let text = |p: *const c_char| CStr::from_ptr(p).to_string_lossy().into_owned();
        while !at.is_null() && !(*at).is_null() && !(*at.add(1)).is_null() {
            all.push((text(*at), text(*at.add(1))));
            at = at.add(2);
        }
        Self(all)
    }
    fn get(&self, name: &str) -> Option<&str> {
        self.0.iter().find(|p| p.0 == name).map(|p| p.1.as_str()).filter(|v| !v.is_empty())
    }
    fn is(&self, name: &str) -> bool {
        self.get(name) == Some("TRUE")
    }
}

/// The kernel compares paths without links.
fn real(path: &str) -> String {
    std::fs::canonicalize(path).map_or_else(|_| path.to_owned(), |p| p.to_string_lossy().into_owned())
}

fn rules(p: &Parameters) -> Vec<u8> {
    let mut out = Vec::new();
    let mut rule = |sign: u8, path: &str| {
        let path = real(path);
        if path.starts_with('/') && (path.len() > 1 || sign == b'+') {
            out.push(sign);
            out.extend_from_slice(path.as_bytes());
            out.push(0);
        }
    };
    let home = p.get("HOME_PATH").map(str::to_owned).or_else(|| std::env::var("HOME").ok()).filter(|h| h.starts_with('/'));
    // What this runtime itself reads later: libraries and fonts.
    rule(b'+', &crate::dyld::library_root());
    rule(b'+', "/System/fonts");
    rule(b'+', "/Library/Fonts");
    if let Some(home) = &home {
        for folder in ["Fonts", "Colors", "ColorSync/Profiles", "Spelling"] {
            rule(b'+', &format!("{home}/Library/{folder}"));
        }
    }
    if let Ok(fonts) = std::env::var("MXE_FONTS") {
        rule(b'+', &fonts);
    }
    let named = ["BUNDLE_PATH", "COMPONENT_PATH", "APP_PATH", "APP_BINARY_PATH", "PLUGIN_PATH", "PLUGIN_BINARY_PATH", "TESTING_READ_PATH1", "TESTING_READ_PATH2", "TESTING_READ_PATH3", "TESTING_READ_PATH4"];
    for path in named.iter().filter_map(|name| p.get(name)) {
        rule(b'+', path);
    }
    let profile = p.get("PROFILE_DIR");
    // The process for local files (`file://`) reads what the user may read,
    // but neither keys nor the data of programs.
    if p.is("SANDBOX_LEVEL_1") || p.is("SANDBOX_LEVEL_2") {
        rule(b'+', "/");
        for path in ["/System/etc", "/System/users", "/System/settings"] {
            rule(b'-', path);
        }
        if let Some(home) = &home {
            for folder in ["Library", ".ssh", ".gnupg", ".config"] {
                rule(b'-', &format!("{home}/{folder}"));
            }
        }
        profile.into_iter().for_each(|path| rule(b'-', path));
    }
    // Chromium: the process that talks to servers for all others.
    if let Some(count) = p.get("NETWORK_SERVICE_STORAGE_PATHS_COUNT").and_then(|n| n.parse::<usize>().ok()) {
        for path in (0..count.min(16)).filter_map(|n| p.get(&format!("NETWORK_SERVICE_STORAGE_PATH_{n}"))) {
            rule(b'w', path);
        }
    }
    if let Some(profile) = profile {
        rule(b'+', &format!("{profile}/extensions"));
        rule(b'+', &format!("{profile}/chrome"));
    }
    if p.get("NETWORK_SERVICE_STORAGE_PATHS_COUNT").is_some() {
        out.extend_from_slice(b"n\0");
    }
    out
}

pub unsafe extern "C" fn sandbox_init_with_parameters(rules_text: *const c_char, _flags: u64, values: *const *const c_char, error: *mut *mut c_char) -> c_int {
    if !error.is_null() {
        *error = std::ptr::null_mut();
    }
    let parameters = Parameters::read(values);
    if crate::debug() {
        parameters.0.iter().for_each(|(name, value)| eprintln!("mxe: sandbox: {name} = {value}"));
        if crate::NAME_FILES.load(std::sync::atomic::Ordering::Relaxed) && !rules_text.is_null() {
            eprintln!("mxe: sandbox: {}", CStr::from_ptr(rules_text).to_string_lossy());
        }
    }
    let known = ["APP_PATH", "PLUGIN_PATH"].iter().any(|n| parameters.get(n).is_some()) || (parameters.get("BUNDLE_PATH").is_some() && parameters.get("BROWSER_PID").is_some());
    if !known {
        // macOS would apply them. An error would end programs that work, so
        // the program goes on, but nobody should take it for protected. Not in
        // the report: that one is shown when a program fails.
        let names: Vec<_> = parameters.0.iter().map(|p| p.0.as_str()).collect();
        eprintln!(
            "mxe: sandbox: these rules are not known and NOT applied, the process keeps its rights (parameters: {})",
            if names.is_empty() { "none".into() } else { names.join(", ") }
        );
        return 0;
    }
    let rules = rules(&parameters);
    if let Some(name) = parameters.get("CRASH_PORT").and_then(|n| CString::new(n).ok()) {
        super::port::bootstrap::keep(&name);
    }
    // The rules of Chromium leave the way to the service of its browser open.
    if let (Some(bundle), Some(browser)) = (parameters.get("BUNDLE_ID"), parameters.get("BROWSER_PID")) {
        if let Ok(name) = CString::new(format!("{bundle}.MachPortRendezvousServer.{browser}")) {
            super::port::bootstrap::keep(&name);
        }
    }
    crate::debug!("sandbox: this process gives up its rights");
    crate::arm64::leave_cache();
    if libc::syscall(CONFINE, rules.as_ptr(), rules.len()) == 0 {
        DONE.store(true, Release);
        return 0;
    }
    let reason = std::io::Error::last_os_error();
    // Another kernel, for tests on the computer of a developer.
    if reason.raw_os_error() == Some(libc::ENOSYS) {
        crate::debug!("sandbox: this kernel has none, nothing is enforced");
        // Chromium ends its processes without rules. To test the rest of it
        // there, a developer may say that they apply; anyOS never does.
        DONE.store(std::env::var_os("MXE_TEST_WITHOUT_SANDBOX").is_some(), Release);
        return 0;
    }
    if !error.is_null() {
        let text = CString::new(format!("sandbox: {reason}")).unwrap_or_default();
        *error = super::given::strdup(text.as_ptr());
    }
    -1
}
/// Without the name of an operation: whether rules apply to a process. What
/// they allow is up to the kernel, others than the own process are not known.
pub unsafe extern "C" fn sandbox_check(pid: c_int, _operation: *const c_char, _kind: c_int) -> c_int {
    (pid == libc::getpid() && DONE.load(Acquire)) as c_int
}
