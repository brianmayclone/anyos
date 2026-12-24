//! `sandbox_init_with_parameters`: a program gives up rights.
//!
//! macOS programs describe their rules in a language of their own. It is not
//! interpreted here. The browsers that use it pass the same few parameters,
//! and what these mean is known: the folders to read. The kernel enforces a
//! stricter set for all of them (`kernel/src/task/confinement.rs`): nothing is
//! written, no network, no other processes, and only the named folders are
//! read. Rules without these parameters are not applied, as before.
use std::ffi::{c_char, c_int, CStr, CString};

const CONFINE: i64 = 0x4d58_4c4b;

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
    let named = ["APP_PATH", "APP_BINARY_PATH", "PLUGIN_PATH", "PLUGIN_BINARY_PATH", "TESTING_READ_PATH1", "TESTING_READ_PATH2", "TESTING_READ_PATH3", "TESTING_READ_PATH4"];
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
    if let Some(profile) = profile {
        rule(b'+', &format!("{profile}/extensions"));
        rule(b'+', &format!("{profile}/chrome"));
    }
    out
}

pub unsafe extern "C" fn sandbox_init_with_parameters(_rules: *const c_char, _flags: u64, values: *const *const c_char, error: *mut *mut c_char) -> c_int {
    if !error.is_null() {
        *error = std::ptr::null_mut();
    }
    let parameters = Parameters::read(values);
    if parameters.get("APP_PATH").is_none() && parameters.get("PLUGIN_PATH").is_none() {
        crate::debug!("sandbox: unknown rules are not applied");
        return 0;
    }
    let rules = rules(&parameters);
    if let Some(name) = parameters.get("CRASH_PORT").and_then(|n| CString::new(n).ok()) {
        super::port::bootstrap::keep(&name);
    }
    crate::debug!("sandbox: this process gives up its rights");
    crate::arm64::leave_cache();
    if libc::syscall(CONFINE, rules.as_ptr(), rules.len()) == 0 {
        return 0;
    }
    let reason = std::io::Error::last_os_error();
    // Another kernel, for tests on the computer of a developer.
    if reason.raw_os_error() == Some(libc::ENOSYS) {
        crate::debug!("sandbox: this kernel has none");
        return 0;
    }
    if !error.is_null() {
        let text = CString::new(format!("sandbox: {reason}")).unwrap_or_default();
        *error = super::given::strdup(text.as_ptr());
    }
    -1
}
