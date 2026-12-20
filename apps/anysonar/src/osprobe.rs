//! OS fingerprint collection: active SYN probes and passive SYN capture.
//!
//! Both only gather header features through the kernel (`net_config` ops
//! 25-27); `osfp.rs` turns them into a guess. The kernel enforces the
//! rights: a user may probe the local subnet at a low rate, passive capture
//! needs root. This module never tries to work around a refusal.

use crate::osfp::Syn;
use crate::util;
use anyos_std::net::{self, OsObs, OsProbeError};
use anyos_std::Vec;
use core::sync::atomic::{AtomicBool, Ordering};

/// Probe variants that offer MSS, window scale, SACK and timestamps in
/// different orders; replies show which option order the stack answers with.
const RICH_VARIANTS: [u8; 3] = [0, 1, 2];
/// Bare SYN, used when nothing is open: only the TTL of the RST counts.
const BARE_VARIANT: u8 = 3;
const PROBE_TIMEOUT_MS: u32 = 900;
const RETRIES: u32 = 6;

fn to_syn(o: &OsObs, offered: Option<u8>) -> Syn {
    Syn::new(o.ttl, o.ip_flags, o.ip_id, o.window, o.tcp_flags, o.options(), o.opt_len, offered)
}

/// One probe with patience for the kernel's rate limit. `None` when the
/// host stays silent, refuses, or the user asked us to stop.
fn probe(ip: [u8; 4], port: u16, variant: u8, run: &AtomicBool) -> Option<OsObs> {
    for _ in 0..RETRIES {
        if !run.load(Ordering::Relaxed) {
            return None;
        }
        match net::osfp_probe(&ip, port, variant, PROBE_TIMEOUT_MS) {
            Ok(o) => return Some(o),
            Err(OsProbeError::Throttled) => util::sleep(250),
            Err(_) => return None,
        }
    }
    None
}

/// Ports tried first: services that answer quickly and reliably.
const PREFERRED: [u16; 8] = [443, 80, 22, 445, 135, 8080, 53, 139];

/// Actively fingerprint one device. Same tier as the port scan: only for
/// hosts the caller may scan (own subnet, or anything for root).
pub fn active(ip: [u8; 4], open_ports: &[u16], run: &AtomicBool) -> Vec<Syn> {
    let mut out = Vec::new();
    if util::check_scan_target(&ip).is_err() {
        return out;
    }
    let port = PREFERRED
        .iter()
        .copied()
        .find(|p| open_ports.contains(p))
        .or_else(|| open_ports.first().copied());
    match port {
        Some(port) => {
            for v in RICH_VARIANTS {
                if let Some(o) = probe(ip, port, v, run) {
                    out.push(to_syn(&o, Some(v)));
                }
            }
        }
        None => {
            // Closed port: a RST still carries the TTL.
            if let Some(o) = probe(ip, 1, BARE_VARIANT, run) {
                out.push(to_syn(&o, Some(BARE_VARIANT)));
            }
        }
    }
    out
}

static PASSIVE_ON: AtomicBool = AtomicBool::new(false);

/// Start passive SYN capture. Root only; returns whether it is running.
pub fn passive_start() -> bool {
    if !util::is_root() {
        return false;
    }
    if net::osfp_passive_set(true) {
        PASSIVE_ON.store(true, Ordering::Relaxed);
    }
    PASSIVE_ON.load(Ordering::Relaxed)
}

pub fn passive_stop() {
    if PASSIVE_ON.swap(false, Ordering::Relaxed) {
        net::osfp_passive_set(false);
    }
}

pub fn passive_active() -> bool {
    PASSIVE_ON.load(Ordering::Relaxed)
}

/// Fetch and clear what the kernel saw since the last call.
pub fn passive_tick() -> Vec<([u8; 4], Syn)> {
    if !passive_active() {
        return Vec::new();
    }
    net::osfp_passive_read().iter().map(|o| (o.ip, to_syn(o, None))).collect()
}
