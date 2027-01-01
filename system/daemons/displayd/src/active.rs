//! The daemon owns one live view. A hotplug changes its storage destination
//! without committing a transient layout to the registry.
use super::{apply_layout, display, Change, ConfClient, RegistryScope, DISPLAYD_SCHEMA};
use crate::profiles::Profiles;
use alloc::vec::Vec;

#[derive(Default)]
pub(crate) struct Active {
    profiles: Option<Profiles>,
    pub values: Change,
    pub retry: bool,
    index_conflict: bool,
    first_save: bool,
}

fn connected() -> (Option<Profiles>, Option<u64>) {
    let list = display::list(16);
    let primary = list
        .iter()
        .find(|o| o.is_connected() && o.is_primary())
        .or_else(|| list.iter().find(|o| o.is_connected()))
        .map(|o| o.edid_hash);
    let ports: Vec<_> = list
        .into_iter()
        .filter(|o| o.is_connected() && o.edid_hash != 0)
        .map(|o| (o.id, o.edid_hash, o.original_edid_hash()))
        .collect();
    // An older kernel and a display consisting entirely of synthetic
    // connectors keep the original live-key based behaviour.
    let profile = ports
        .iter()
        .any(|&(_, _, raw)| raw != 0)
        .then(|| Profiles::new(ports));
    (profile, primary)
}

impl Active {
    pub fn activate(&mut self, hotplug: bool) {
        let Some(next) = connected().0 else {
            *self = Self::default();
            super::activate_current_setup();
            return;
        };
        if hotplug && !self.retry && self.profiles.as_ref() == Some(&next) {
            return;
        }
        let Ok(items) = DISPLAYD_SCHEMA.read_all() else {
            self.retry = true;
            return;
        };
        self.retry = false;
        let empty = Profiles::default();
        let previous = if hotplug {
            self.profiles.as_ref().unwrap_or(&empty)
        } else {
            &empty
        };
        let read = |path: &str| {
            let full = DISPLAYD_SCHEMA.full_path(path);
            items.iter().find(|item| item.path == full)?.value.clone()
        };
        // Do not repair a conflicting list implicitly: that would activate
        // unrelated saved fields on the next load.
        let index = read(&crate::keys::setup_key(&next.hash, "edids"));
        self.first_save = index.is_none();
        self.index_conflict = index.is_some_and(|v| !next.matches_index(&v));
        let values = next.load(previous, &self.values.fields, read);
        let _ = DISPLAYD_SCHEMA.write_string("config/active_setup", &next.hash);
        self.profiles = Some(next);
        self.values = Change {
            fields: values,
            projected: true,
        };
    }

    pub fn apply(&self) -> u32 {
        if self.retry {
            return u32::MAX;
        }
        apply_layout(&self.values, None)
    }

    pub fn name(&self, name: &str) -> bool {
        if self.retry || self.index_conflict || connected().0 != self.profiles {
            return false;
        }
        let Some(active) = &self.profiles else {
            return super::set_active_setup_name(name);
        };
        DISPLAYD_SCHEMA
            .write_string(&crate::keys::setup_key(&active.hash, "friendly_name"), name)
            .is_ok()
    }

    pub fn commit(&mut self, output: Option<u64>, change: Change) -> u32 {
        // IPC can arrive before the queued hotplug notification.
        let (current, primary) = connected();
        if self.retry || self.index_conflict || current != self.profiles {
            return 1;
        }
        let Some(profile) = &self.profiles else {
            return change.apply_and_save(output);
        };
        let Some(fields) =
            profile.edit(output, &change.fields, primary.filter(|_| self.first_save))
        else {
            return 1;
        };
        let Ok(mut client) = ConfClient::connect("displayd") else {
            return u32::MAX;
        };
        let mut proposed = self.values.fields.clone();
        proposed.retain(|(key, _)| change.get(key).is_none());
        proposed.extend(change.fields.iter().cloned());
        let proposed = Change {
            fields: proposed,
            projected: true,
        };
        let status = apply_layout(&proposed, Some(&change));
        if status != 0 {
            return status;
        }
        let updates: Vec<_> = fields
            .into_iter()
            .map(|(key, v)| (DISPLAYD_SCHEMA.full_path(&key), v))
            .collect();
        if client.set_all(RegistryScope::System, &updates).is_err() {
            return u32::MAX;
        }
        self.first_save = false;
        self.values = proposed;
        0
    }
}
