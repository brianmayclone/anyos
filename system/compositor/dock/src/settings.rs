//! Dock settings: size, magnification, position.
use libconf_schema::{default_bool, default_int, manifest, RegistryScope, ServiceSchema};

/// Dock position constants.
pub const POS_BOTTOM: u32 = 0;
pub const POS_LEFT: u32 = 1;
pub const POS_RIGHT: u32 = 2;

/// Dock appearance and behavior settings.
#[derive(Clone, Copy)]
pub struct DockSettings {
    /// Icon size in pixels (20..=128).
    pub icon_size: u32,
    /// Whether the magnification (zoom) effect is enabled.
    pub magnification: bool,
    /// Maximum magnified icon size in pixels (must be > icon_size, max 128).
    pub mag_size: u32,
    /// Dock position: 0=bottom, 1=left, 2=right.
    pub position: u32,
    /// Whether the dock should slide out of view until the mouse reaches the edge zone.
    pub auto_hide: bool,
    /// Three or more instances of a program share one icon.
    pub group_instances: bool,
    /// Show the icon of the app launcher. The Windows key works without it.
    pub launcher: bool,
}

impl DockSettings {
    /// Default dock settings.
    pub fn default() -> Self {
        Self {
            icon_size: 48,
            magnification: true,
            mag_size: 80,
            position: POS_BOTTOM,
            auto_hide: false,
            group_instances: true,
            launcher: true,
        }
    }

    /// Clamp and validate all fields.
    pub fn validate(&mut self) {
        self.icon_size = self.icon_size.clamp(20, 128);
        let min_mag = self.icon_size + 1;
        if min_mag > 128 {
            // icon_size is already 128; magnification has no effect
            self.mag_size = 128;
        } else {
            self.mag_size = self.mag_size.clamp(min_mag, 128);
        }
        if self.position > POS_RIGHT {
            self.position = POS_BOTTOM;
        }
    }
}

const DOCK_SETTINGS_DEFAULTS: &[libconf_schema::DefaultEntry<'static>] = &[
    default_int("config/icon_size", 48),
    default_bool("config/magnification", true),
    default_int("config/mag_size", 80),
    default_int("config/position", 0),
    default_bool("config/auto_hide", false),
    default_bool("config/group_instances", true),
    default_bool("config/launcher", true),
];
const DOCK_SETTINGS_MIGRATIONS: &[libconf_schema::MigrationStep<'static>] = &[];
const DOCK_SETTINGS_MANIFEST: libconf_schema::RegistryManifest<'static> = manifest(
    "profile/dock_settings",
    RegistryScope::User,
    1,
    &["config"],
    DOCK_SETTINGS_DEFAULTS,
    DOCK_SETTINGS_MIGRATIONS,
);

pub fn schema(client: &'static str) -> ServiceSchema<'static> {
    ServiceSchema::new(client, &DOCK_SETTINGS_MANIFEST)
}

/// Both the dock and the settings app use the same schema and validation.
pub fn load_dock_settings(client: &'static str) -> DockSettings {
    let conf = schema(client);
    let _ = conf.register();
    let mut dock = DockSettings::default();
    let integer = |key: &str, fallback| conf.read_i64(key)
        .and_then(|v| u32::try_from(v).ok()).unwrap_or(fallback);
    dock.icon_size = integer("config/icon_size", dock.icon_size);
    dock.mag_size = integer("config/mag_size", dock.mag_size);
    dock.position = integer("config/position", dock.position);
    dock.auto_hide = conf.read_bool("config/auto_hide").unwrap_or(dock.auto_hide);
    dock.group_instances = conf.read_bool("config/group_instances").unwrap_or(dock.group_instances);
    dock.launcher = conf.read_bool("config/launcher").unwrap_or(dock.launcher);
    dock.magnification = conf.read_bool("config/magnification").unwrap_or(dock.magnification);
    dock.validate();
    dock
}
