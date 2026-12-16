//! User preferences live in ConfD. Process names, selections and queries
//! never leave this session.
use libconf_schema::{default_int, manifest, RegistryScope, ServiceSchema};

pub const INTERVALS: [u32; 3] = [500, 1000, 2000];
const KEY: &str = "monitor/interval_ms";
const MANIFEST: libconf_schema::RegistryManifest<'static> = manifest(
    "profile/activity_monitor",
    RegistryScope::User,
    1,
    &["monitor"],
    &[default_int(KEY, 1000)],
    &[],
);

fn schema() -> ServiceSchema<'static> {
    ServiceSchema::new("activity_monitor", &MANIFEST)
}

pub fn load() -> usize {
    let conf = schema();
    let _ = conf.register();
    let ms = conf.read_i64(KEY).unwrap_or(1000);
    INTERVALS.iter().position(|&n| n as i64 == ms).unwrap_or(1)
}

pub fn save(ms: u32) -> bool {
    schema().write_i64(KEY, ms as i64).is_ok()
}
