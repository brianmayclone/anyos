// SPDX-License-Identifier: MIT
/// Intel: per-core digital temperature sensor status.
const IA32_THERM_STATUS: u32 = 0x19C;
/// Intel: package-level digital temperature sensor status.
const IA32_PACKAGE_THERM_STATUS: u32 = 0x1B1;
/// Intel: MSR_TEMPERATURE_TARGET — Tjmax in bits [23:16].
const MSR_TEMPERATURE_TARGET: u32 = 0x1A2;
/// Caller has checked the DTS and, for 0x1b1, package thermal feature bits.
fn read_dts(msr: u32, read_msr: &impl Fn(u32) -> u64) -> Option<i32> {
    let limit = ((read_msr(MSR_TEMPERATURE_TARGET) >> 16) & 255) as i32;
    let status = read_msr(msr);
    if limit == 0 || limit == 255 || status & (1 << 31) == 0 || status == u64::MAX {
        return None;
    }
    Some((limit - ((status >> 16) & 127) as i32) * 10)
}

// Core 2 can advertise DTS without a usable temperature target.
// Exclude pre-Nehalem models and early Atom processors.
pub fn supported(signature: u32, ecx: u32, features: u32) -> bool {
    let family = (signature >> 8) & 15;
    let model = ((signature >> 12) & 0xf0) | ((signature >> 4) & 15);
    family == 6
        && model >= 0x1a
        && !matches!(model, 0x1c | 0x1d | 0x26 | 0x27 | 0x35 | 0x36)
        && ecx & (1 << 31) == 0
        && features & 1 != 0
}

/// Never substitute the current core's reading for a package-only monitor.
pub fn temperature(features: u32, package_only: bool, read: impl Fn(u32) -> u64) -> Option<i32> {
    if features & 1 == 0 {
        return None;
    }
    if features & (1 << 6) != 0 {
        if let Some(value) = read_dts(IA32_PACKAGE_THERM_STATUS, &read) {
            return Some(value);
        }
    }
    if package_only {
        return None;
    }
    read_dts(IA32_THERM_STATUS, &read)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unsupported_sensors_do_not_read_msrs() {
        assert!(supported(0xb06a2, 0, 65));
        assert!(!supported(0xb06a2, 1 << 31, 65));
        assert!(!supported(0x10676, 0, 1));
        assert!(!supported(0x106d1, 0, 1));
        for (features, package_only) in [(0, false), (64, true), (1, true)] {
            assert_eq!(temperature(features, package_only, |_| panic!()), None);
        }
    }
    #[test]
    fn core_only_and_invalid_package_fallback() {
        for features in [1, 65] {
            let value = temperature(features, false, |msr| match msr {
                MSR_TEMPERATURE_TARGET => 100 << 16,
                IA32_PACKAGE_THERM_STATUS if features == 65 => 0,
                IA32_THERM_STATUS => 0x8032_0000,
                _ => panic!(),
            });
            assert_eq!(value, Some(500));
        }
    }
    #[test]
    fn package_monitor_requires_real_target_and_valid_package() {
        for (target, status, expected) in [
            (100, 0x8028_0000, Some(600)),
            (100, 0, None),
            (100, u64::MAX, None),
            (0, 0x8028_0000, None),
            (255, 0x8028_0000, None),
        ] {
            let value = temperature(65, true, |msr| match msr {
                MSR_TEMPERATURE_TARGET => target << 16,
                IA32_PACKAGE_THERM_STATUS => status,
                _ => panic!(),
            });
            assert_eq!(value, expected);
        }
    }
}
