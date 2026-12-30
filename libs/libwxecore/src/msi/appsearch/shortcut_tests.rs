// SPDX-License-Identifier: MIT
use super::{query, tests::table, Streams, FILE};
use alloc::{vec, vec::Vec};

const CASES: [(&str, &str); 2] = [
    ("[DesktopFolder]", r"C:\Users\Public\Desktop\Viewer.lnk"),
    (
        "[StartupFolder]",
        r"C:\Users\Default\AppData\Roaming\Microsoft\Windows\Start Menu\Programs\Startup\Viewer.lnk",
    ),
];

fn shortcut(folder: &'static str, minimum_version: &'static str) -> Streams {
    let mut db = Streams::new();
    let mut pool = Vec::new();
    db.insert(
        "!AppSearch".into(),
        table(&mut pool, &[&["LINK", "Shortcut"]]),
    );
    db.insert(
        "!DrLocator".into(),
        table(
            &mut pool,
            &[
                &["Parent", "", folder, "=0"],
                &["Shortcut", "Parent", "", "=0"],
            ],
        ),
    );
    let mut signature = table(&mut pool, &[&["Shortcut", "Viewer.lnk", minimum_version]]);
    // One Signature row, with the remaining version, size, date and language columns null.
    signature.resize(26, 0);
    db.insert("!Signature".into(), signature);
    let mut index = vec![0; 4];
    let mut data = Vec::new();
    for text in pool {
        index.extend_from_slice(&(text.len() as u16).to_le_bytes());
        index.extend_from_slice(&1u16.to_le_bytes());
        data.extend_from_slice(text.as_bytes());
    }
    db.insert("!_StringPool".into(), index);
    db.insert("!_StringData".into(), data);
    db
}

#[test]
fn zero_depth_shortcuts_query_the_exact_file() {
    for (folder, expected) in CASES {
        let db = shortcut(folder, "");
        for exists in [false, true] {
            let mut calls = 0;
            let result = query(&db, &Default::default(), |kind, path, name| {
                calls += 1;
                assert_eq!((kind, path, name), (FILE, expected, ""));
                Ok(exists.then(|| (1, path.encode_utf16().flat_map(u16::to_le_bytes).collect())))
            })
            .unwrap();
            assert_eq!(calls, 1);
            assert_eq!(result.unsupported, 0);
            assert_eq!(result.values["LINK"].as_deref(), exists.then_some(expected));
        }
    }
}

#[test]
fn shortcut_version_constraint_cannot_be_ignored() {
    for (folder, _) in CASES {
        let db = shortcut(folder, "1.0.0.0");
        let result = query(&db, &Default::default(), |_, _, _| {
            panic!("a plain file lookup cannot check MinVersion")
        })
        .unwrap();
        assert_eq!(result.unsupported, 1);
        assert!(!result.values.contains_key("LINK"));
    }
}
