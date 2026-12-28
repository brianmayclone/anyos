//! API set contracts for PE32+: `api-ms-win-<family>-lN-N-N` names a group of
//! functions, not a file. System32 holds files only for contracts with routes
//! of their own; every other contract resolves to the library that implements
//! the family.

/// Longest matching family first.
const HOSTS: &[(&str, &str)] = &[
    ("core-com", "combase.dll"),
    ("core-marshal", "combase.dll"),
    ("core-winrt", "combase.dll"),
    ("core-registry", "advapi32.dll"),
    ("core-shlwapi", "shlwapi.dll"),
    ("core-version", "version.dll"),
    ("core", "kernel32.dll"),
    ("crt", "ucrtbase.dll"),
    ("downlevel-shlwapi", "shlwapi.dll"),
    ("eventing", "advapi32.dll"),
    ("gdi", "gdi32.dll"),
    ("mm-time", "winmm.dll"),
    ("ntuser", "user32.dll"),
    ("power", "powrprof.dll"),
    ("ro-typeresolution", "wintypes.dll"),
    ("security", "advapi32.dll"),
    ("service", "advapi32.dll"),
    ("shcore", "shcore.dll"),
    ("shell", "shell32.dll"),
];

/// The same for `ext-ms-win-<family>-lN-N-N`: contracts that not every edition
/// of Windows has. A program expects an unknown one to be missing.
const EXTENSION_HOSTS: &[(&str, &str)] = &[("uiacore", "uiautomationcore.dll")];

/// The host of a normalized contract name (lower case, with `.dll`). Unknown
/// families and names without a level stay missing, as on Windows.
pub(crate) fn host(name: &str) -> Option<&'static str> {
    let name = name.strip_suffix(".dll")?;
    let (hosts, contract) = match name.strip_prefix("api-ms-win-") {
        Some(contract) => (HOSTS, contract),
        None => (EXTENSION_HOSTS, name.strip_prefix("ext-ms-win-")?),
    };
    let (family, level) = contract.rsplit_once("-l")?;
    let mut parts = level.split('-');
    let mut number = || {
        parts.next().filter(|n| (1..=2).contains(&n.len()) && n.bytes().all(|c| c.is_ascii_digit()))?
            .parse::<u32>().ok()
    };
    // As on Windows, the last number does not matter. The C runtime only has
    // l1-1 contracts, no other family goes beyond l3 or a minor version of 4.
    let (major, minor) = if family.starts_with("crt-") { (1, 1) } else { (3, 4) };
    let known = (1..=major).contains(&number()?) && (1..=minor).contains(&number()?) && number().is_some();
    if !known || parts.next().is_some() {
        return None;
    }
    hosts.iter().find(|(prefix, _)| {
        family.strip_prefix(prefix).is_some_and(|rest| rest.is_empty() || rest.starts_with('-'))
    }).map(|&(_, host)| host)
}
