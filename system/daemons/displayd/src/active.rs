//! The daemon owns one live view. A hotplug changes its storage destination
//! without committing a transient layout to the registry.
use super::{apply_layout, display, Change, ConfClient, RegistryScope, DISPLAYD_SCHEMA};
use crate::profiles::Profiles;
use crate::{
    keys::{compute_setup_hash, edid_hex, setup_output_key},
    ConfValue,
};
use alloc::{string::String, vec::Vec};

type Port = (u32, u64, u64);
struct Preview {
    token: u32,
    start: u32,
    restore: Change,
    proposed: Change,
    updates: Vec<(String, ConfValue)>,
}

#[derive(Default)]
pub(crate) struct Active {
    ports: Vec<Port>,
    preview: Option<Preview>,
    failed_restore: Option<Change>,
    serial: u32,
    restoring: bool,
    profiles: Option<Profiles>,
    pub values: Change,
    pub retry: bool,
    index_conflict: bool,
    first_save: bool,
}

fn connected() -> (Vec<Port>, Option<u64>) {
    let list = display::list(16);
    let primary = list
        .iter()
        .find(|o| o.is_connected() && o.is_primary())
        .or_else(|| list.iter().find(|o| o.is_connected()))
        .map(|o| o.edid_hash);
    let mut ports: Vec<_> = list
        .into_iter()
        .filter(|o| o.is_connected() && o.edid_hash != 0)
        .map(|o| (o.id, o.edid_hash, o.original_edid_hash()))
        .collect();
    ports.sort_unstable();
    (ports, primary)
}

/// Missing mode fields normally inherit the current scanout. Capture it
/// before a trial so rollback cannot inherit the preview's resolution.
fn restore_view(values: &Change) -> Change {
    let mut restore = Change {
        fields: values.fields.clone(),
        projected: values.projected,
    };
    for info in display::list(16).iter().filter(|o| o.is_connected()) {
        let hex = edid_hex(info.edid_hash);
        for (field, n) in [
            ("mode_w", info.current_w),
            ("mode_h", info.current_h),
            ("mode_refresh_mhz", info.refresh_mhz),
        ] {
            if n > 0 {
                restore.fields.insert(
                    0,
                    (
                        crate::keys::output_key(&hex, field),
                        ConfValue::Int(n as i64),
                    ),
                );
            }
        }
        if info.is_primary() {
            restore.fields.insert(
                0,
                (
                    "config/global/primary_edid_hash".into(),
                    ConfValue::String(hex),
                ),
            );
        }
    }
    restore
}

impl Active {
    pub fn activate(&mut self, hotplug: bool) {
        self.load(connected().0, hotplug);
    }

    /// The compositor owns the kernel event queue. A client can reach us
    /// before its notification, so also reconcile on incoming requests.
    pub fn refresh(&mut self) -> Option<u32> {
        let ports = connected().0;
        if !self.retry && self.ports == ports {
            return None;
        }
        Some(self.switch(ports))
    }

    /// A disconnect and reconnect can leave the same ports and live keys.
    /// The compositor saw a change, so the trial no longer belongs to them.
    pub fn reconnect(&mut self) -> u32 {
        if let Some(trial) = self.preview.take() {
            self.rollback(trial.restore)
        } else if self.ports.is_empty() {
            0
        } else {
            self.apply()
        }
    }

    fn switch(&mut self, ports: Vec<Port>) -> u32 {
        self.load(ports, true);
        if self.ports.is_empty() && !self.retry {
            return 0;
        }
        let status = self.apply();
        // Legacy reads must fall through to the registry after rollback.
        if self.profiles.is_none() {
            self.values = Change::default();
        }
        status
    }

    fn rollback(&mut self, restore: Change) -> u32 {
        let ports = connected().0;
        if ports == self.ports {
            // Unsaved mode fields default to the current scanout, which is
            // still the trial if the kernel refuses this rollback.
            self.failed_restore = Some(restore);
            return self.apply();
        }
        self.restoring = true;
        self.values = restore;
        self.switch(ports)
    }

