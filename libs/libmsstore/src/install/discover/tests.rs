// SPDX-License-Identifier: MIT
use super::*;

const USER: &str = "80000001-000003E8";
const MACHINE64: &str = "800000026";
const MACHINE32: &str = "800000023";
const BRANCH: &str = r"KSOFTWARE\KMICROSOFT\KWINDOWS\KCURRENTVERSION\KUNINSTALL";
const REMOVE: &str = r#""C:\Program Files\Müller\Remove.exe" /U "Profil A""#;
const SILENT: &str = r#""%ProgramFiles%\Müller\Remove.exe" /S /D="A B""#;

// hives::entries returns a count, not a byte length. Names include the K
// marker and each record is padded independently to a four-byte boundary.
fn page(out: &mut [u8], names: &[&str], more: bool) -> Result<u32, u32> {
    let count = names.len() as u32;
    out[..8].fill(0);
    out[..4].copy_from_slice(&count.to_le_bytes());
    out[4] = u8::from(more);
    let mut at = 8;
    for name in names {
        let end = at + 20 + name.len();
        let next = end.next_multiple_of(4);
        out[at..next].fill(0);
        out[at] = 0x10;
        out[at + 16..at + 20].copy_from_slice(&(name.len() as u32).to_le_bytes());
        out[at + 20..end].copy_from_slice(name.as_bytes());
        at = next;
    }
    Ok(count)
}

