// SPDX-License-Identifier: MIT
use super::{remove_exe, Receipt};
use crate::{install::discover::Entry, Installer, Product};
use alloc::format;

fn receipt(kind: &str) -> Receipt {
    Receipt {
        product: Product {
            name: "Example".into(),
            installer: Some(Installer {
                kind: kind.into(),
                url: "https://example.org/setup.exe".into(),
                sha256: "a".repeat(64),
                arch: "x64".into(),
                scope: "machine".into(),
                ..Default::default()
            }),
            ..Default::default()
        },
        menu: Entry {
            name: "Example".into(),
            target: r"C:\Program Files\Example\Example.exe".into(),
            bundle: "/Applications/Example.app".into(),
            ..Default::default()
        },
        registration: Entry {
            name: "Example".into(),
            key: "HKLM/Example".into(),
            ..Default::default()
        },
    }
}

const TOOLS: [(&str, &str, &str); 2] = [
    ("nullsoft", "uninstall.exe", "/S"),
    ("inno", "unins000.exe", "/VERYSILENT /NORESTART"),
];

#[test]
fn sibling_removal_rebuilds_the_command() {
    for (kind, exe, flags) in TOOLS {
        let path = format!(r"C:\Program Files\Example\{exe}");
        let expected = format!("wxe run -- {path} -- {flags}");
        for candidate in [path.clone(), format!(r#""{path}""#)] {
            let mut r = receipt(kind);
            r.registration.uninstall = candidate.clone();
            assert_eq!(remove_exe(&r).unwrap(), expected);
            r.registration.uninstall.clear();
            r.registration.quiet = format!("{candidate} {flags}");
            assert_eq!(remove_exe(&r).unwrap(), expected);
        }
    }
}

#[test]
fn reject_tails_in_either_registry_value() {
    for (kind, exe, flags) in TOOLS {
        let path = format!(r"C:\Program Files\Example\{exe}");
        for candidate in [path.clone(), format!(r#""{path}""#)] {
            for tail in [" /other", " -- extra", " & extra", "\nextra", ".bak", "\""] {
                let mut r = receipt(kind);
                r.registration.uninstall = format!("{candidate}{tail}");
                assert!(remove_exe(&r).is_err());
                r.registration.uninstall.clear();
                r.registration.quiet = format!("{candidate} {flags}{tail}");
                assert!(remove_exe(&r).is_err());
            }
        }
    }
}

#[test]
fn no_removal_by_name_or_wrong_family_alone() {
    for (kind, exe, flags) in TOOLS {
        let mut r = receipt(kind);
        assert!(remove_exe(&r).is_err());
        for dir in [
            r"C:\Program Files\Example Plus",
            r"C:\Program Files\Example\Sub",
            r"C:\Program Files",
            r"C:\Program Files\Example\..\Other",
            r"D:\Program Files\Example",
        ] {
            r.registration.uninstall = format!(r"{dir}\{exe}");
            r.registration.quiet = format!(r#""{dir}\{exe}" {flags}"#);
            assert!(remove_exe(&r).is_err());
        }
        let other = if kind == "inno" { "nullsoft" } else { "inno" };
        let mut r = receipt(other);
        r.registration.uninstall = format!(r"C:\Program Files\Example\{exe}");
        r.registration.quiet = format!("{} {flags}", r.registration.uninstall);
        assert!(remove_exe(&r).is_err());
    }
}

#[test]
fn matching_strings_cannot_authorize_an_invalid_directory() {
    for dir in [
        r"Example",
        r"C:\Example\..\Other",
        r"C:\Example.\Other",
        r"C:\Example -- Other",
        r"C:\Example:Other",
        r"C:\Example/Other",
    ] {
        let mut r = receipt("nullsoft");
        r.menu.target = format!(r"{dir}\Example.exe");
        r.registration.uninstall = format!(r"{dir}\uninstall.exe");
        assert!(remove_exe(&r).is_err());
    }
}

#[test]
fn conflicting_registry_values() {
    let mut r = receipt("exe");
    r.registration.uninstall = r"C:\Program Files\Example\unins000.exe".into();
    r.registration.quiet = r"C:\Program Files\Example\uninstall.exe /S".into();
    assert!(remove_exe(&r).is_err());
}

#[test]
fn removal_action_obeys_command_restrictions() {
    use crate::install::removal_supported;
    assert!(removal_supported(&receipt("msi")));
    let mut r = receipt("exe");
    assert!(!removal_supported(&r));
    r.registration.uninstall = r#""C:\Program Files\Example\Example.exe" -uninstall"#.into();
    assert!(!removal_supported(&r));
    r.registration.uninstall = r#""C:\Program Files\Example\uninstall.exe""#.into();
    assert!(removal_supported(&r));
    r.registration.quiet = r#""C:\Program Files\Example\uninstall.exe" /unknown"#.into();
    assert!(!removal_supported(&r));
    r.product.installer = None;
    assert!(!removal_supported(&r));
}
