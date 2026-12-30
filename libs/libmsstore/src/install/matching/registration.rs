// SPDX-License-Identifier: MIT
//! A Store publisher may differ from the publisher in Add/Remove Programs.
//! Only accept the selected installer's complete, unique machine registration.
use super::{Entry, Product};

pub(super) fn verified(p: &Product, observed: &Entry, entries: &[Entry]) -> bool {
    let Some(i) = &p.installer else { return false };
    let Some(r) = &i.registration else {
        return false;
    };
    if p.source != "msstore"
        || !crate::microsoft::valid_id(&p.id)
        || i.kind != "exe"
        || i.scope != "machine"
        || r.version != p.version
        || r.version.is_empty()
        || r.publisher.trim().is_empty()
        || r.name.trim().is_empty()
        || !r.name.eq_ignore_ascii_case(&observed.name)
        || !r.publisher.eq_ignore_ascii_case(&observed.publisher)
        || r.version != observed.version
    {
        return false;
    }
    // Only the plain subset of WXE registry components. Never interpret
    // escapes or allow a suffix of a longer product code to match.
    if r.code.is_empty()
        || r.code.len() > 248
        || !r
            .code
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
    {
        return false;
    }
    let hive = match i.arch.as_str() {
        "x64" => "800000026",
        "x86" => "800000023",
        _ => return false,
    };
    let expected = alloc::format!(
        r"{hive}\KSoftware\KMicrosoft\KWindows\KCurrentVersion\KUninstall\K{}",
        r.code
    );
    let Some((_, expected_leaf)) = expected.rsplit_once('\\') else {
        return false;
    };
    observed.key.eq_ignore_ascii_case(&expected)
        && entries
            .iter()
            .filter(|e| {
                e.key
                    .rsplit_once('\\')
                    .is_some_and(|(_, leaf)| leaf.eq_ignore_ascii_case(expected_leaf))
            })
            .count()
            == 1
}

// A bootstrapper may register a nested executable in the other machine view.
// Require the full publisher record and an exact executable path in DisplayIcon.
// Never use this rule to accept a different publisher or run a command.
pub(super) fn nested(p: &Product, menu: &Entry, entries: &[Entry]) -> bool {
    let Some(i) = &p.installer else { return false };
    let Some(r) = &i.registration else {
        return false;
    };
    if p.source != "msstore"
        || !crate::microsoft::valid_id(&p.id)
        || i.kind != "exe"
        || i.scope != "machine"
        || p.publisher.trim().is_empty()
        || p.version.is_empty()
        || !p.name.eq_ignore_ascii_case(&menu.name)
        || !p.name.eq_ignore_ascii_case(&r.name)
        || !p.publisher.eq_ignore_ascii_case(&r.publisher)
        || p.version != r.version
        || r.code.is_empty()
        || r.code.len() > 248
        || !r
            .code
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b' ' | b'_' | b'-'))
    {
        return false;
    }
    let Some(rest) = menu.target.strip_prefix(r"C:\") else {
        return false;
    };
    let mut parts = rest.split('\\');
    let (Some(root), Some(dir), Some(file)) = (parts.next(), parts.next(), parts.next_back())
    else {
        return false;
    };
    if !(root.eq_ignore_ascii_case("Program Files")
        || root.eq_ignore_ascii_case("Program Files (x86)"))
        || !dir.eq_ignore_ascii_case(&p.name.replace(' ', "-"))
        || rest.contains('/')
        || file.len() <= 4
        || !file.to_ascii_lowercase().ends_with(".exe")
        || super::removal_link(&file[..file.len() - 4], &menu.name)
    {
        return false;
    }
    let leaf = alloc::format!("K{}", r.code.replace(' ', "~0020"));
    let mut keys = entries.iter().filter(|e| {
        e.key
            .rsplit_once('\\')
            .is_some_and(|(_, key)| key.eq_ignore_ascii_case(&leaf))
    });
    let Some(reg) = keys.next() else { return false };
    keys.next().is_none()
        && ["800000023", "800000026"].iter().any(|hive| {
            reg.key.eq_ignore_ascii_case(&alloc::format!(
                r"{hive}\KSoftware\KMicrosoft\KWindows\KCurrentVersion\KUninstall\{leaf}"
            ))
        })
        && reg.name.eq_ignore_ascii_case(&r.name)
        && reg.publisher.eq_ignore_ascii_case(&r.publisher)
        && reg.version == r.version
        && reg.target.eq_ignore_ascii_case(&menu.target)
}
