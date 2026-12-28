//! Dock entries of programs that got a successor.
use crate::types::DockItem;
use alloc::{string::String, vec::Vec};

/// Programs that another one replaced: former path, name and path of the new one
const REPLACED: &[(&str, &str, &str)] = &[
    ("/Applications/anyOS Code.app", "anyOS Studio", "/Applications/anyOS Studio.app"),
    ("/Applications/VM Manager.app", "AVM", "/Applications/AVM.app"),
];

/// Entries of replaced programs show the new one. True if something changed.
pub fn rename(items: &mut Vec<DockItem>) -> bool {
    let mut changed = false;
    for &(old, name, path) in REPLACED {
        let Some(first) = items.iter().position(|it| it.bin_path == old) else { continue };
        items[first].name = String::from(name);
        items[first].bin_path = String::from(path);
        // The program keeps one place, the first one.
        let mut seen = false;
        items.retain(|it| (it.bin_path != path && it.bin_path != old) || !core::mem::replace(&mut seen, true));
        changed = true;
    }
    changed
}
