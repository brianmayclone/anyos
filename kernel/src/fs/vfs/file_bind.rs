//! Disk file binds and covered mount points must not follow replacements.
//! Disk routes currently identify their backing by path. Reserve the name
//! and its ancestors until the last namespace copy releases the binding.
//! The VFS, including non-LXE callers, must see this reservation.
use super::FsError;
use crate::sync::spinlock::Spinlock;
use alloc::{
    string::String,
    sync::{Arc, Weak},
    vec::Vec,
};

pub(crate) struct Pin {
    path: String,
}

struct Table {
    pins: Vec<Weak<Pin>>,
    changes: Vec<Weak<Change>>,
}

static TABLE: Spinlock<Table> = Spinlock::new(Table {
    pins: Vec::new(),
    changes: Vec::new(),
});

pub(crate) fn pin(path: String) -> Result<Arc<Pin>, FsError> {
    let pin = Arc::new(Pin { path });
    let mut table = TABLE.lock();
    // A rename/delete begun before the pin must finish before the
    // caller validates the backing and publishes the new attachment.
    table.changes.retain(|c| c.strong_count() != 0);
    if table
        .changes
        .iter()
        .filter_map(Weak::upgrade)
        .any(|c| c.touches(&pin))
    {
        return Err(FsError::Busy);
    }
    table.pins.retain(|p| p.strong_count() != 0);
    if table.pins.len() >= 4096 {
        return Err(FsError::TooManyOpenFiles);
    }
    table.pins.push(Arc::downgrade(&pin));
    Ok(pin)
}

impl Pin {
    pub(crate) fn path(&self) -> &str {
        &self.path
    }

    fn covers(&self, changed: &str) -> bool {
        let changed = changed.trim_end_matches('/');
        self.path
            .get(..changed.len())
            .is_some_and(|s| s.eq_ignore_ascii_case(changed))
            && matches!(self.path.as_bytes().get(changed.len()), None | Some(b'/'))
    }
}

pub(super) struct Change {
    path: String,
    replacement: Option<String>,
}

impl Change {
    fn touches(&self, pin: &Pin) -> bool {
        pin.covers(&self.path) || self.replacement.as_ref().is_some_and(|s| pin.covers(s))
    }
}

/// Keep only a weak reference for the duration of this rename or delete.
/// Other backing names remain usable during I/O on an unrelated volume.
pub(super) fn changing(path: &str, replacement: Option<&str>) -> Result<Arc<Change>, FsError> {
    let change = Arc::new(Change {
        path: crate::fs::path::normalize(path),
        replacement: replacement.map(crate::fs::path::normalize),
    });
    let mut table = TABLE.lock();
    table.pins.retain(|p| p.strong_count() != 0);
    if table
        .pins
        .iter()
        .filter_map(Weak::upgrade)
        .any(|p| change.touches(&p))
    {
        return Err(FsError::Busy);
    }
    table.changes.retain(|c| c.strong_count() != 0);
    table.changes.push(Arc::downgrade(&change));
    Ok(change)
}
