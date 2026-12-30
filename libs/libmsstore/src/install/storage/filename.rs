// SPDX-License-Identifier: MIT
//! A readable basename for authorization prompts, never a path or arguments.
pub(super) fn choose(url: &str, msi: bool, limit: usize) -> &str {
    let (ext, fallback) = if msi {
        ("msi", "setup.msi")
    } else {
        ("exe", "setup.exe")
    };
    let Some(name) = crate::microsoft::https(url).and_then(|u| u.rsplit('/').next()) else {
        return fallback;
    };
    let Some((stem, suffix)) = name.rsplit_once('.') else {
        return fallback;
    };
    if name.len() > limit.min(96)
        || !suffix.eq_ignore_ascii_case(ext)
        || !stem
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphanumeric)
        || !stem
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_.+".contains(&c))
        || name.contains("..")
    {
        return fallback;
    }
    let base = stem.split('.').next().unwrap_or("").to_ascii_uppercase();
    if matches!(base.as_str(), "CON" | "NUL" | "PRN" | "AUX")
        || matches!(
            base.as_bytes(),
            [b'C', b'O', b'M', b'0'..=b'9'] | [b'L', b'P', b'T', b'0'..=b'9']
        )
        || stem
            .split('.')
            .skip(1)
            .any(|s| s.eq_ignore_ascii_case("exe") || s.eq_ignore_ascii_case("msi"))
    {
        return fallback;
    }
    name
}

pub(super) fn bound(native: &str, directory: &str, name: &str) -> bool {
    native.rsplit_once('/') == Some((directory, name))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_url_basename_or_fixed_name() {
        let url = "https://example.org/files/Tool-1.2_x64.MSI";
        assert_eq!(choose(url, true, 255), "Tool-1.2_x64.MSI");
        assert_eq!(choose(url, false, 255), "setup.exe");
        assert_eq!(choose(url, true, 12), "setup.msi");
        assert_eq!(
            choose("https://example.org/Tool++.exe", false, 255),
            "Tool++.exe"
        );
        for leaf in [
            "../other.exe",
            "-option.exe",
            "A%20B.exe",
            "a.exe?arg",
            "a.exe#x",
            "a\\b.exe",
            "A..B.exe",
            ".exe",
            "NUL.exe",
            "Com1.foo.exe",
            "lpt9.exe",
            "x.MSI.exe",
            "a -- b.exe",
            "x:alt.exe",
        ] {
            assert_eq!(
                choose(&alloc::format!("https://example.org/{leaf}"), false, 255),
                "setup.exe",
                "{leaf}"
            );
        }
    }

    #[test]
    fn cleanup_requires_original_directory_and_leaf() {
        assert!(bound("/a/b/file.exe", "/a/b", "file.exe"));
        for changed in [
            "/a/b2/file.exe",
            "/a/b/other.exe",
            "/a/b/../file.exe",
            "/a/b/file.exe.part",
        ] {
            assert!(!bound(changed, "/a/b", "file.exe"));
        }
    }
}
