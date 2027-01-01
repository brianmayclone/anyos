// SPDX-License-Identifier: MIT
use super::*;

fn viewer() -> (Product, [Entry; 2]) {
    let product = Product {
        source: "msstore".into(),
        id: "XP000000000001".into(),
        name: "Viewer".into(),
        publisher: "Viewer Store Publisher".into(),
        version: "3.7.9".into(),
        installer: Some(crate::Installer {
            kind: "exe".into(),
            arch: "x64".into(),
            scope: "machine".into(),
            registration: Some(crate::Registration {
                name: "Viewer".into(),
                publisher: "Viewer Software".into(),
                version: "3.7.9".into(),
                code: "Viewer_is1".into(),
            }),
            ..Default::default()
        }),
        ..Default::default()
    };
    let menu = Entry {
        name: "Viewer".into(),
        bundle: "/Applications/Viewer.app".into(),
        target: r"C:\Program Files\Viewer\Viewer.exe".into(),
        ..empty()
    };
    let entry = Entry {
        key: r"800000026\KSoftware\KMicrosoft\KWindows\KCurrentVersion\KUninstall\KViewer_is1"
            .into(),
        name: "Viewer".into(),
        publisher: "Viewer Software".into(),
        version: "3.7.9".into(),
        ..empty()
    };
    (product, [menu, entry])
}

#[test]
fn alternate_publisher_requires_the_exact_observed_registration() {
    let (p, entries) = viewer();
    let receipt = identify(&p, &[], &entries).unwrap();
    assert_eq!(receipt.registration, entries[1]);
    assert_eq!(receipt.product.publisher, "Viewer Store Publisher");
    assert!(present(&receipt, &entries));

    for field in ["code", "name", "publisher", "version", "scope"] {
        let mut other = entries.clone();
        let reg = &mut other[1];
        match field {
            "code" => reg.key.push('2'),
            // Still matches the ordinary display-name rules.
            "name" => reg.name.push_str(" (x64)"),
            "publisher" => reg.publisher.push_str(" Ltd"),
            "version" => reg.version = "3.8.0".into(),
            "scope" => reg.key = reg.key.replace("800000026", "80000001-000003E8"),
            _ => unreachable!(),
        }
        assert!(identify(&p, &[], &other).is_err(), "{field}");
        assert!(!present(&receipt, &other), "{field}");
    }
}

#[test]
fn alternate_publisher_is_not_a_global_alias() {
    let (mut p, entries) = viewer();
    p.source = "winget".into();
    p.id = "Viewer.Viewer".into();
    assert!(identify(&p, &[], &entries).is_err());

    let (mut p, entries) = viewer();
    p.installer.as_mut().unwrap().registration = None;
    assert!(identify(&p, &[], &entries).is_err());
}

#[test]
fn incomplete_manifest_cannot_authorize_an_alternate_publisher() {
    for field in ["code", "name", "publisher", "version"] {
        let (mut p, entries) = viewer();
        let installer = p.installer.as_mut().unwrap();
        let reg = installer.registration.as_mut().unwrap();
        match field {
            "code" => reg.code.clear(),
            "name" => reg.name.clear(),
            "publisher" => reg.publisher.clear(),
            "version" => reg.version.clear(),
            _ => unreachable!(),
        }
        assert!(identify(&p, &[], &entries).is_err(), "{field}");
    }
}

#[test]
fn installer_identity_is_bound_to_one_view_and_survives_reload() {
    let (mut p, mut entries) = viewer();
    let reg = p.installer.as_mut().unwrap().registration.as_mut().unwrap();
    reg.code = "viewer_is1".into();
    reg.name = "Viewer 3.7.9".into();
    entries[1].name = reg.name.clone();
    let receipt = identify(&p, &[], &entries).unwrap();
    let data = crate::install::receipt::encode(&receipt).unwrap();
    let copy = crate::install::receipt::decode(&data).unwrap();
    assert!(present(&copy, &entries));
    let mut competing = entries[1].clone();
    competing.key = competing.key.replace("800000026", "800000023");
    competing.name = "Another product".into();
    let mut both = entries.to_vec();
    both.push(competing);
    assert!(identify(&p, &[], &both).is_err());
    both[2].key = both[2].key.to_ascii_lowercase();
    assert!(identify(&p, &[], &both).is_err());
    p.installer.as_mut().unwrap().arch = "x86".into();
    assert!(identify(&p, &[], &entries).is_err());
}

#[test]
fn nested_binary_requires_unique_machine_icon_and_full_installer_metadata() {
    let (mut p, mut entries) = viewer();
    p.name = "Viewer Suite".into();
    p.publisher = "Viewer Software".into();
    let registration = p.installer.as_mut().unwrap().registration.as_mut().unwrap();
    registration.name = p.name.clone();
    registration.code = "viewer suite".into();
    let [menu, reg] = &mut entries;
    menu.name = p.name.clone();
    menu.target = r"C:\Program Files (x86)\viewer-suite\bin\64bit\view64.exe".into();
    reg.name = p.name.clone();
    reg.target = menu.target.clone();
    reg.key =
        r"800000023\KSoftware\KMicrosoft\KWindows\KCurrentVersion\KUninstall\KViewer~0020Suite"
            .into();
    reg.uninstall = r#""C:\Program Files (x86)\viewer-suite\bin\64bit\Uninstall.exe""#.into();
    let mut saved = identify(&p, &[], &entries).unwrap();
    assert!(present(&saved, &entries));
    assert!(super::super::commands::remove_exe(&saved).is_err());
    let icon = core::mem::take(&mut saved.registration.target);
    assert!(super::super::commands::remove_exe(&saved).is_ok());
    assert!(!present(&saved, &entries));
    saved.registration.target = icon;
    for field in [
        "icon",
        "args",
        "menu",
        "code",
        "version",
        "publisher",
        "user",
        "path",
        "tool",
        "mixed",
        "empty",
    ] {
        let mut altered = entries.clone();
        let [m, r] = &mut altered;
        match field {
            "icon" => r.target.clear(),
            "args" => r.target.push_str(" /run"),
            "menu" => m.name.push_str(" Extra"),
            "code" => r.key.push('2'),
            "version" => r.version.clear(),
            "publisher" => r.publisher.clear(),
            "user" => r.key = r.key.replace("800000023", "80000001-000003E8"),
            "path" => {
                m.target = m.target.replace("viewer-suite", "other");
                r.target = m.target.clone();
            }
            _ => {
                let tool = match field {
                    "mixed" => "bin/uninstall",
                    "empty" => "",
                    _ => "uninstall",
                };
                m.target = m.target.replace("view64", tool);
                r.target = m.target.clone();
            }
        }
        assert!(identify(&p, &[], &altered).is_err(), "{field}");
        assert!(!present(&saved, &altered), "{field}");
    }
    let mut extra = entries[1].clone();
    extra.key = extra.key.replace("800000023", "800000026");
    extra.name = "Other".into();
    assert!(identify(&p, &[], &[entries[0].clone(), entries[1].clone(), extra]).is_err());
}

#[test]
fn standard_launchers_do_not_require_icons_in_existing_receipts() {
    let (p, mut entries) = viewer();
    let saved = identify(&p, &[], &entries).unwrap();
    entries[1].target = entries[0].target.clone();
    assert!(present(&saved, &entries));
}
