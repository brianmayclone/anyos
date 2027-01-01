//! Translate live settings keys to the keys of a cold enumeration of the
//! attached connectors. A running panel keeps its identity across hotplug.
use crate::keys::{
    compute_setup_hash, crc64_ecma, edid_hex, output_key, setup_key, setup_output_key,
};
use crate::ConfValue;
use alloc::{string::String, vec::Vec};

#[derive(Clone, Debug, PartialEq, Eq)]
struct Panel {
    port: u32,
    live: u64,
    raw: u64,
    stored: u64,
}

#[derive(Default, Debug, PartialEq, Eq)]
pub(crate) struct Profiles {
    panels: Vec<Panel>,
    pub hash: String,
}

type Fields = Vec<(String, ConfValue)>;

impl Profiles {
    pub fn new(mut connected: Vec<(u32, u64, u64)>) -> Self {
        connected.sort_by_key(|&(port, _, _)| port);
        let mut ids = Vec::new();
        let mut panels = Vec::new();
        for (port, live, raw) in connected {
            // Kernels without the extra information and virtual outputs
            // without EDID already supply their complete settings key.
            let raw = if raw == 0 { live } else { raw };
            let mut stored = raw;
            if ids.contains(&stored) {
                // Same wire identity as settings_key for a cold enumeration.
                let mut identity = [0; 12];
                identity[..8].copy_from_slice(&raw.to_le_bytes());
                identity[8..].copy_from_slice(&port.to_le_bytes());
                stored = crc64_ecma(&identity);
                while stored == 0 || ids.contains(&stored) {
                    stored = stored.wrapping_add(1);
                }
            }
            panels.push(Panel {
                port,
                live,
                raw,
                stored,
            });
            ids.push(stored);
        }
        Self {
            panels,
            hash: compute_setup_hash(&ids),
        }
    }

    pub fn stored(&self, live: u64) -> Option<u64> {
        self.panels
            .iter()
            .find(|p| p.live == live)
            .map(|p| p.stored)
    }

    pub fn live(&self, stored: u64) -> Option<u64> {
        self.panels
            .iter()
            .find(|p| p.stored == stored)
            .map(|p| p.live)
    }

    fn twins(&self, raw: u64) -> bool {
        self.panels.iter().filter(|p| p.raw == raw).count() > 1
    }

    pub fn same_panel(&self, previous: &Self, live: u64) -> bool {
        self.panels.iter().any(|p| {
            p.live == live
                && previous
                    .panels
                    .iter()
                    .any(|old| old.port == p.port && old.live == live && old.raw == p.raw)
        })
    }

    pub fn keep_running(&self, previous: &Self, live: u64) -> bool {
        self.panels.iter().any(|p| {
            p.live == live
                && !self.twins(p.raw)
                && previous.twins(p.raw)
                && self.same_panel(previous, live)
        })
    }

    fn index(&self) -> String {
        self.panels
            .iter()
            .map(|p| edid_hex(p.stored))
            .collect::<Vec<_>>()
            .join(",")
    }

    pub fn matches_index(&self, value: &ConfValue) -> bool {
        let ConfValue::String(list) = value else {
            return false;
        };
        let mut ids = list.split(',').collect::<Vec<_>>();
        ids.sort_unstable();
        let wanted = self.index();
        let mut canonical = wanted.split(',').collect::<Vec<_>>();
        canonical.sort_unstable();
        ids == canonical
    }

    fn reference(&self, value: &ConfValue, saving: bool) -> Option<ConfValue> {
        let ConfValue::String(text) = value else {
            return None;
        };
        if text.is_empty() {
            return Some(value.clone());
        }
        let id = u64::from_str_radix(text, 16).ok()?;
        let translated = if saving {
            self.stored(id)
        } else {
            self.live(id)
        }?;
        Some(ConfValue::String(edid_hex(translated)))
    }

