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
