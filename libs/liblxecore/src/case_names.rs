//! Files of a Linux root whose names differ only in letter case. The kernel
//! shows the stored names to Linux programs without their suffix, see
//! kernel/src/syscall/linux/case_names.rs.
use alloc::{string::String, vec::Vec};

const LIST: &str = "var/lib/lxe/case-names";

/// The directories below the root that contain such names.
pub(crate) struct CaseNames {
    dirs: Vec<String>,
    changed: bool,
}

pub(crate) fn stored(name: &str) -> String {
    let mut out = alloc::format!("{name}.~");
    let mut letters = name.bytes().filter(u8::is_ascii_alphabetic).peekable();
    while letters.peek().is_some() {
        let digit = (0..4).fold(0, |digit, _| {
            digit << 1 | letters.next().is_some_and(|b| b.is_ascii_uppercase()) as u32
        });
        out.push(char::from_digit(digit, 16).unwrap_or('0'));
    }
    out.push('~');
    out
}

impl CaseNames {
    fn parse(text: &str) -> Self {
        Self { dirs: text.lines().filter(|l| !l.is_empty()).map(String::from).collect(), changed: false }
    }

    #[cfg(not(feature = "host"))]
    pub(crate) fn load(rootfs: &str) -> Self {
        Self::parse(&crate::rootfs::read_text_file(&alloc::format!("{rootfs}/{LIST}")).unwrap_or_default())
    }

    /// The kernel has to know the directory before the first file is in it.
    #[cfg(not(feature = "host"))]
    pub(crate) fn save(&mut self, rootfs: &str) -> bool {
        if !self.changed {
            return true;
        }
        let text: String = self.dirs.iter().map(|dir| alloc::format!("{dir}\n")).collect();
        self.changed = false;
        crate::rootfs::write_bytes_atomic(&alloc::format!("{rootfs}/{LIST}"), text.as_bytes())
    }

    fn contains(&self, dir: &str) -> bool {
        self.dirs.iter().any(|d| d.eq_ignore_ascii_case(dir))
    }

    /// Where a file of the package is or belongs. `exists` gets paths below
    /// the root. `variant` asks for a stored name of its own.
    pub(crate) fn place(&mut self, rel: &str, variant: bool, exists: impl Fn(&str) -> bool) -> String {
        let mut path = String::new();
        let mut parts = rel.split('/').peekable();
        while let Some(part) = parts.next() {
            let last = parts.peek().is_none();
            let known = self.contains(&path);
            if last && variant && !known {
                self.dirs.push(path.clone());
                self.changed = true;
            }
            let parent = path.len();
            if parent != 0 {
                path.push('/');
            }
            let start = path.len();
            if known || (last && variant) {
                path.push_str(&stored(part));
                if (last && variant) || exists(&path) {
                    continue;
                }
                path.truncate(start);
            }
            path.push_str(part);
        }
        path
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stored_names_stay_distinct_when_case_is_folded() {
        assert_eq!(stored("xt_mark.h"), "xt_mark.h.~00~");
        assert_eq!(stored("xt_MARK.h"), "xt_MARK.h.~3c~");
        assert_eq!(stored("Sys"), "Sys.~8~");
        assert_eq!(stored("1.2"), "1.2.~~");
    }

    #[test]
    fn places_follow_existing_variants() {
        let mut names = CaseNames::parse("usr/lib/perl\n");
        let on_disk = |p: &str| p == "usr/lib/perl/sys.~0~";
        assert_eq!(names.place("usr/lib/perl/sys/ioctl.ph", false, on_disk), "usr/lib/perl/sys.~0~/ioctl.ph");
        assert_eq!(names.place("usr/lib/perl/Sys/Hostname.pm", false, on_disk), "usr/lib/perl/Sys/Hostname.pm");
        assert!(!names.changed);
        assert_eq!(names.place("usr/include/a.h", true, |_| false), "usr/include/a.h.~0~");
        assert!(names.changed && names.contains("USR/include"));
        assert_eq!(names.place("top", true, |_| false), "top.~0~");
    }
}
