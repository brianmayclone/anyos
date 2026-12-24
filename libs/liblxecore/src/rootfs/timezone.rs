//! Linux programs show the clock time of the zone that is set in anyOS.

use super::{linux_path_in_rootfs, path_exists, read_text_file, write_bytes_atomic};
use super::zone_file::{tzif, valid};
use alloc::{format, string::String};
use anyos_std::{fs, timezone};

/// The zone that was handed on last. A zone that somebody selects inside of
/// Linux stays until the one of anyOS changes.
const APPLIED: &str = "/var/lib/lxe/timezone";
const ZONES: &str = "/usr/share/zoneinfo";

/// Called at every program start, so it only reads while nothing changed.
pub(crate) fn refresh(rootfs: &str) {
    let zone = timezone::system_id();
    let applied = linux_path_in_rootfs(rootfs, APPLIED);
    if !valid(&zone) || read_text_file(&applied).is_some_and(|last| last.trim() == zone) {
        return;
    }
    let target = format!("{ZONES}/{zone}");
    let file = linux_path_in_rootfs(rootfs, &target);
    // The tzdata package also knows the rules of earlier years.
    if !path_exists(&file) {
        let Some(data) = rule(&zone).map(|rule| tzif(&rule)) else { return };
        if !write_bytes_atomic(&file, &data) {
            return;
        }
        let _ = fs::chmod(&file, crate::posix::encode(0o644, false));
    }
    let localtime = linux_path_in_rootfs(rootfs, "/etc/localtime");
    let _ = fs::unlink(&localtime);
    if fs::symlink(&target, &localtime) != 0 {
        return;
    }
    let line = format!("{zone}\n");
    write_bytes_atomic(&linux_path_in_rootfs(rootfs, "/etc/timezone"), line.as_bytes());
    write_bytes_atomic(&applied, line.as_bytes());
}

/// The rule in POSIX notation, as it is set or listed for this name.
fn rule(zone: &str) -> Option<String> {
    [timezone::CONF_PATH, timezone::LIST_PATH].iter().find_map(|path| {
        let text = fs::read_to_string(path).ok()?;
        let mut rules = text.lines().filter_map(|line| line.strip_prefix(zone)?.strip_prefix('\t')?.split('\t').next());
        rules.next().map(String::from)
    })
}