    fn load(&mut self, ports: Vec<Port>, hotplug: bool) {
        let restore = self
            .preview
            .take()
            .map(|trial| trial.restore)
            .or_else(|| self.failed_restore.take());
        if let Some(restore) = restore {
            // Keep the pre-trial scanout as a fallback for surviving ports,
            // including when a registry error delays the next activation.
            self.restoring = true;
            self.values = restore;
        }
        let old_ports = core::mem::replace(&mut self.ports, ports);
        if !self.ports.iter().any(|&(_, _, raw)| raw != 0) {
            self.retry = false;
            self.profiles = None;
            self.index_conflict = false;
            let old = core::mem::take(&mut self.values);
            super::activate_current_setup();
            if self.restoring {
                for port in &self.ports {
                    if !old_ports.contains(port) {
                        continue;
                    }
                    for field in ["mode_w", "mode_h", "mode_refresh_mhz"] {
                        let key = crate::keys::output_key(&edid_hex(port.1), field);
                        if !self.values.read_i64(&key).is_some_and(|n| n > 0) {
                            if let Some(value) = old.get(&key) {
                                self.values.fields.push((key, value.clone()));
                            }
                        }
                    }
                }
            }
            self.restoring = false;
            return;
        }
        let next = Profiles::new(self.ports.clone());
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
        if self.index_conflict {
            super::println!(
                "[displayd] setup {} has a conflicting EDID list, refusing writes",
                next.hash
            );
        }
        let mut values = next.load(previous, &self.values.fields, read);
        for &(_, live, _) in &self.ports {
            if !self.restoring || !next.same_panel(previous, live) {
                continue;
            }
            for field in ["mode_w", "mode_h", "mode_refresh_mhz"] {
                let key = crate::keys::output_key(&edid_hex(live), field);
                if values
                    .iter()
                    .any(|(path, v)| path == &key && matches!(v,ConfValue::Int(n) if *n>0))
                {
                    continue;
                }
                if let Some(ConfValue::Int(n)) = self.values.get(&key) {
                    values.retain(|(path, _)| path != &key);
                    values.push((key, ConfValue::Int(*n)));
                }
            }
        }
        let _ = DISPLAYD_SCHEMA.write_string("config/active_setup", &next.hash);
        self.restoring = false;
        self.profiles = Some(next);
        self.values = Change {
            fields: values,
            projected: true,
        };
    }

    pub fn apply(&mut self) -> u32 {
        if self.retry {
            return u32::MAX;
        }
        let status = apply_layout(self.failed_restore.as_ref().unwrap_or(&self.values), None);
        self.layout_result(status)
    }

    /// Any successful replacement supersedes the pending rollback.
    pub fn layout_result(&mut self, status: u32) -> u32 {
        if status == 0 {
            self.failed_restore = None;
        }
        status
    }

    pub fn includes(&self, key: u64) -> bool {
        !self.retry && self.ports.iter().any(|&(_, live, _)| live == key)
    }

    pub fn pending(&self) -> bool {
        self.preview.is_some()
    }

