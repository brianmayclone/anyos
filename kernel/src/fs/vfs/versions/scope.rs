//! Which files keep earlier contents. Only looks at the path on the volume.

/// Folders whose content programs can make again, or that belong to one program
const FOLDERS: [&str; 15] = [
    "Library", "AppData", "node_modules", "target", "build", "Cache", "Caches", "Temp", "tmp", "__pycache__",
    "venv", "steamapps", "Epic Games", "GOG Games", "Virtual Machines",
];

const ENDINGS: [&str; 46] = [
    // Temporary and unfinished
    "tmp", "temp", "part", "partial", "crdownload", "download", "swp", "swo", "lock", "pid", "cache",
    // Written all the time
    "log", "etl", "journal",
    // Databases keep their own order of writes
    "db", "db3", "sqlite", "sqlite3", "sqlite-wal", "sqlite-shm", "sqlite-journal", "db-wal", "db-shm", "db-journal",
    "mdb", "accdb", "mdf", "ldf", "ibd", "pst", "ost",
    // Disks of virtual machines
    "vdi", "vmdk", "vhd", "vhdx", "avhdx", "qcow", "qcow2", "vmem", "vmsn", "img", "iso",
    // Made from other files
    "o", "obj", "pyc", "class",
];

pub(crate) fn wanted(path: &str) -> bool {
    let mut parts = path.split('/').filter(|part| !part.is_empty() && *part != ".");
    if !parts.next().is_some_and(|part| part.eq_ignore_ascii_case("Users")) || parts.next().is_none() {
        return false;
    }
    let Some(name) = parts.next_back() else { return false };
    let passing = |part: &str| part.starts_with(['.', '~', '#']);
    let left_out = |folder: &str| {
        passing(folder) || FOLDERS.iter().any(|other| folder.eq_ignore_ascii_case(other))
            || folder.len() > 4 && folder.as_bytes()[folder.len() - 4..].eq_ignore_ascii_case(b".app")
    };
    if parts.any(left_out) || passing(name) || name.ends_with('~') {
        return false;
    }
    let ending = name.rsplit_once('.').map_or("", |(_, ending)| ending);
    !ENDINGS.iter().any(|other| ending.eq_ignore_ascii_case(other))
}

#[cfg(test)]
#[test]
fn only_what_a_user_writes() {
    for path in ["/Users/a/Documents/letter.odt", "/users/a/x", "/Users/a/Code/main.rs", "/Users/a/b.app.txt", "/Users/a/Ünï/ö.md"] {
        assert!(wanted(path), "{path}");
    }
    for path in [
        "/", "/Users", "/Users/a", "/System/a.txt", "/Users/a/.config/x", "/Users/a/Library/x.json", "/Users/a/appdata/x",
        "/Users/a/c/target/x.txt", "/Users/a/Documents/~$letter.docx", "/Users/a/letter.txt~", "/Users/a/disk.QCOW2",
        "/Users/a/places.sqlite", "/Users/a/Apps/My.app/info.json", "/Users/a/Documents/.letter.swp", "/Other/a/b",
    ] {
        assert!(!wanted(path), "{path}");
    }
}
