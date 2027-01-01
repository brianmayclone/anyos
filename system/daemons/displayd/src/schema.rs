//! confd schema for the multi-monitor display configuration.
//!
//! Lives under `system/services/displayd/`. Two layers:
//!
//! `config/global/...`
//!   * `mirror_mode` (bool): when true, every output mirrors the
//!     primary instead of forming an extended desktop.
//!   * `primary_edid_hash` (string, hex): EDID-hash of the output
//!     that owns the menu bar / dock. Empty string falls back to
//!     output id 0.
//!
//! `config/output/<edid_hash>/...`   (one section per physically
//!                                    seen monitor, keyed by EDID
//!                                    hash so a re-plugged monitor
//!                                    keeps its settings)
//!   * `enabled`         (bool):    show this output at all
//!   * `orientation`     (int):     0 = landscape, 1 = portrait,
//!                                  2 = landscape-flipped, 3 = portrait-flipped
//!   * `mode_w`          (int):     pixel width
//!   * `mode_h`          (int):     pixel height
//!   * `mode_refresh_mhz`(int):     refresh in millihertz (60000 = 60 Hz)
//!   * `scale_percent`   (int):     100 = 1.0x, 200 = 2.0x, etc. Missing: from the pixel density
//!   * `fractional_scale`(bool):    enable non-integer scale steps
//!                                  (125, 150, 175). Off by default
//!                                  because it costs sharpness, same
//!                                  caveat GNOME shows the user.
//!   * `virtual_x`       (int):     position in virtual desktop
//!   * `virtual_y`       (int):
//!   * `mirror_of`       (string):  EDID hash of the source output
//!                                  if this output mirrors another
//!                                  one; empty for own framebuffer.
//!   * `friendly_name`   (string):  display-friendly name shown in
//!                                  the GUI (e.g. "Eingebaute Anzeige",
//!                                  "Eizo Nanao 27\"") — falls back
//!                                  to manufacturer + connector id.

use libconf_schema::{
    default_bool, default_int, default_string, manifest, RegistryScope, ServiceSchema,
};

pub(crate) use crate::keys::{compute_setup_hash, edid_hex, output_key, setup_key, setup_output_key};

/// Top-level globals that don't depend on a specific monitor.
///
/// Setups (auto-keyed). The display layout is keyed by a deterministic
/// hash of the currently connected EDID set, so plugging the same set
/// of monitors anywhere always restores the same layout — no manual
/// "save profile" step.
///
/// `config/setups/<setup_hash>/edids`            (comma-separated
///                                                 EDID hex list, used
///                                                 for verification)
/// `config/setups/<setup_hash>/friendly_name`    (optional, e.g. "home")
/// `config/setups/<setup_hash>/output/<edid>/...` (per-output config —
///                                                 same keys as the
///                                                 live `config/output/`)
/// `config/active_setup`                          (current setup hash,
///                                                 empty = no setup
///                                                 hash matched)
const DISPLAYD_DIRS: &[&str] = &[
    "config",
    "config/global",
    "config/output",
    "config/setups",
];

const DISPLAYD_DEFAULTS: &[libconf_schema::DefaultEntry<'static>] = &[
    // mirror vs. extended desktop
    default_bool("config/global/mirror_mode", false),
    // empty = "use output id 0 as primary"
    default_string("config/global/primary_edid_hash", ""),
    // Optional layout-policy hint for displayd's default-layout
    // synthesis: one of "right_of_primary" / "below_primary" /
    // "above_primary" / "left_of_primary". Used only when an
    // unknown EDID hash shows up (no per-output entry yet).
    default_string("config/global/default_attach_side", "right_of_primary"),
    // Currently-active setup hash (empty = no matching setup loaded
    // yet; the next CMD_SET_OUTPUT_CONFIG creates one). The hash
    // itself is canonical: 16 hex chars derived from the sorted EDID
    // hashes of the currently connected outputs.
    default_string("config/active_setup", ""),
];

const DISPLAYD_MIGRATIONS: &[libconf_schema::MigrationStep<'static>] = &[];

const DISPLAYD_MANIFEST: libconf_schema::RegistryManifest<'static> = manifest(
    "services/displayd",
    RegistryScope::System,
    1,
    DISPLAYD_DIRS,
    DISPLAYD_DEFAULTS,
    DISPLAYD_MIGRATIONS,
);

pub(crate) const DISPLAYD_SCHEMA: ServiceSchema<'static> =
    ServiceSchema::new("displayd", &DISPLAYD_MANIFEST);