    pub fn name(&self, name: &str) -> bool {
        if self.retry || self.index_conflict || connected().0 != self.ports {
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
        if self.retry
            || self.index_conflict
            || self.pending()
            || current != self.ports
            || output.is_some_and(|key| !self.includes(key))
        {
            return 1;
        }
        let Some(profile) = &self.profiles else {
            return self.layout_result(change.apply_and_save(output));
        };
        let Some(fields) =
            profile.edit(output, &change.fields, primary.filter(|_| self.first_save))
        else {
            return 1;
        };
        let mut proposed = self.values.fields.clone();
        proposed.retain(|(key, _)| change.get(key).is_none());
        proposed.extend(change.fields.iter().cloned());
        let proposed = Change {
            fields: proposed,
            projected: true,
        };
        let restore = restore_view(&self.values);
        let status = apply_layout(&proposed, Some(&change));
        if status != 0 {
            return status;
        }
        let status = self.save(proposed, fields);
        if status != 0 {
            let original = self.failed_restore.take().unwrap_or(restore);
            self.rollback(original);
        }
        status
    }

    fn save(&mut self, proposed: Change, fields: Vec<(String, ConfValue)>) -> u32 {
        let Ok(mut client) = ConfClient::connect("displayd") else {
            return u32::MAX;
        };
        let updates: Vec<_> = fields
            .into_iter()
            .map(|(key, v)| (DISPLAYD_SCHEMA.full_path(&key), v))
            .collect();
        if connected().0 != self.ports {
            return 1;
        }
        if client.set_all(RegistryScope::System, &updates).is_err() {
            return u32::MAX;
        }
        self.failed_restore = None;
        self.first_save = false;
        if self.profiles.is_some() {
            self.values = proposed;
        }
        0
    }

    /// Stage a complete layout. The projected view remains the last
    /// confirmed one so hotplug never imports tentative settings.
    pub fn preview(&mut self, global: Change, outputs: Vec<(u64, Change)>) -> (u32, u32) {
        if self.retry
            || self.pending()
            || self.index_conflict
            || outputs.is_empty()
            || outputs.len() != self.ports.len()
            || self
                .ports
                .iter()
                .any(|&(_, live, _)| outputs.iter().filter(|(k, _)| *k == live).count() != 1)
        {
            return (1, 0);
        }
        let mut updates = Vec::new();
        if let Some(profile) = &self.profiles {
            let Some(fields) = profile.edit(None, &global.fields, None) else {
                return (1, 0);
            };
            updates = fields;
            for (key, change) in &outputs {
                let Some(fields) = profile.edit(Some(*key), &change.fields, None) else {
                    return (1, 0);
                };
                // Each edit includes the same setup index.
                for (path, v) in fields {
                    if !updates.iter().any(|(p, _)| *p == path) {
                        updates.push((path, v));
                    }
                }
            }
        } else {
            // Legacy kernels store globals once and outputs both live
            // and under the current setup, just like apply_and_save.
            let ids: Vec<_> = self.ports.iter().map(|p| p.1).collect();
            let hash = compute_setup_hash(&ids);
            updates.extend(global.fields.iter().cloned());
            for (key, change) in &outputs {
                for (path, v) in &change.fields {
                    updates.push((path.clone(), v.clone()));
                    let field = path.rsplit('/').next().unwrap_or_default();
                    updates.push((setup_output_key(&hash, &edid_hex(*key), field), v.clone()));
                }
            }
        }
        let mut proposed = global;
        proposed.projected = self.profiles.is_some();
        for (_, change) in outputs {
            proposed.fields.extend(change.fields);
        }
        let restore = restore_view(&self.values);
        if connected().0 != self.ports {
            return (1, 0);
        }
        let status = apply_layout(&proposed, Some(&proposed));
        if status != 0 {
            return (status, 0);
        }
        let restore = self.failed_restore.take().unwrap_or(restore);
        let start = super::now_ms();
        self.serial = if self.serial == 0 {
            start.max(1)
        } else {
            self.serial.wrapping_add(1).max(1)
        };
        let token = self.serial;
        self.preview = Some(Preview {
            token,
            start,
            restore,
            proposed,
            updates,
        });
        (0, token)
    }

    pub fn finish(&mut self, token: u32, keep: bool) -> u32 {
        if !self.preview.as_ref().is_some_and(|p| p.token == token) {
            return 1;
        }
        if self.refresh().is_some() {
            return 1;
        }
        let Some(p) = self.preview.take() else {
            return 1;
        };
        let result = if keep && super::now_ms().wrapping_sub(p.start) < 15000 {
            self.save(p.proposed, p.updates)
        } else {
            1
        };
        if result != 0 {
            let status = self.rollback(p.restore);
            if !keep {
                return status;
            }
        }
        result
    }

    pub fn expire(&mut self) {
        if let Some(p) = &self.preview {
            if super::now_ms().wrapping_sub(p.start) >= 15000 {
                self.finish(p.token, false);
            }
        }
    }
}