    /// Build only the saved part of an explicit edit. Keep old global
    /// preferences as fallbacks so a single-panel edit cannot replace the
    /// primary or mirror preference of an existing pair.
    pub fn edit(
        &self,
        output: Option<u64>,
        changes: &Fields,
        first_primary: Option<u64>,
    ) -> Option<Fields> {
        if self.hash.is_empty() {
            return None;
        }
        let mut result = Vec::new();
        result.push((
            setup_key(&self.hash, "edids"),
            ConfValue::String(self.index()),
        ));
        // Creating the index makes legacy global references eligible on
        // reload. Pin the current primary in the same write as the first
        // output edit. A global edit already carries its own preference.
        if let (Some(_), Some(live)) = (output, first_primary) {
            result.push((
                setup_key(&self.hash, "primary_edid_hash"),
                ConfValue::String(edid_hex(self.stored(live)?)),
            ));
        }
        for (key, value) in changes {
            let field = key.rsplit('/').next()?;
            let path = match output {
                Some(live) => setup_output_key(&self.hash, &edid_hex(self.stored(live)?), field),
                None => setup_key(&self.hash, field),
            };
            let stored = match field {
                "primary_edid_hash" | "mirror_of" => self.reference(value, true)?,
                _ => value.clone(),
            };
            result.push((path, stored));
        }
        Some(result)
    }
}

impl Profiles {
    /// Load a live view without seeding or rewriting any saved combination.
    /// The caller supplies the previous view only for a hotplug event.
    pub fn load(
        &self,
        previous: &Self,
        running: &Fields,
        mut read: impl FnMut(&str) -> Option<ConfValue>,
    ) -> Fields {
        let mut values = Vec::new();
        if self.panels.is_empty() {
            return values;
        }
        let known = read(&setup_key(&self.hash, "edids")).is_some_and(|v| self.matches_index(&v));
        for p in &self.panels {
            let keep = self.keep_running(previous, p.live);
            let single = compute_setup_hash(&[p.raw]);
            let inherit = self.twins(p.raw)
                && match read(&setup_key(&single, "edids")) {
                    None => true,
                    Some(ConfValue::String(id)) => id == edid_hex(p.raw),
                    _ => false,
                };
            for &field in SETUP_OUTPUT_KEYS {
                let key = output_key(&edid_hex(p.live), field);
                let reference = field == "mirror_of";
                if keep && !reference {
                    if let Some(old) = running.iter().find(|(k, _)| k == &key) {
                        values.push(old.clone());
                    }
                    continue;
                }
                let saved = if known {
                    read(&setup_output_key(&self.hash, &edid_hex(p.stored), field))
                } else {
                    None
                };
                if reference {
                    let target = saved
                        .and_then(|v| self.reference(&v, false))
                        .filter(|v| *v != ConfValue::String(edid_hex(p.live)))
                        .unwrap_or_else(|| ConfValue::String(String::new()));
                    values.push((key, target));
                    continue;
                }
                let value = saved
                    .or_else(|| {
                        // A legacy or seeded second output may have its own
                        // live key even when the pair has no saved layout.
                        if p.stored != p.raw {
                            read(&output_key(&edid_hex(p.stored), field))
                        } else {
                            None
                        }
                    })
                    .or_else(|| {
                        if inherit {
                            read(&setup_output_key(&single, &edid_hex(p.raw), field))
                        } else {
                            None
                        }
                    })
                    .or_else(|| read(&output_key(&edid_hex(p.raw), field)));
                if let Some(v) = value {
                    values.push((key, v));
                }
            }
        }
        for field in ["primary_edid_hash", "mirror_mode"] {
            let key = alloc::format!("config/global/{}", field);
            let saved = if known {
                read(&setup_key(&self.hash, field))
            } else {
                None
            };
            let value = saved.or_else(|| read(&key));
            if field == "primary_edid_hash" {
                let primary = value
                    .and_then(|v| self.reference(&v, false))
                    .filter(|_| known || !self.panels.iter().any(|p| self.twins(p.raw)))
                    .unwrap_or_else(|| ConfValue::String(String::new()));
                values.push((key, primary));
            } else if let Some(v) = value {
                values.push((key, v));
            }
        }
        values
    }
}

pub(crate) const SETUP_OUTPUT_KEYS: &[&str] = &[
    "enabled",
    "orientation",
    "mode_w",
    "mode_h",
    "mode_refresh_mhz",
    "scale_percent",
    "fractional_scale",
    "virtual_x",
    "virtual_y",
    "mirror_of",
    "friendly_name",
];
