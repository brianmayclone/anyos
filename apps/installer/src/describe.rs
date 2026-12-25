//! What the destination page says about a drive, in words for everyone.
//! Partition tables and file systems stay in the tools for experts.

use crate::target::DiskEntry;
use anyos_std::{format, i18n::t, String, Vec};

/// An anyOS found on a drive: the drive and the version, if it states one.
pub type Found = (u8, Option<String>);

/// The drives that already hold anyOS.
pub fn installed() -> Vec<Found> {
    crate::helpers::detect_upgrades()
        .into_iter()
        .map(|d| (d.disk_id, d.existing.and_then(|e| e.version)))
        .collect()
}

/// The model of the drive. A number follows if another drive has the same.
pub fn drive(d: &DiskEntry, all: &[DiskEntry]) -> String {
    if d.label.is_empty() {
        return format!("{} {}", t("Disk"), d.disk_id as u16 + 1);
    }
    let model: String = d.label.chars().take(28).collect();
    if all.iter().any(|o| o.disk_id != d.disk_id && o.label == d.label) {
        format!("{} ({})", model, d.disk_id as u16 + 1)
    } else {
        model
    }
}

/// The first line of an entry: the drive, or the part of it that is used.
pub fn title(d: &DiskEntry, all: &[DiskEntry]) -> String {
    match d.replaced_partition() {
        _ if d.existing.is_some() => drive(d, all),
        Some(part) => format!("{} {}", t("Partition"), part as u16 + 1),
        None if d.uses_unallocated_space() => String::from(t("Free space")),
        None => drive(d, all),
    }
}

/// The second line: what is there now, or on which drive the part lies.
pub fn detail(d: &DiskEntry, all: &[DiskEntry], found: &[Found]) -> String {
    if let Some(old) = &d.existing {
        let name = version(old.version.as_deref());
        // Two installations on one drive differ by their partition.
        let twice = all.iter().filter(|o| o.disk_id == d.disk_id).count() > 1;
        return match d.partition_index.filter(|_| twice) {
            Some(part) => format!("{}  ·  {} {}", name, t("Partition"), part as u16 + 1),
            None => name,
        };
    }
    if d.replaced_partition().is_some() || d.uses_unallocated_space() {
        return drive(d, all);
    }
    if d.blank_header {
        return String::from(t("Empty"));
    }
    let mut here = found.iter().filter(|f| f.0 == d.disk_id);
    match (here.next(), here.next()) {
        (Some((_, v)), None) => format!("{}  ·  {}", t("Entire disk"), version(v.as_deref())),
        _ => format!("{}  ·  {}", t("Entire disk"), t("Contains data")),
    }
}

fn version(v: Option<&str>) -> String {
    match v {
        Some(v) => format!("anyOS {}", v),
        None => format!("anyOS ({})", t("Earlier release")),
    }
}
