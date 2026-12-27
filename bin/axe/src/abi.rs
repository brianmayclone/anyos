//! APK names use the Android ABI. ART uses the instruction set name.
/// As they appear in an APK and in the name of a part.
pub const ABIS: [(&str, &str); 5] = [
    ("x86_64", "x86_64"),
    ("arm64-v8a", "arm64_v8a"),
    ("armeabi-v7a", "armeabi_v7a"),
    ("armeabi", "armeabi"),
    ("x86", "x86"),
];

#[cfg(target_arch = "aarch64")]
pub const RUNTIME: [&str; 3] = [
    "apex/com.android.runtime/bin/linker64",
    "system/lib64/libaxe.so",
    "apex/com.android.art/lib64/libart.so",
];

#[cfg(target_arch = "aarch64")]
pub const BOOT: [&str; 3] = ["arm64/boot.oat", "arm64/boot-framework.oat", "axe.jar"];
#[cfg(not(target_arch = "aarch64"))]
pub const BOOT: [&str; 3] = ["x86_64/boot.oat", "x86_64/boot-framework.oat", "axe.jar"];

pub fn split(part: &str) -> Option<&'static str> {
    let (_, kind) = part.rsplit_once("config.")?;
    ABIS.iter().find(|(_, name)| *name == kind).map(|(folder, _)| *folder)
}

pub fn belongs(name: &str, abi: &str) -> bool {
    name.strip_prefix("lib/").and_then(|n| n.strip_prefix(abi))
        .is_some_and(|n| n.starts_with('/') && n.ends_with(".so"))
}

/// Only the Intel host has a translator. Mirror the choice in launcher/enter.c.
pub fn select(
    native_arm: bool, [intel, arm]: [u64; 2], has: impl Fn(&str) -> bool,
) -> Result<Option<&'static str>, &'static str> {
    if native_arm {
        if has("arm64-v8a") {
            return Ok(Some("arm64-v8a"));
        }
        if has("x86_64") {
            return Err("This app needs an Intel processor.");
        }
    } else {
        let order = if arm / 4 > intel { ["arm64-v8a", "x86_64"] } else { ["x86_64", "arm64-v8a"] };
        if let Some(abi) = order.into_iter().find(|abi| has(abi)) {
            return Ok(Some(abi));
        }
    }
    if ABIS.iter().any(|(abi, _)| has(abi)) {
        return Err("This app is only made for 32-bit processors.");
    }
    Ok(None) // No native code.
}

/// Index slot: native or translated. No slot for an incompatible build.
pub fn catalog(native_arm: bool, supports: impl Fn(&str) -> bool) -> Option<bool> {
    if native_arm {
        supports("arm64-v8a").then_some(false)
    } else if supports("x86_64") {
        Some(false)
    } else {
        supports("arm64-v8a").then_some(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_and_libraries() {
        assert_eq!(split("feature.config.arm64_v8a"), Some("arm64-v8a"));
        assert_eq!(split("config.x86_64"), Some("x86_64"));
        assert_eq!(split("config.de"), None);
        assert!(belongs("lib/arm64-v8a/libapp.so", "arm64-v8a"));
        assert!(!belongs("lib/arm64-v8a2/libapp.so", "arm64-v8a"));
        assert!(!belongs("lib/x86_64/libapp.so", "arm64-v8a"));
    }

    #[test]
    fn dual_and_single_abi() {
        let both = |abi: &str| matches!(abi, "x86_64" | "arm64-v8a");
        assert_eq!(select(true, [500, 1], both), Ok(Some("arm64-v8a")));
        assert_eq!(select(false, [500, 1], both), Ok(Some("x86_64")));
        assert_eq!(select(false, [1, 500], both), Ok(Some("arm64-v8a")));
        assert!(select(true, [50, 0], |a| a == "x86_64").is_err());
        assert!(select(true, [0, 0], |a| a == "armeabi-v7a").is_err());
        assert_eq!(select(true, [0, 0], |_| false), Ok(None));
    }

    #[test]
    fn catalog_priority() {
        for arm in [true, false] {
            assert_eq!(catalog(arm, |_| true), Some(false));
            assert_eq!(catalog(arm, |a| a == "arm64-v8a"), Some(!arm));
            assert_eq!(catalog(arm, |a| a == "x86_64"), (!arm).then_some(false));
            assert_eq!(catalog(arm, |a| a == "x86"), None);
        }
    }

    #[cfg(target_arch = "aarch64")]
    #[test]
    fn art_and_runtime_paths() {
        assert_eq!(BOOT[0], "arm64/boot.oat");
        assert_eq!(BOOT[1], "arm64/boot-framework.oat");
        assert!(RUNTIME[0].ends_with("/linker64"));
        assert!(RUNTIME[1..].iter().all(|p| p.contains("/lib64/")));
    }
}
