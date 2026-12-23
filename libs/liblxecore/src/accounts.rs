//! The standard accounts and groups of Debian.
//!
//! base-passwd supplies them as templates. Its setup program does not run in
//! the prepared system, and maintainer scripts expect the entries, for
//! example the group staff for /usr/local/share/fonts.
use alloc::string::String;

fn has(database: &str, index: usize, value: &str) -> bool {
    database.lines().any(|line| line.split(':').nth(index) == Some(value))
}

/// Entries of a template whose name and number are both still free, with the
/// password in the shadow file.
pub(crate) fn missing(template: &str, database: &str) -> String {
    let mut out = String::new();
    for line in template.lines() {
        let mut fields = line.splitn(4, ':');
        let (Some(name), Some("*"), Some(id), Some(rest)) =
            (fields.next(), fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        if !name.is_empty() && id.parse::<u32>().is_ok() && !has(database, 0, name) && !has(database, 2, id) {
            out.push_str(&alloc::format!("{name}:x:{id}:{rest}\n"));
        }
    }
    out
}

/// Shadow entries without a password for `added`, which `missing` returned.
pub(crate) fn locked(added: &str, shadow: &str, tail: &str) -> String {
    let mut out = String::new();
    for name in added.lines().filter_map(|line| line.split(':').next()) {
        if !has(shadow, 0, name) {
            out.push_str(&alloc::format!("{name}:*:{tail}\n"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const GROUPS: &str = "root:*:0:\ndaemon:*:1:\nstaff:*:50:\nusers:*:100:\nnogroup:*:65534:\n";

    #[test]
    fn standard_groups_are_added_once() {
        let own = "root:x:0:\nnogroup:x:65534:\n";
        let added = missing(GROUPS, own);
        assert_eq!(added, "daemon:x:1:\nstaff:x:50:\nusers:x:100:\n");
        assert_eq!(missing(GROUPS, &alloc::format!("{own}{added}")), "");
        assert_eq!(locked(&added, "root:*::\nstaff:*::\n", ":"), "daemon:*::\nusers:*::\n");
    }

    #[test]
    fn names_and_numbers_in_use_stay() {
        let own = "root:x:0:\nstaff:x:1234:\nmine:x:100:\n";
        assert_eq!(missing(GROUPS, own), "daemon:x:1:\nnogroup:x:65534:\n");
        assert_eq!(missing("bad\nx:y:3:\n:*:4:\nn:*:z:\n", own), "");
    }

    #[test]
    fn accounts_keep_all_fields() {
        let template = "root:*:0:0:root:/root:/bin/bash\nman:*:6:12:man:/var/cache/man:/usr/sbin/nologin\n";
        assert_eq!(
            missing(template, "root:x:0:0:root:/root:/bin/sh\n"),
            "man:x:6:12:man:/var/cache/man:/usr/sbin/nologin\n"
        );
    }
}
