//! Read the verified AXE catalog and request refreshes from the system CLI.
use alloc::format;
use anyos_std::process;
use crate::android;
use crate::apkg::PackageInfo;
use alloc::vec::Vec;
use anyos_std::fs::{self, Read};

pub fn catalog() -> Option<Vec<PackageInfo>> {
    let path = &format!("{}/catalog.tsv", libaxe::store_dir()?);
    let mut stat = [0; 7];
    if fs::lstat(path, &mut stat) != 0
        || stat[0] != 0
        || stat[2] & 1 != 0
        || stat[1] as usize > android::MAX_BYTES
    {
        return None;
    }
    let mut file = fs::File::open(path).ok()?;
    let mut buf = alloc::vec![0; stat[1] as usize];
    let mut rest = &mut buf[..];
    while !rest.is_empty() {
        let n = file.read(rest).ok()?;
        if n == 0 {
            return None;
        }
        rest = rest.get_mut(n..)?;
    }
    if file.read(&mut [0]).ok()? != 0 {
        return None;
    }
    let data = core::str::from_utf8(&buf).ok()?;
    Some(
        android::parse(data)?
            .into_iter()
            .map(|(app, name, version, description, present)| PackageInfo {
                name: name.into(),
                version: version.into(),
                description: description.into(),
                android: Some(app),
                linux: None,
                bundle: None,
                present,
                category: "android".into(),
                pkg_type: "AXE".into(),
                size: 0,
                size_installed: 0,
                depends: Vec::new(),
                filename: Default::default(),
            })
            .collect(),
    )
}

pub fn refresh_cached() -> Option<u32> {
    let pid = process::spawn("/System/bin/axe", "axe catalog-cache");
    (!matches!(pid, 0 | u32::MAX)).then_some(pid)
}

pub fn refresh() -> Option<u32> {
    let pid = process::spawn("/System/bin/axe", "axe catalog");
    (!matches!(pid, 0 | u32::MAX)).then_some(pid)
}

pub fn confirmed(id: &str, present: bool) -> bool {
    catalog().is_some_and(|rows| {
        rows.iter()
            .any(|pkg| pkg.present && pkg.android.as_ref().is_some_and(|app| app.id == id))
            == present
    })
}
