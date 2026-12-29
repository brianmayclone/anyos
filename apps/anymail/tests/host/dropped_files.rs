// SPDX-License-Identifier: MIT
use super::link::{dropped_file_uris, dropped_paths, parse_mailto};

#[test]
fn uri_and_native_drops_resolve_the_same_two_distinct_files() {
    let dir = std::env::temp_dir().join(format!("anymail-drop-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let space = dir.join("Brief neu.txt");
    let percent = dir.join("Brief%20neu.txt");
    std::fs::write(&space, b"space").unwrap();
    std::fs::write(&percent, b"percent").unwrap();
    let uris = format!(
        "file://{}/Brief%20neu.txt\r\nfile://{}/Brief%2520neu.txt\r\n",
        dir.display(),
        dir.display()
    );
    let native = format!("{}\0{}", space.display(), percent.display());
    let read = |path: &str| {
        let file = std::path::Path::new(path);
        (
            file.file_name().unwrap().to_str().unwrap().to_owned(),
            std::fs::read(file).unwrap(),
        )
    };
    let from_uris: Vec<_> = dropped_file_uris(uris.as_bytes())
        .map(|p| read(&p))
        .collect();
    let from_paths: Vec<_> = dropped_paths(native.as_bytes()).map(read).collect();
    std::fs::remove_file(space).unwrap();
    std::fs::remove_file(percent).unwrap();
    std::fs::remove_dir(dir).unwrap();
    assert_eq!(
        from_uris,
        [
            ("Brief neu.txt".into(), b"space".to_vec()),
            ("Brief%20neu.txt".into(), b"percent".to_vec()),
        ]
    );
    assert_eq!(from_paths, from_uris);
}

#[test]
fn escaped_names_and_local_authority_keep_order() {
    let uris = b"# comment\r\nFILE://localhost/tmp/%C3%96l+%23%3F\r\n\nfile:///tmp/%25";
    assert_eq!(
        dropped_file_uris(uris).collect::<Vec<_>>(),
        ["/tmp/Öl+#?", "/tmp/%"]
    );
}

#[test]
fn malformed_entries_do_not_change_adjacent_names() {
    for entry in [
        "https:///x",
        "file://host/a",
        "file://relative",
        "file:///x%0a",
        "file:///x%00",
        "file:///x%ff",
        "file:///x%",
        "file:///x%a",
        "file:///x%gg",
        "file:///x%2fy",
        "file:///x?query",
        "file:///x#frag",
    ] {
        let input = format!("file:///a\n{entry}\nfile:///b");
        assert_eq!(
            dropped_file_uris(input.as_bytes()).collect::<Vec<_>>(),
            ["/a", "/b"]
        );
    }
    assert_eq!(
        dropped_paths(b"/a\0/\xff\0/b").collect::<Vec<_>>(),
        ["/a", "/b"]
    );
}

#[test]
fn mailto_remains_tolerant_and_keeps_plus_signs() {
    let mail = parse_mailto("mailto:a+b@example.invalid?subject=100%25%20%xx%2F").unwrap();
    assert_eq!(mail.to, "a+b@example.invalid");
    assert_eq!(mail.subject, "100% %xx/");
}