fn value(out: &mut [u8], kind: u32, text: &str) -> Result<u32, u32> {
    let mut bytes = kind.to_le_bytes().to_vec();
    for unit in text.encode_utf16().chain(core::iter::once(0)) {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    let copied = out.len().min(bytes.len());
    out[..copied].copy_from_slice(&bytes[..copied]);
    Ok(bytes.len() as u32)
}

#[test]
fn same_product_in_three_views_keeps_identity_and_original_commands() {
    let mut entries = Vec::new();
    registry(
        1000,
        |op, path, cursor, out| {
            let path = path.to_ascii_uppercase();
            let (hive, suffix) = path.split_once('\\').unwrap();
            assert!(matches!(hive, USER | MACHINE64 | MACHINE32));
            assert!(cursor.is_empty());
            match op {
                7 => {
                    assert_eq!(suffix, BRANCH);
                    page(out, &["KDemo"], false)
                }
                2 => {
                    let (parent, name) = suffix.rsplit_once('\\').unwrap();
                    assert_eq!(parent.strip_suffix(r"\KDEMO"), Some(BRANCH));
                    match name {
                        "VDISPLAYNAME" => value(out, 1, "Müller 🛠"),
                        "VPUBLISHER" => value(out, 1, "Łódź"),
                        "VDISPLAYVERSION" => value(out, 1, "1.02"),
                        "VUNINSTALLSTRING" => value(out, 1, REMOVE),
                        "VQUIETUNINSTALLSTRING" => value(out, 2, SILENT),
                        _ => Err(2),
                    }
                }
                _ => panic!("unexpected registry operation {op}"),
            }
        },
        &mut entries,
    )
    .unwrap();
    assert_eq!(entries.len(), 3);
    for hive in [USER, MACHINE64, MACHINE32] {
        let entry = entries
            .iter()
            .find(|e| e.key.to_ascii_uppercase().contains(hive))
            .unwrap();
        assert_eq!(entry.name, "Müller 🛠");
        assert_eq!(entry.publisher, "Łódź");
        assert_eq!(entry.version, "1.02");
        assert_eq!(entry.uninstall, REMOVE);
        assert_eq!(entry.quiet, SILENT);
    }
}

#[test]
fn next_page_uses_last_key_even_after_an_entry_without_display_name() {
    let mut entries = Vec::new();
    let mut pages = 0;
    registry(
        1000,
        |op, path, cursor, out| {
            let path = path.to_ascii_uppercase();
            let (hive, suffix) = path.split_once('\\').unwrap();
            match (op, hive) {
                (7, USER) => Err(3),
                (7, MACHINE32) => Err(2),
                (7, MACHINE64) => {
                    assert_eq!(suffix, BRANCH);
                    pages += 1;
                    match pages {
                        1 => {
                            assert!(cursor.is_empty());
                            page(out, &["KAA", "KBeta"], true)
                        }
                        2 => {
                            assert!(cursor.eq_ignore_ascii_case(b"KBeta"));
                            page(out, &["KZ"], false)
                        }
                        _ => panic!("repeated KEYS request"),
                    }
                }
                (2, MACHINE64) => {
                    assert!(cursor.is_empty());
                    match suffix.rsplit_once('\\').unwrap().1 {
                        "VDISPLAYNAME" if suffix.contains(r"\KAA\") => value(out, 1, "First"),
                        "VDISPLAYNAME" if suffix.contains(r"\KZ\") => value(out, 1, "Last"),
                        "VUNINSTALLSTRING" => value(out, 1, REMOVE),
                        _ => Err(2),
                    }
                }
                _ => panic!("unexpected registry request {op} {path}"),
            }
        },
        &mut entries,
    )
    .unwrap();
    assert_eq!(pages, 2);
    assert_eq!(entries.len(), 2);
    assert!(entries.iter().any(|e| e.name == "First"));
    assert!(entries.iter().any(|e| e.name == "Last"));
}

#[test]
fn registry_errors_are_not_empty_results() {
    for failing in [7, 2] {
        let mut entries = Vec::new();
        let result = registry(
            1000,
            |op, _, _, out| {
                if op == failing {
                    Err(1015)
                } else {
                    assert_eq!(op, 7);
                    page(out, &["KDemo"], false)
                }
            },
            &mut entries,
        );
        assert!(
            result.is_err(),
            "ignored registry error from operation {failing}"
        );
    }
}

#[test]
fn rejects_partial_or_ambiguous_values() {
    let mut record = [0; 128];
    for s in ["a\0b", " \0 text"] {
        let n = value(&mut record, 1, s).unwrap() as usize;
        assert!(string_value(&record[..n]).is_none());
    }
    let n = value(&mut record, 3, "binary").unwrap() as usize;
    assert!(string_value(&record[..n]).is_none());
    assert!(string_value(&[1, 0, 0, 0, 42]).is_none());
    assert!(string_value(&[1, 0, 0, 0, 0, 0xd8]).is_none());
}

#[test]
fn menu_scopes_and_direct_links() {
    let own = "Users/Ada/AppData/Roaming/Microsoft/Windows/Start Menu/";
    let direct = format!("{own}Demo.lnk");
    assert!(menu(&direct, Some("Ada")));
    assert!(!menu(&direct, Some("Bob")));
    assert!(!menu(&direct, None));
    assert!(menu(&format!("{own}Programs/Tools/Demo.LNK"), Some("Ada")));
    assert!(menu(
        "Users/Default/AppData/Roaming/Microsoft/Windows/Start Menu/Demo.lnk",
        None
    ));
    for part in [
        "../Demo.lnk",
        "Programs/Startup/Demo.lnk",
        "Programs//Demo.lnk",
        "Other/Demo.lnk",
        "Programs/Demo.exe",
        "Programs/..\\Demo.lnk",
    ] {
        assert!(!menu(&format!("{own}{part}"), Some("Ada")));
    }
}

fn scan_apps(root: &std::path::Path, user: Option<&str>) -> Vec<Entry> {
    let mut out = Vec::new();
    bundles(
        root.join("Applications").to_str().unwrap(),
        root.to_str().unwrap(),
        user,
        0,
        &mut out,
    )
    .unwrap();
    out
}

fn write_link(root: &std::path::Path, link: &str, target: &str) {
    let shortcut = root.join(link);
    std::fs::create_dir_all(shortcut.parent().unwrap()).unwrap();
    let data = shell_link::encode(&shell_link::Link {
        target: target.into(),
        ..Default::default()
    })
    .unwrap();
    std::fs::write(shortcut, data).unwrap();
}

#[test]
fn only_complete_wxe_bundles_and_local_program_links() {
    use std::fs;
    let root = std::env::temp_dir().join(format!("discover-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let apps = root.join("Applications");
    let app = apps.join("Tools/Demo.app");
    fs::create_dir_all(&app).unwrap();
    let link = "ProgramData/Microsoft/Windows/Start Menu/Programs/Demo.lnk";
    fs::write(
        app.join("Info.conf"),
        format!("id=org.wxe.demo\nname=Demo\nexec=Launch\nversion=1.0\nwxe_link={link}\n"),
    )
    .unwrap();
    let scan = || scan_apps(&root, None);
    let write = |target: &str| write_link(&root, link, target);
    write(r"C:\Tools\Demo.exe");
    assert!(scan().is_empty());
    fs::write(app.join("Launch"), b"stub").unwrap();
    assert!(scan().is_empty()); // Stale link, target missing.
    fs::create_dir(root.join("Tools")).unwrap();
    fs::write(root.join("Tools/Demo.exe"), b"fixture").unwrap();
    let got = scan();
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].target, r"C:\Tools\Demo.exe");
    assert_eq!(got[0].bundle, app.to_str().unwrap());
    assert!(got[0].version.is_empty() && got[0].key.is_empty());
    for invalid in [r"D:\Other.exe", r"C:\..\Other.exe", r"C:\Demo.txt"] {
        write(invalid);
        assert!(scan().is_empty());
    }
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn direct_personal_menu_link_to_appdata() {
    use std::fs;
    let root = std::env::temp_dir().join(format!("personal-menu-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let apps = root.join("Applications");
    let app = apps.join("Viewer.app");
    fs::create_dir_all(&app).unwrap();
    fs::write(app.join("Launch"), b"stub").unwrap();
    let profile = "Users/Ada/AppData";
    let link = format!("{profile}/Roaming/Microsoft/Windows/Start Menu/Viewer.lnk");
    let target = r"C:\Users\Ada\AppData\Local\Viewer\Viewer.exe";
    let publish = |source: &str| {
        write_link(&root, source, target);
        fs::write(
            app.join("Info.conf"),
            format!("id=org.wxe.viewer\nname=Viewer\nexec=Launch\nwxe_link={source}\n"),
        )
        .unwrap();
    };
    publish(&link);
    let scan = |owner: &str| scan_apps(&root, Some(owner));
    assert!(scan("Ada").is_empty());
    let exe = root.join(format!("{profile}/Local/Viewer/Viewer.exe"));
    fs::create_dir_all(exe.parent().unwrap()).unwrap();
    fs::write(exe, b"fixture").unwrap();
    let entries = scan("Ada");
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].target, target);
    assert_eq!(entries[0].bundle, app.to_str().unwrap());
    assert!(scan("Bob").is_empty());

    let desktop = format!("{profile}/Roaming/Microsoft/Windows/Desktop/Viewer.lnk");
    publish(&desktop);
    assert!(scan("Ada").is_empty());
    fs::remove_dir_all(&root).unwrap();
}
