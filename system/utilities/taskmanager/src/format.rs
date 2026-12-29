use alloc::format;
use alloc::string::String;
use anyos_std::i18n::t as tr;

/// Compact IEC units for cards and graphs. Never multiply a large raw
/// counter before reducing it to a whole and fractional part.
pub fn bytes(n: u64) -> String {
    let labels = ["B", "KiB", "MiB", "GiB", "TiB", "PiB", "EiB"];
    let mut unit = 1u64;
    let mut idx = 0;
    while n / unit >= 1024 && idx + 1 < labels.len() {
        unit *= 1024;
        idx += 1;
    }
    let whole = n / unit;
    if whole >= 100 || idx == 0 {
        format!("{} {}", whole, labels[idx])
    } else {
        format!("{} {}", anyos_std::i18n::decimal(whole * 10 + (n % unit) * 10 / unit), labels[idx])
    }
}
pub fn speed(n: u64) -> String {
    format!("{}/s", bytes(n))
}
pub fn percent(n: u32, d: u32) -> u32 {
    if d == 0 {
        return 0;
    }
    ((n as u64 * 100 + d as u64 / 2) / d as u64).min(100) as u32
}
pub fn pages(p: u32) -> String {
    bytes(p as u64 * 4096)
}
pub fn mhz(value: u32) -> String {
    if value == 0 {
        "—".into()
    } else {
        format!("{} MHz", value)
    }
}
pub fn state_name(state: u8) -> &'static str {
    match state {
        0 => tr("Ready"),
        1 => tr("Running"),
        2 => tr("Waiting"),
        3 => tr("Exited"),
        4 => tr("Stopped"),
        _ => tr("Unknown"),
    }
}

pub fn arch_name(arch: u8) -> &'static str {
    match arch {
        1 => "32",
        2 => "ARM",
        _ => "64",
    }
}

pub fn power_profile_name(profile: u32) -> &'static str {
    match profile {
        0 => tr("Power Saver"),
        2 => tr("Performance"),
        _ => tr("Balanced"),
    }
}

pub fn power_driver_name(driver: u32) -> &'static str {
    match driver {
        1 => "Intel HWP",
        2 => "Intel Legacy",
        3 => "AMD P-State",
        4 => "KVM Host",
        _ => tr("None"),
    }
}

pub fn fmt_power_features<'a>(buf: &'a mut [u8], bits: u32) -> &'a str {
    let mut p = 0usize;
    p = push_feature(buf, p, bits & 1 != 0, "HWP");
    p = push_feature(buf, p, bits & 2 != 0, "Turbo");
    p = push_feature(buf, p, bits & 4 != 0, "APERF");
    p = push_feature(buf, p, bits & 8 != 0, "Hypervisor");
    p = push_feature(buf, p, bits & 16 != 0, "Control");
    if p == 0 {
        buf[..4].copy_from_slice(b"None");
        p = 4;
    }
    core::str::from_utf8(&buf[..p]).unwrap_or("")
}

fn push_feature(buf: &mut [u8], mut p: usize, enabled: bool, label: &str) -> usize {
    if !enabled {
        return p;
    }
    if p > 0 {
        buf[p..p + 2].copy_from_slice(b", ");
        p += 2;
    }
    let b = label.as_bytes();
    buf[p..p + b.len()].copy_from_slice(b);
    p + b.len()
}
/// Rows to show in some lines, and how many are left out. If any are, the last
/// line has to say so.
pub fn fit(rows: usize, lines: i32) -> (usize, usize) {
    let lines = lines.max(0) as usize;
    let shown = if rows <= lines { rows } else { lines.saturating_sub(1) };
    (shown, rows - shown)
}
