// SPDX-License-Identifier: MIT
use alloc::{string::String, vec::Vec};

/// Match rule parsed from a driver's Info.conf.
enum DriverMatchRule {
    /// Match specific vendor:device ID pair.
    VendorDevice { vendor: u16, device: u16 },
    /// Match PCI class:subclass.
    Class {
        class: u8,
        subclass: u8,
        interface: Option<u8>,
    },
}

/// Parsed driver bundle info.
pub(super) struct DriverBundleInfo {
    pub(super) exec: String,
    pub(super) driver_type_str: String,
    required_abi: Option<u32>,
    pub(super) live: Option<bool>,
    match_rules: Vec<DriverMatchRule>,
}

/// Parse a driver's Info.conf from a .ddv bundle path.
pub(super) fn parse(text: &str) -> Option<DriverBundleInfo> {
    let mut exec: Option<String> = None;
    let mut dtype = String::new();
    let mut schema = None;
    let mut arch = None;
    let mut required_abi = None;
    let mut live = None;
    let mut matches = Vec::new();

    for line in text.split('\n') {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(idx) = line.find('=') {
            let key = line[..idx].trim();
            let val = line[idx + 1..].trim();
            if val.is_empty()
                && matches!(
                    key,
                    "exec" | "type" | "schema" | "arch" | "abi" | "match" | "match_class"
                )
            {
                return None;
            }

            match key {
                "schema" if schema.is_none() && matches!(val, "1" | "2") => schema = Some(val),
                "arch" if arch.is_none() && val == "x86_64" && cfg!(target_arch = "x86_64") => {
                    arch = Some(val)
                }
                "abi" if required_abi.is_none() => {
                    required_abi = Some(match val {
                        "1" | "1.0" => super::abi::KDRV_ABI_VERSION,
                        "2" | "2.0" => super::abi::ABI_V2,
                        _ => return None,
                    });
                }
                "exec" if exec.is_none() => exec = Some(String::from(val)),
                "schema" | "arch" | "abi" | "exec" => return None,
                "live" if live.is_none() && matches!(val, "0" | "1") => live = Some(val == "1"),
                "live" => return None,
                "type" => dtype = String::from(val),
                "match" => {
                    // Format: "VVVV:DDDD" (vendor:device in hex)
                    if let Some(colon) = val.find(':') {
                        let vendor = u16::from_str_radix(&val[..colon], 16).ok();
                        let device = u16::from_str_radix(&val[colon + 1..], 16).ok();
                        if let (Some(v), Some(d)) = (vendor, device) {
                            matches.push(DriverMatchRule::VendorDevice {
                                vendor: v,
                                device: d,
                            });
                        }
                    }
                }
                "match_class" => {
                    let mut parts = val.split(':');
                    let class = u8::from_str_radix(parts.next()?, 16).ok()?;
                    let subclass = u8::from_str_radix(parts.next()?, 16).ok()?;
                    let interface = match parts.next() {
                        Some(value) => Some(u8::from_str_radix(value, 16).ok()?),
                        None => None,
                    };
                    if parts.next().is_some() {
                        return None;
                    }
                    matches.push(DriverMatchRule::Class {
                        class,
                        subclass,
                        interface,
                    });
                }
                _ => {}
            }
        }
    }

    // A legacy manifest can defer ABI selection to the binary header.
    if schema == Some("2") && (arch.is_none() || required_abi.is_none()) {
        return None;
    }
    let exec_name = exec?;

    // Security: exec must be a plain filename — no path separators or ".."
    if exec_name == "." || exec_name.contains("..") || exec_name.contains(['/', '\\', '\0']) {
        return None;
    }

    if matches.is_empty() {
        return None; // No match rules → can't bind
    }

    Some(DriverBundleInfo {
        exec: exec_name,
        driver_type_str: dtype,
        required_abi,
        live,
        match_rules: matches,
    })
}

impl DriverBundleInfo {
    pub(super) fn accepts_image(&self, abi: u32) -> bool {
        self.required_abi.map_or(true, |required| required == abi)
    }

    /// Runtime activation is narrower than boot matching.
    pub(super) fn live_target(&self, id: (u16, u16)) -> bool {
        self.required_abi == Some(super::abi::ABI_V2)
            && matches!(self.match_rules.as_slice(),
                [DriverMatchRule::VendorDevice {vendor, device}] if (*vendor, *device) == id)
    }

    /// Specific IDs outrank interface triples, then generic class pairs.
    pub(super) fn rank(&self, id: (u16, u16), kind: (u8, u8, u8)) -> Option<u8> {
        self.match_rules
            .iter()
            .filter_map(|rule| match *rule {
                DriverMatchRule::VendorDevice { vendor, device } if id == (vendor, device) => {
                    Some(3)
                }
                DriverMatchRule::Class {
                    class,
                    subclass,
                    interface,
                } if (kind.0, kind.1) == (class, subclass)
                    && interface.is_none_or(|v| v == kind.2) =>
                {
                    Some(if interface.is_some() { 2 } else { 1 })
                }
                _ => None,
            })
            .max()
    }
}
