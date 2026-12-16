//! displayd — Multi-monitor layout daemon for anyOS.
//!
//! Restore monitor profiles from confd, seeded by /System/etc/display.conf.
//! Live requests go through the same layout builder and kernel validation as
//! boot. Only commit accepted changes to the live and active setup keys.

#![no_std]
#![no_main]

mod protocol;
mod schema;

use anyos_std::{display, ipc, println, String, Vec};
use libconf_schema::{ConfClient, ConfValue, RegistryScope};
use schema::{
    compute_setup_hash, edid_hex, output_key, setup_key, setup_output_key, DISPLAYD_SCHEMA,
};

anyos_std::entry!(main);

const CHANNEL_NAME: &str = "displayd";

/// Broadcast event so subscribers know displayd is ready.
pub const EVT_DISPLAYD_READY: u32 = 0x7000;

fn main() {
    println!("[displayd] starting");

    // Register the confd schema (keys + defaults). Idempotent — re-runs
    // simply confirm the schema version. Has to come before any read,
    // otherwise the defaults would not be visible to first-time
    // queries.
    let _ = DISPLAYD_SCHEMA.register();

    // Register as the authoritative display-layout owner. Without this
    // SYS_DISPLAY_SET_LAYOUT rejects our calls (only the compositor
    // and a registered display owner are allowed to write layouts).
    // First-caller-wins; if some other process already grabbed the
    // slot we keep running but our set_layout calls will silently
    // fail — caller can recover by killing the squatter and restarting.
    let r = display::register_owner();
    if r == 0 {
        println!("[displayd] registered as display-layout owner");
    } else {
        println!("[displayd] WARNING — display-layout owner already registered (someone else got there first)");
    }

    // Apply any /System/etc/displayd-seed.conf the image build (e.g.
    // run.sh --displays 1280x720,1920x1080) left for us. Idempotent:
    // entries land in confd keyed by EDID hash on the first boot,
    // subsequent boots skip what's already there.
    apply_seed_file();

    // Compute the canonical setup hash from the connected monitors
    // and load the saved layout for that combination (or seed a fresh
    // one if this exact set has never been seen). Same set of
    // monitors at home and at the office produces the same hash and
    // therefore the same layout, automatically.
    activate_current_setup();

    // First-pass layout: read confd, derive a layout for the outputs
    // the kernel currently reports as connected. Single-output setups
    // already have a sane layout active (the kernel sets up output 0
    // itself at GPU init), so this only matters for N >= 2.
    apply_persisted_layout();

    let chan = ipc::evt_chan_create(CHANNEL_NAME);
    let sub = ipc::evt_chan_subscribe(chan, 0);

    ipc::evt_chan_emit(chan, &[EVT_DISPLAYD_READY, 0, 0, 0, 0]);
    println!("[displayd] ready (channel '{}')", CHANNEL_NAME);

    loop {
        // Wait for the next event with a generous timeout. The timeout
        // doubles as a hotplug-poll cadence — once SYS_DISPLAY_POLL_EVENT
        // is wired into a real virtio config-change ISR this can drop
        // to wait-forever, but for now polling once a second on idle is
        // cheap and correct.
        ipc::evt_chan_wait(chan, sub, 1000);

        // 1) Service IPC requests from clients.
        let mut evt = [0u32; 5];
        while ipc::evt_chan_poll(chan, sub, &mut evt) {
            let resp = protocol::handle_request(&evt);
            let requester_sub = evt[1];
            ipc::evt_chan_emit_to(chan, requester_sub, &resp);
        }

        // 2) Drain hotplug events from the kernel and react.
        //
        // Critical: don't call apply_persisted_layout from
        // LayoutApplied handlers. apply_persisted_layout itself
        // emits SYS_DISPLAY_SET_LAYOUT which produces a fresh
        // LayoutApplied event the next poll round — feeding back
        // through here would be an infinite write loop and crashes
        // confd within seconds. Only HotplugChanged means "the
        // physical situation changed, re-evaluate the setup".
        loop {
            let ev = display::poll_event();
            match ev {
                display::DisplayEvent::None => break,
                display::DisplayEvent::HotplugChanged => {
                    println!("[displayd] hotplug — re-evaluating setup hash");
                    activate_current_setup();
                    apply_persisted_layout();
                    ipc::evt_chan_emit(chan, &[protocol::EVT_LAYOUT_CHANGED, 0, 0, 0, 0]);
                }
                display::DisplayEvent::PreferredModeChanged { output } => {
                    println!(
                        "[displayd] preferred mode changed for output {}",
                        output
                    );
                    // Mode-change is host-driven (vdagent monitors-config
                    // resize, EDID refresh) — re-derive layout once.
                    apply_persisted_layout();
                    ipc::evt_chan_emit(chan, &[protocol::EVT_LAYOUT_CHANGED, 0, 0, 0, 0]);
                }
                display::DisplayEvent::LayoutApplied { .. } => {
                    // Confirmation that *some* layout was applied
                    // (could be ours, could be the compositor's
                    // boot-time setup). Notify subscribers so the
                    // GUI can refresh, but DO NOT re-apply — that
                    // would be an infinite loop.
                    ipc::evt_chan_emit(chan, &[protocol::EVT_LAYOUT_CHANGED, 0, 0, 0, 0]);
                }
            }
        }
    }
}

