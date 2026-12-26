//! What the finished list of the App Store was made from. As long as this is
//! the same, nobody has to read the large catalogs again.
use super::{general, info, publish, read, signatures, Files, SOURCES, TWO_FAS};
use crate::repo::hex;
use anyos_std::{format, fs, String, Vec};
use core::fmt::Write;
use libtls::crypto::sha256::sha256;

/// Everything besides the catalogs that decides about a row.
const PROGRAMS: [&str; 3] = ["/System/bin/axe", "/System/axe/system/bin/axe-profiles", "/System/axe/system/bin/axe-runtime"];

fn path(dir: &str) -> String {
    format!("{dir}/catalog.stamp")
}

fn now(dir: &str) -> Option<String> {
    let mut text = String::new();
    for jar in signatures(dir) {
        let _ = writeln!(text, "{}", hex(&sha256(&jar?)));
    }
    // Enough to notice a missing or shortened file without reading it.
    for source in &SOURCES {
        let _ = writeln!(text, "{:?}", info(&Files { dir, source }.at("index-v2.json"))?);
    }
    for name in ["catalog.tsv", "icons.tsv"] {
        let _ = writeln!(text, "{:?}", info(&format!("{dir}/{name}"))?);
    }
    for name in PROGRAMS {
        let _ = writeln!(text, "{:?}", info(name));
    }
    let _ = writeln!(text, "{} {}", crate::apps::ready(), general(dir, TWO_FAS));
    for (id, app) in crate::apps::installed() {
        let _ = writeln!(text, "{} {} {}", id, app.code, app.signer);
    }
    Some(hex(&sha256(text.as_bytes())))
}

/// What the finished list says about installed apps.
#[derive(Clone, Default)]
pub(super) struct Listed {
    /// How many have a newer version in it.
    pub updates: usize,
    /// Those that have their row from a later source, because it has their
    /// publisher. Without the app the row comes from another source.
    pub moved: Vec<String>,
}

/// Remember the list that was just written.
pub(super) fn set(dir: &str, listed: &Listed) {
    if let Some(stamp) = now(dir) {
        let _ = publish(&path(dir), format!("{stamp} {} {}", listed.updates, listed.moved.join(",")).as_bytes());
    }
}

/// The next refresh reads and checks everything again.
pub(super) fn clear(dir: &str) {
    fs::unlink(&path(dir));
}

/// What the finished list says, if it is still right.
pub(super) fn current(dir: &str) -> Option<Listed> {
    let bytes: Vec<u8> = read(&path(dir), 65536).ok()?;
    let mut parts = core::str::from_utf8(&bytes).ok()?.splitn(3, ' ');
    let stamp = parts.next()?;
    let updates = parts.next()?.parse().ok()?;
    let moved = parts.next()?.split(',').filter(|id| !id.is_empty()).map(String::from).collect();
    (now(dir)? == stamp).then_some(Listed { updates, moved })
}
