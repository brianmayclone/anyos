//! Settings of the kernel. init applies them at every start, settingsctl when
//! one of them changes.
use crate::{
    default_bool, default_int, default_string, manifest, migration_bool, RegistryManifest, RegistryScope, ServiceSchema,
};

pub const SWAP_PATH: &str = "/swap";
pub const SWAP_SIZE_MB: i64 = 256;
/// Whether earlier contents of files are kept, see `docs/filesystem-versions.md`
pub const VERSIONS: &str = "versions/enabled";

const MANIFEST: RegistryManifest<'static> = manifest(
    "kernel",
    RegistryScope::System,
    2,
    &["swap", "versions"],
    &[
        default_bool("swap/enabled", true),
        default_string("swap/path", SWAP_PATH),
        default_int("swap/size_mb", SWAP_SIZE_MB),
        default_bool(VERSIONS, true),
        default_int("versions/merge_seconds", 60),
        default_int("versions/largest_file_mb", 1024),
    ],
    // Stored as off where version 1 ran, as nothing could change it yet.
    &[migration_bool(2, VERSIONS, true)],
);

pub const fn schema(client: &str) -> ServiceSchema<'_> {
    ServiceSchema::new(client, &MANIFEST)
}

/// The seconds that belong to one edit, and the bytes of the largest file with
/// versions.
pub fn version_limits(schema: &ServiceSchema<'_>) -> (u32, u64) {
    let number = |key, other, most| schema.read_i64(key).unwrap_or(other).clamp(0, most) as u64;
    let seconds = number("versions/merge_seconds", 60, 86_400) as u32;
    (seconds, number("versions/largest_file_mb", 1024, 1 << 20) << 20)
}