// ── Auto-keyed monitor setups ───────────────────────────────────────
//
// The display layout is keyed by a hash of the currently connected
// EDID set. Same set of monitors → same hash → same layout, plug-and-
// play. There is no manual "save profile" step: any change made
// through CMD_SET_OUTPUT_CONFIG is written under the active setup
// hash, so re-connecting that exact monitor combination later
// restores the layout automatically.
//
// A different combination (a third monitor plugged in, the dock
// removed) produces a different hash and therefore lives in its own
// slot — the previous setup's layout stays intact.

const SETUP_OUTPUT_KEYS: &[&str] = &[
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

/// EDID hashes of currently connected outputs, in stable order.
fn connected_edid_hashes() -> alloc::vec::Vec<u64> {
    display::list(16)
        .into_iter()
        .filter(|i| i.is_connected() && i.edid_hash != 0)
        .map(|i| i.edid_hash)
        .collect()
}

/// Setup hash for the current connected set. Returns "" when no
/// monitors are connected (boot-without-displays guard).
fn current_setup_hash() -> alloc::string::String {
    compute_setup_hash(&connected_edid_hashes())
}

/// Activate the layout for the current EDID set. If a saved entry
/// for this hash exists, copy its per-output values onto the live
/// `config/output/<edid>/*` keys; otherwise seed a fresh entry from
/// whatever's already in the live config (effectively a snapshot of
/// the kernel-derived defaults). Updates `config/active_setup`.
pub(crate) fn activate_current_setup() {
    let connected = connected_edid_hashes();
    if connected.is_empty() {
        return;
    }
    let hash = compute_setup_hash(&connected);
    println!(
        "[displayd] active setup: {} ({} monitor(s))",
        hash,
        connected.len()
    );
    let _ = DISPLAYD_SCHEMA.write_string("config/active_setup", &hash);

    // Ensure the EDID list is recorded — used for verification and as
    // a stable index when iterating saved setups.
    let edid_list: alloc::string::String = connected
        .iter()
        .map(|&h| edid_hex(h))
        .collect::<alloc::vec::Vec<_>>()
        .join(",");
    let _ = DISPLAYD_SCHEMA.write_string(&setup_key(&hash, "edids"), &edid_list);

    // Determine direction: load saved values if the setup has any
    // mode_w entries; otherwise seed it from the live config.
    let probe = SETUP_OUTPUT_KEYS.iter().any(|k| {
        connected
            .iter()
            .any(|h| {
                DISPLAYD_SCHEMA
                    .read_i64(&setup_output_key(&hash, &edid_hex(*h), k))
                    .is_some()
                    || DISPLAYD_SCHEMA
                        .read_bool(&setup_output_key(&hash, &edid_hex(*h), k))
                        .is_some()
                    || DISPLAYD_SCHEMA
                        .read_string(&setup_output_key(&hash, &edid_hex(*h), k))
                        .is_some()
            })
    });

    for h in &connected {
        let hex = edid_hex(*h);
        for k in SETUP_OUTPUT_KEYS {
            let setup_path = setup_output_key(&hash, &hex, k);
            let live_path = output_key(&hex, k);
            if probe {
                // Saved setup → load it onto the live keys.
                if let Some(v) = DISPLAYD_SCHEMA.read_i64(&setup_path) {
                    let _ = DISPLAYD_SCHEMA.write_i64(&live_path, v);
                } else if let Some(v) = DISPLAYD_SCHEMA.read_bool(&setup_path) {
                    let _ = DISPLAYD_SCHEMA.write_bool(&live_path, v);
                } else if let Some(v) = DISPLAYD_SCHEMA.read_string(&setup_path) {
                    let _ = DISPLAYD_SCHEMA.write_string(&live_path, &v);
                }
            } else {
                // Fresh setup → snapshot the live value into the
                // setup so the next layout edit has somewhere to
                // accumulate.
                if let Some(v) = DISPLAYD_SCHEMA.read_i64(&live_path) {
                    let _ = DISPLAYD_SCHEMA.write_i64(&setup_path, v);
                } else if let Some(v) = DISPLAYD_SCHEMA.read_bool(&live_path) {
                    let _ = DISPLAYD_SCHEMA.write_bool(&setup_path, v);
                } else if let Some(v) = DISPLAYD_SCHEMA.read_string(&live_path) {
                    let _ = DISPLAYD_SCHEMA.write_string(&setup_path, &v);
                }
            }
        }
    }
}

/// One pending change, with keys relative to the displayd namespace.
/// Read through the pending values while building the proposed layout.
#[derive(Default)]
struct Change(Vec<(String, ConfValue)>);

impl Change {
    fn get(&self, key: &str) -> Option<&ConfValue> {
        self.0.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    fn read_bool(&self, key: &str) -> Option<bool> {
        match self.get(key) {
            Some(ConfValue::Bool(v)) => Some(*v),
            _ => DISPLAYD_SCHEMA.read_bool(key),
        }
    }

    fn read_i64(&self, key: &str) -> Option<i64> {
        match self.get(key) {
            Some(ConfValue::Int(v)) => Some(*v),
            _ => DISPLAYD_SCHEMA.read_i64(key),
        }
    }

    fn read_string(&self, key: &str) -> Option<String> {
        match self.get(key) {
            Some(ConfValue::String(v)) => Some(v.clone()),
            _ => DISPLAYD_SCHEMA.read_string(key),
        }
    }

    /// Keep a single connection for the entire edit. The confd backend
    /// makes each SET durable, so avoid rewriting unchanged values.
    fn apply_and_save(&self, output: Option<u64>) -> u32 {
        let Ok(mut client) = ConfClient::connect("displayd") else {
            return u32::MAX;
        };
        let status = apply_layout(self);
        if status != 0 {
            return status;
        }
        let setup = DISPLAYD_SCHEMA.read_string("config/active_setup").unwrap_or_default();
        let scope = RegistryScope::System;
        let mut folders = Vec::new();
        if let Some(hash) = output {
            let hex = edid_hex(hash);
            folders.push(output_key(&hex, ""));
            if !setup.is_empty() {
                folders.push(setup_output_key(&setup, &hex, ""));
            }
        } else {
            folders.push(String::from("config/global/"));
        }
        for folder in folders {
            let prefix = DISPLAYD_SCHEMA.full_path(folder.trim_end_matches('/'));
            let current = client.list(scope, &prefix).unwrap_or_default();
            for (key, value) in &self.0 {
                let field = key.rsplit('/').next().unwrap_or_default();
                let path = DISPLAYD_SCHEMA.full_path(&alloc::format!("{}{}", folder, field));
                if current.iter().any(|i| i.path == path && i.value.as_ref() == Some(value)) {
                    continue;
                }
                if client.set(scope, &path, value.clone()).is_err() {
                    return u32::MAX;
                }
            }
        }
        0
    }
}

/// Set a friendly name ("home", "office", …) for the *current* setup
/// hash. Lives at `config/setups/<hash>/friendly_name`. Optional:
/// purely cosmetic, the GUI shows it as a label in the title bar.
pub(crate) fn set_active_setup_name(name: &str) -> bool {
    let hash = current_setup_hash();
    if hash.is_empty() {
        return false;
    }
    let _ = DISPLAYD_SCHEMA.write_string(&setup_key(&hash, "friendly_name"), name);
    true
}

/// Read `/System/etc/displayd-seed.conf` (if present) and write any
/// `output <id> mode <w> <h>` lines into the confd entries for the
/// matching connected output's EDID hash. The seed is build-image
/// data shipped by `run.sh --displays …`; once the corresponding
/// confd entry exists subsequent boots ignore the seed for that
/// output (so a user who later changes the resolution in the GUI
/// doesn't get overwritten on every reboot).
fn apply_seed_file() {
    use crate::schema::{edid_hex, output_key, DISPLAYD_SCHEMA};
    let path = "/System/etc/displayd-seed.conf";
    let fd = anyos_std::fs::open(path, 0);
    if fd == u32::MAX {
        return;
    }
    let mut buf = [0u8; 4096];
    let n = anyos_std::fs::read(fd, &mut buf);
    anyos_std::fs::close(fd);
    if n == 0 || n == u32::MAX {
        return;
    }
    let text = match core::str::from_utf8(&buf[..n as usize]) {
        Ok(s) => s,
        Err(_) => return,
    };
    let infos = display::list(16);
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        // Format: "output <id> mode <w> <h>"
        let mut parts = line.split_ascii_whitespace();
        if parts.next() != Some("output") {
            continue;
        }
        let id_str = parts.next().unwrap_or("");
        let id: u32 = match id_str.parse() {
            Ok(v) => v,
            Err(_) => continue,
        };
        if parts.next() != Some("mode") {
            continue;
        }
        let w: u32 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
        let h: u32 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
        if w == 0 || h == 0 {
            continue;
        }
        let info = match infos.iter().find(|i| i.id == id && i.is_connected()) {
            Some(i) => i,
            None => continue,
        };
        if info.edid_hash == 0 {
            continue;
        }
        let hex = edid_hex(info.edid_hash);
        // Only write if not yet present, so the user's later GUI edits
        // win over the build-time seed on subsequent boots.
        if DISPLAYD_SCHEMA
            .read_i64(&output_key(&hex, "mode_w"))
            .is_none()
        {
            let _ = DISPLAYD_SCHEMA.write_i64(&output_key(&hex, "mode_w"), w as i64);
            let _ = DISPLAYD_SCHEMA.write_i64(&output_key(&hex, "mode_h"), h as i64);
            println!(
                "[displayd] seeded output {} (edid={}) mode {}x{}",
                id, hex, w, h
            );
        }
    }
}

/// Look up the persisted rotation (0..=3) for an output identified by
/// EDID hash. 0 = native landscape, 1 = 90° CCW (portrait),
/// 2 = 180° (landscape flipped), 3 = 270° (portrait flipped). Default
/// 0 when no setting is present.
fn rotation_for_output(change: &Change, edid_hash: u64) -> u32 {
    if edid_hash == 0 {
        return 0;
    }
    let hex = edid_hex(edid_hash);
    let v = change.read_i64(&output_key(&hex, "orientation"))
        .unwrap_or(0);
    if !(0..=3).contains(&v) {
        0
    } else {
        v as u32
    }
}

/// A virtual output may support larger modes than its preferred size.
/// Keep only complete width/height pairs supported by every connector.
fn choose_global_mirror_mode(
    infos: &[display::DisplayInfo],
    preferred: (u32, u32),
) -> Option<(u32, u32)> {
    let mut lists = infos.iter().filter(|o| o.is_connected()).map(|o| display::modes(o.id));
    let mut common = lists.next()?;
    for modes in lists {
        common.retain(|pair| modes.contains(pair));
    }
    if common.contains(&preferred) {
        return Some(preferred);
    }
    common.into_iter().max_by_key(|&(w, h)| u64::from(w) * u64::from(h))
}

/// Apply the layout derived from confd if any, falling back to a sane
/// default ("primary at 0,0, secondaries stacked to the right at
/// preferred mode") for outputs we have no saved entry for.
///
/// Persistence layer is now confd (`services/displayd/config/...`).
/// A fresh boot with no entries still works — the per-output queries
/// just return None and we use the kernel's reported preferred mode.
pub(crate) fn apply_persisted_layout() -> u32 {
    apply_layout(&Change::default())
}

fn apply_layout(change: &Change) -> u32 {
    use anyos_std::display::LayoutEntry;
    let infos = display::list(16);
    if infos.is_empty() {
        return 1;
    }

    // Globals.
    let mirror_mode = change
        .read_bool("config/global/mirror_mode")
        .unwrap_or(false);
    let primary_hash_pref = change
        .read_string("config/global/primary_edid_hash")
        .unwrap_or_default();

    // Pick the source output for mirror mode (or the first connected
    // when no preference exists). For extended mode the primary
    // determines who owns (0, 0) in the virtual desktop.
    let mut primary_idx: Option<usize> = None;
    if !primary_hash_pref.is_empty() {
        for (i, info) in infos.iter().enumerate() {
            if info.is_connected() && edid_hex(info.edid_hash) == primary_hash_pref {
                primary_idx = Some(i);
                break;
            }
        }
    }
    if primary_idx.is_none() {
        for (i, info) in infos.iter().enumerate() {
            if info.is_connected() {
                primary_idx = Some(i);
                break;
            }
        }
    }
    let Some(primary_idx) = primary_idx else {
        println!("[displayd] no connected outputs — skipping layout apply");
        return 1;
    };

    let mut entries: anyos_std::Vec<LayoutEntry> = anyos_std::Vec::with_capacity(infos.len());
    let mut next_x: i32;

    // Helper: read per-output config, fall back to kernel-reported values.
    let resolve = |info: &display::DisplayInfo| -> Option<(u32, u32, u32, u16, bool)> {
        let hex = edid_hex(info.edid_hash);
        // enabled?
        let enabled = change
            .read_bool(&output_key(&hex, "enabled"))
            .unwrap_or(true);
        if !enabled {
            return None;
        }
        let mut w = change
            .read_i64(&output_key(&hex, "mode_w"))
            .filter(|&v| v > 0)
            .map(|v| v as u32)
            .or_else(|| {
                if info.current_w > 0 {
                    Some(info.current_w)
                } else if info.preferred_w > 0 {
                    Some(info.preferred_w)
                } else {
                    None
                }
            })?;
        let mut h = change
            .read_i64(&output_key(&hex, "mode_h"))
            .filter(|&v| v > 0)
            .map(|v| v as u32)
            .or_else(|| {
                if info.current_h > 0 {
                    Some(info.current_h)
                } else if info.preferred_h > 0 {
                    Some(info.preferred_h)
                } else {
                    None
                }
            })?;
        // The stored mode can become unavailable if VM graphics memory
        // shrinks. Keep the current scanout and still restore its scale.
        let modes = display::modes(info.id);
        if change.get(&output_key(&hex, "mode_w")).is_none()
            && !modes.is_empty() && !modes.contains(&(w, h))
        {
            (w, h) = [(info.current_w, info.current_h), (info.preferred_w, info.preferred_h)]
                .into_iter()
                .find(|pair| modes.contains(pair))
                .unwrap_or(modes[0]);
        }
        let refresh = change
            .read_i64(&output_key(&hex, "mode_refresh_mhz"))
            .filter(|&v| v > 0)
            .map(|v| v as u32)
            .unwrap_or(if info.refresh_mhz > 0 {
                info.refresh_mhz
            } else {
                60_000
            });
        let scale = change
            .read_i64(&output_key(&hex, "scale_percent"))
            .filter(|&v| (100..=300).contains(&v))
            .map(|v| ((v as u16 + 12) / 25) * 25)
            .unwrap_or(100);
        // The mode itself (w,h) stays at the panel's native landscape
        // resolution — that's what the hardware scanout always produces.
        // The rotation is encoded in LayoutEntry.flags and applied by
        // the compositor when blitting; the kernel sees virtual_w/h
        // already swapped for layout purposes.
        Some((w, h, refresh, scale, true))
    };

    if mirror_mode {
        // Mirror: every connected output mirrors the primary. Source
        // owns its own framebuffer; everyone else points to it via
        // mirror_of.
        let primary = &infos[primary_idx];
        let (mut pw, mut ph, prefresh, pscale, _) = match resolve(primary) {
            Some(v) => v,
            None => return 1,
        };
        let Some(mode) = choose_global_mirror_mode(&infos, (pw, ph)) else {
            return 5; // LayoutError::ModeUnsupported
        };
        (pw, ph) = mode;
        let prot = rotation_for_output(change, primary.edid_hash);
        let mut e = LayoutEntry::primary(primary.id, 0, 0, pw, ph);
        e.mode_refresh_mhz = prefresh;
        e.scale = pscale as u32;
        e.flags = LayoutEntry::flags_with_rotation(e.flags, prot);
        entries.push(e);
        for info in &infos {
            if info.id == primary.id || !info.is_connected() {
                continue;
            }
            // Even mirrors need an entry so the kernel knows about them.
            // Mirrors share the source's rotation: a single framebuffer
            // resource backs both, so independent rotations would mean
            // a different pixel layout per output.
            let mut e = LayoutEntry::secondary(info.id, 0, 0, pw, ph);
            e.mode_refresh_mhz = prefresh;
            e.scale = pscale as u32;
            e.mirror_of = primary.id;
            e.flags = LayoutEntry::flags_with_rotation(e.flags, prot);
            entries.push(e);
        }
    } else {
        // Extended: primary at virtual (0, 0), other outputs stacked
        // according to either the per-output saved virtual_x/y or the
        // default attach side.
        let primary = &infos[primary_idx];
        let (pw, ph, prefresh, pscale, _) = match resolve(primary) {
            Some(v) => v,
            None => return 1,
        };
        let prot = rotation_for_output(change, primary.edid_hash);
        let mut e = LayoutEntry::primary(primary.id, 0, 0, pw, ph);
        e.mode_refresh_mhz = prefresh;
        e.scale = pscale as u32;
        e.flags = LayoutEntry::flags_with_rotation(e.flags, prot);
        entries.push(e);
        // Stack the next output to the right of the primary's logical
        // (rotated) width — rotated outputs occupy fewer horizontal
        // pixels in virtual desktop coordinates.
        let primary_logical_w = if LayoutEntry::rotation_swaps_dimensions(prot) {
            ph
        } else {
            pw
        };
        next_x = primary_logical_w as i32;

        for info in &infos {
            if info.id == primary.id || !info.is_connected() {
                continue;
            }
            let Some((w, h, refresh, scale, _)) = resolve(info) else {
                continue;
            };
            let hex = edid_hex(info.edid_hash);
            let saved_x = change.read_i64(&output_key(&hex, "virtual_x"));
            let saved_y = change.read_i64(&output_key(&hex, "virtual_y"));
            let (vx, vy) = match (saved_x, saved_y) {
                (Some(x), Some(y)) => (x as i32, y as i32),
                _ => {
                    // Default: stack to the right of the previous one.
                    let v = (next_x, 0);
                    next_x += w as i32;
                    v
                }
            };
            // mirror_of: an EDID hash that points at another connected
            // output. Resolve to that output's id. Mirror entries must
            // use the source mode; the kernel validator rejects mode
            // mismatches because a mirror shares one framebuffer resource.
            let mirror_of_hex = change
                .read_string(&output_key(&hex, "mirror_of"))
                .unwrap_or_default();
            let mut mirror_target_id = None;
            let mut mode_w = w;
            let mut mode_h = h;
            let mut mode_refresh = refresh;
            let mut mode_scale = scale;
            if !mirror_of_hex.is_empty() {
                if let Some(target) = infos
                    .iter()
                    .find(|o| o.is_connected() && edid_hex(o.edid_hash) == mirror_of_hex)
                {
                    if let Some((tw, th, tr, ts, _)) = resolve(target) {
                        mirror_target_id = Some(target.id);
                        mode_w = tw;
                        mode_h = th;
                        mode_refresh = tr;
                        mode_scale = ts;
                    }
                }
            }
            let mut e = LayoutEntry::secondary(info.id, vx, vy, mode_w, mode_h);
            e.mode_refresh_mhz = mode_refresh;
            e.scale = mode_scale as u32;
            // Mirrored outputs adopt the source's rotation (single
            // framebuffer); independent outputs use their own setting.
            let rot = if let Some(target_id) = mirror_target_id {
                e.mirror_of = target_id;
                infos
                    .iter()
                    .find(|o| o.id == target_id)
                    .map(|o| rotation_for_output(change, o.edid_hash))
                    .unwrap_or(0)
            } else {
                rotation_for_output(change, info.edid_hash)
            };
            e.flags = LayoutEntry::flags_with_rotation(e.flags, rot);
            // If we placed this output via the default "stack to the
            // right" path, advance next_x by its logical (rotated)
            // width so subsequent outputs land beside it without
            // overlapping.
            if saved_x.is_none() || saved_y.is_none() {
                let logical_w = if LayoutEntry::rotation_swaps_dimensions(rot) {
                    mode_h
                } else {
                    mode_w
                };
                // next_x was already advanced for the original w; correct
                // it to the rotated width.
                next_x = next_x - w as i32 + logical_w as i32;
            }
            entries.push(e);
        }
    }

    if entries.is_empty() {
        println!("[displayd] no enabled outputs — skipping layout apply");
        return 1;
    }

    let r = display::set_layout(&entries);
    if r == 0 {
        println!(
            "[displayd] applied layout with {} entries (mirror={})",
            entries.len(),
            mirror_mode
        );

        // The compositor publishes the committed scale after remapping
        // the display, then updates its work area and notifies clients.
    } else if r == u32::MAX {
        println!("[displayd] set_layout failed (hard error)");
    } else {
        println!("[displayd] set_layout rejected (LayoutError code {})", r);
    }
    r
}
