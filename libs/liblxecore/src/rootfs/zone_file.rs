//! Names of time zones and zone files that consist of a rule only.

use alloc::{format, vec::Vec};

pub(crate) fn valid(zone: &str) -> bool {
    !zone.is_empty()
        && zone.split('/').all(|part| part.starts_with(|c: char| c.is_ascii_alphanumeric()))
        && zone.bytes().all(|b| b.is_ascii_alphanumeric() || b"/_+-".contains(&b))
}

/// A zone file that consists of the rule only.
pub(crate) fn tzif(rule: &str) -> Vec<u8> {
    let mut out = Vec::new();
    // The first block is for readers without support for rules: plain UTC.
    // glibc ignores the rule of a file without any change, so the second
    // block has one, long ago.
    for changes in [0u32, 1] {
        out.extend_from_slice(b"TZif2\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0");
        for count in [0, 0, 0, changes, 1, 4] {
            out.extend_from_slice(&count.to_be_bytes());
        }
        for _ in 0..changes {
            out.extend_from_slice(&(i32::MIN as i64).to_be_bytes());
            out.push(0);
        }
        out.extend_from_slice(b"\0\0\0\0\0\0UTC\0");
    }
    out.extend_from_slice(format!("\n{rule}\n").as_bytes());
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    #[test]
    fn libc_follows_the_rule() {
        let path = std::env::temp_dir().join(format!("lxe-zone-{}", std::process::id()));
        for (rule, seconds, expected) in [
            ("CET-1CEST,M3.5.0,M10.5.0/3", "1766577600", "13:00 +0100 CET"),
            ("CET-1CEST,M3.5.0,M10.5.0/3", "1782907200", "14:00 +0200 CEST"),
            ("<+0545>-5:45", "1766577600", "17:45 +0545 +0545"),
            ("UTC0", "1766577600", "12:00 +0000 UTC"),
        ] {
            std::fs::write(&path, tzif(rule)).unwrap();
            // Python asks the C library. `date` may bring rules of its own.
            let code = format!("import time; print(time.strftime('%H:%M %z %Z', time.localtime({seconds})))");
            let out = Command::new("python3").env("TZ", format!(":{}", path.display()))
                .args(["-I", "-c", &code]).output().unwrap();
            assert_eq!(String::from_utf8(out.stdout).unwrap().trim(), expected, "{rule}");
        }
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn only_names_of_zones_become_paths() {
        assert!(valid("Europe/Berlin") && valid("America/Argentina/Buenos_Aires") && valid("Etc/GMT+5"));
        assert!(!valid("") && !valid("../etc/passwd") && !valid("/etc") && !valid("Europe/") && !valid("a b"));
    }
}
