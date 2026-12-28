//! The names that files get in an archive.

/// `path` as it is stored, like `tar` and `zip` on other systems do it: the
/// folders stay, but nothing points to the root or above the current folder.
/// The current folder itself has the empty name.
pub fn stored(path: &str) -> &str {
    // `a/..` also ends outside of `a`, so the name begins after it.
    let mut name = match path.split('/').rev().position(|part| part == "..") {
        Some(0) => "",
        Some(parts) => path.rsplitn(parts + 1, '/').last().map_or("", |before| &path[before.len()..]),
        None => path,
    }
    .trim_end_matches('/');
    loop {
        let shorter = name.trim_start_matches('/');
        let shorter = if shorter == "." { "" } else { shorter.strip_prefix("./").unwrap_or(shorter) };
        if shorter == name {
            return name;
        }
        name = shorter;
    }
}

#[cfg(test)]
mod tests {
    use super::stored;

    #[test]
    fn names_keep_their_folders() {
        for (path, name) in [
            ("a", "a"),
            ("System/share/axe", "System/share/axe"),
            ("System/share/axe/", "System/share/axe"),
            ("/System/share", "System/share"),
            ("//System", "System"),
            ("./a/b", "a/b"),
            (".//./a", "a"),
            ("a/./b", "a/./b"),
            ("../a/b", "a/b"),
            ("a/../../b/c", "b/c"),
            ("a..b/..c", "a..b/..c"),
            (".", ""),
            ("./", ""),
            ("..", ""),
            ("/", ""),
        ] {
            assert_eq!(stored(path), name, "{path}");
        }
    }
}
