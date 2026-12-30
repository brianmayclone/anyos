// SPDX-License-Identifier: MIT
//! Bind a catalog entry to observable changes, never to the last item scanned.
mod registration;
#[cfg(test)]
#[path = "matching/tests.rs"]
mod registration_tests;

use super::discover::Entry;
use super::receipt::Receipt;
use crate::Product;

fn empty() -> Entry {
    Entry {
        name: "".into(),
        publisher: "".into(),
        version: "".into(),
        bundle: "".into(),
        target: "".into(),
        uninstall: "".into(),
        quiet: "".into(),
        key: "".into(),
    }
}

fn compatible(a: &str, b: &str) -> bool {
    a.trim().is_empty() || b.trim().is_empty() || a.trim().eq_ignore_ascii_case(b.trim())
}

fn same_version(a: &str, b: &str) -> bool {
    // MSI versions can include additional zero components.
    fn trim(mut s: &str) -> &str {
        while let Some(shorter) = s.strip_suffix(".0") {
            s = shorter;
        }
        s
    }
    compatible(a, b) || trim(a.trim()).eq_ignore_ascii_case(trim(b.trim()))
}

// Accept a whole product name, optionally followed by version and architecture.
// Keep punctuation significant and do not match arbitrary prefix neighbours.
fn display_version<'a>(name: &str, display: &'a str) -> Option<&'a str> {
    let display = display.trim();
    if !display.get(..name.len())?.eq_ignore_ascii_case(name) {
        return None;
    }
    let rest = &display[name.len()..];
    if rest.is_empty() {
        return Some("");
    }
    let rest = rest.strip_prefix(' ')?.trim();
    let (version, suffix) = rest.split_at(rest.find('(').unwrap_or(rest.len()));
    let version = version.trim().trim_start_matches(['v', 'V']);
    if !version.is_empty()
        && !version
            .split('.')
            .all(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
    {
        return None;
    }
    [
        "",
        "(x64)",
        "(x86)",
        "(x64 edition)",
        "(x86 edition)",
        "(64-bit)",
        "(32-bit)",
        "(64 bit)",
        "(32 bit)",
        "(64bit)",
        "(32bit)",
    ]
    .iter()
    .any(|s| suffix.eq_ignore_ascii_case(s))
    .then_some(version)
}

// Architecture is installer metadata. Do not infer it from the registry
// hive, since installers can register an application in either view.
fn wrong_arch(product: &Product, label: &str) -> bool {
    let Some(installer) = &product.installer else {
        return false;
    };
    let incompatible = match installer.arch.as_str() {
        "x64" => ["x86", "32-bit", "32bit", "32 bit"],
        "x86" => ["x64", "64-bit", "64bit", "64 bit"],
        _ => return false,
    };
    label.split(['(', ')']).any(|segment| {
        segment.trim().eq_ignore_ascii_case(incompatible[3])
            || segment.split_whitespace().any(|token| {
                incompatible[..3]
                    .iter()
                    .any(|s| token.eq_ignore_ascii_case(s))
            })
    })
}

fn removal_link(exe: &str, label: &str) -> bool {
    let exe = exe.to_ascii_lowercase();
    exe.starts_with("unins")
        || matches!(exe.as_str(), "remove" | "unwise" | "deinstall")
        || label.split(|c: char| !c.is_alphanumeric()).any(|word| {
            ["uninstall", "remove", "deinstallieren", "entfernen"]
                .iter()
                .any(|s| word.eq_ignore_ascii_case(s))
        })
}

pub(super) fn launcher(name: &str, e: &Entry) -> bool {
    let mut parts = e.target.rsplit(['/', '\\']);
    let Some((exe, ext)) = parts.next().and_then(|file| file.rsplit_once('.')) else {
        return false;
    };
    if !ext.eq_ignore_ascii_case("exe") || exe.is_empty() || removal_link(exe, &e.name) {
        return false;
    }
    let folder = parts.next().unwrap_or("");
    let label = e.name.trim();
    if display_version(name, label).is_some() {
        return exe.eq_ignore_ascii_case(name)
            || folder.eq_ignore_ascii_case(name)
            || name
                .split_whitespace()
                .next()
                .is_some_and(|word| word.eq_ignore_ascii_case(exe));
    }
    // A longer menu caption needs corroboration from the installation directory.
    folder.eq_ignore_ascii_case(name)
        && label
            .get(..name.len())
            .is_some_and(|p| p.eq_ignore_ascii_case(name))
        && label[name.len()..].starts_with(' ')
}

// A damaged receipt cannot establish ownership. These weaker hints may
// prevent setup, but can never authorize a removal or identify a product.
pub(super) fn possible_owner(
    product: &Product,
    entries: &[Entry],
    verified: Option<&Receipt>,
) -> bool {
    let name = product.name.trim();
    entries.iter().any(|e| {
        // present() verified the exact menu and unique registration key in
        // this scan. An update may have a new name matching a different app.
        if verified
            .is_some_and(|r| e == &r.menu || (!e.key.is_empty() && e.key == r.registration.key))
        {
            return false;
        }
        display_version(name, &e.name).is_some()
            || launcher(name, e)
            || registration::nested(product, e, entries)
    })
}

fn select<'a>(
    p: &Product,
    entries: &'a [Entry],
) -> Result<(&'a Entry, Option<&'a Entry>), &'static str> {
    let name = p.name.trim();
    if name.is_empty() {
        return Err("Missing product name");
    }
    let mut menu = None;
    let mut registration = None;
    for e in entries {
        let version =
            if !e.bundle.is_empty() && (launcher(name, e) || registration::nested(p, e, entries)) {
                if menu.replace(e).is_some() || !e.key.is_empty() {
                    return Err("Ambiguous application bundle");
                }
                display_version(name, &e.name).unwrap_or("")
            } else if !e.key.is_empty() {
                let Some(v) = display_version(name, &e.name) else {
                    continue;
                };
                if registration.replace(e).is_some() || !e.bundle.is_empty() {
                    return Err("Ambiguous registration");
                }
                v
            } else {
                continue;
            };
        if wrong_arch(p, &e.name)
            || (!compatible(&p.publisher, &e.publisher) && !registration::verified(p, e, entries))
            || !same_version(&p.version, &e.version)
            || !same_version(&p.version, version)
            || !same_version(&e.version, version)
        {
            return Err("Conflicting installation metadata");
        }
    }
    let menu = menu.ok_or("Application bundle not found")?;
    if entries.iter().filter(|e| e.bundle == menu.bundle).count() != 1 {
        return Err("Conflicting bundle path");
    }
    if let Some(reg) = registration {
        if entries
            .iter()
            .filter(|e| e.key.eq_ignore_ascii_case(&reg.key))
            .count()
            != 1
            || !compatible(&menu.publisher, &reg.publisher)
            || !same_version(&menu.version, &reg.version)
        {
            return Err("Conflicting registration");
        }
    }
    Ok((menu, registration))
}

// Only retain DisplayIcon when it is necessary to identify the launcher.
// Older receipts have no icon and keep their original comparison semantics.
fn registration_snapshot(p: &Product, menu: &Entry, reg: Option<&Entry>) -> Entry {
    let mut snapshot = reg.cloned().unwrap_or_else(empty);
    if launcher(p.name.trim(), menu) {
        snapshot.target.clear();
    }
    snapshot
}

pub(super) fn identify(
    product: &Product,
    before: &[Entry],
    after: &[Entry],
) -> Result<Receipt, &'static str> {
    let (menu, registration) = select(product, after)?;
    // An upgrade can leave the shortcut unchanged. A changed uninstall
    // command alone is insufficient evidence of an upgrade.
    let unchanged_menu = before.iter().any(|old| {
        old.bundle == menu.bundle
            && old.target.eq_ignore_ascii_case(&menu.target)
            && same_version(&old.version, &menu.version)
    });
    if let Some(reg) = registration {
        // A major upgrade may replace the registration key. Only accept an
        // unchanged launcher with a previous version of this same product.
        let mut previous = None;
        for old in before.iter().filter(|e| !e.key.is_empty()) {
            let same_key = old.key.eq_ignore_ascii_case(&reg.key);
            if display_version(product.name.trim(), &old.name).is_none() {
                if same_key {
                    return Err("Registration key reused by another product");
                }
                continue;
            }
            if previous.replace(old).is_some()
                || wrong_arch(product, &old.name)
                || !compatible(&old.publisher, &reg.publisher)
                || !compatible(&old.publisher, &product.publisher)
                || same_version(&old.version, &reg.version)
            {
                return Err("Ambiguous or unchanged registration");
            }
        }
        if unchanged_menu && previous.is_none() {
            return Err("No matching previous registration");
        }
    } else if unchanged_menu {
        return Err("No installation change detected");
    }
    Ok(Receipt {
        product: product.clone(),
        menu: menu.clone(),
        registration: registration_snapshot(product, menu, registration),
    })
}

pub(super) fn present(r: &Receipt, now: &[Entry]) -> bool {
    select(&r.product, now).is_ok_and(|(menu, reg)| {
        menu == &r.menu && registration_snapshot(&r.product, menu, reg) == r.registration
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> (Product, [Entry; 2]) {
        let p = Product {
            name: "Example".into(),
            publisher: "Publisher".into(),
            version: "2.1".into(),
            ..Product::default()
        };
        let menu = Entry {
            name: "Example Viewer".into(),
            bundle: "/Applications/Example.app".into(),
            target: r"C:\Programs\Example\viewer.exe".into(),
            ..empty()
        };
        let reg = Entry {
            key: "HKCU/Example".into(),
            name: "EXAMPLE 2.1 (x64)".into(),
            publisher: "Publisher".into(),
            version: "2.1.0".into(),
            uninstall: "remove.exe".into(),
            ..empty()
        };
        (p, [menu, reg])
    }

    #[test]
    fn install_and_upgrade_require_changes() {
        let (p, entries) = sample();
        let r = identify(&p, &[], &entries).unwrap();
        assert!(present(&r, &entries));
        assert!(identify(&p, &entries, &entries).is_err());
        assert!(identify(&p, &entries[..1], &entries).is_err());
        let mut old = entries.clone();
        old[1].quiet = "other".into();
        assert!(identify(&p, &old, &entries).is_err());
        assert!(!present(&r, &old));
        old[1].name = "Example 2.0".into();
        old[1].version = "2.0".into();
        assert!(identify(&p, &old, &entries).is_ok());
        old[1].key = "HKCU/Previous".into();
        assert!(identify(&p, &old, &entries).is_ok());
        assert!(!present(&r, &old));
        assert!(!present(&r, &entries[..1]));
    }

    #[test]
    fn menu_only_does_not_inherit_other_commands() {
        let (p, mut entries) = sample();
        entries[1].name = "ExamplePlus".into();
        let r = identify(&p, &[], &entries).unwrap();
        assert_eq!(r.registration, empty());
        assert!(present(&r, &entries));
        assert!(identify(&p, &entries, &entries).is_err());
        entries[0].target = r"C:\Programs\Other\viewer.exe".into();
        assert!(!present(&r, &entries));
        assert!(identify(&p, &[], &entries).is_err());
    }

    #[test]
    fn removal_tools_do_not_establish_a_launcher() {
        let (p, [menu, reg]) = sample();
        let mut tool = Entry {
            name: "Example Uninstall".into(),
            bundle: "/Applications/Example Uninstall.app".into(),
            target: r"C:\Programs\Example\Uninstall.exe".into(),
            ..empty()
        };
        assert!(identify(&p, &[], &[tool.clone(), reg.clone()]).is_err());
        assert!(identify(&p, &[], &[tool.clone(), menu, reg]).is_ok());
        tool.target = r"C:\Programs\Example\viewer.exe".into();
        assert!(identify(&p, &[], core::slice::from_ref(&tool)).is_err());
        tool.name = p.name.clone();
        tool.target = r"C:\Programs\Example\unins000.exe".into();
        assert!(identify(&p, &[], &[tool]).is_err());
    }

    #[test]
    fn architecture_labels_must_agree_with_the_installer() {
        let (mut p, entries) = sample();
        p.installer = Some(crate::Installer {
            arch: "x64".into(),
            ..Default::default()
        });
        assert!(identify(&p, &[], &entries).is_ok());
        for suffix in ["(x86)", "(32-bit)", "(x86 edition)", "(32 bit)"] {
            let mut other = entries.clone();
            other[1].name = alloc::format!("Example 2.1 {suffix}");
            assert!(identify(&p, &[], &other).is_err());
            other[0].name = alloc::format!("Example Viewer {suffix}");
            assert!(identify(&p, &[], &other[..1]).is_err());
        }
        p.installer.as_mut().unwrap().arch = "x86".into();
        assert!(identify(&p, &[], &entries).is_err());
    }

    #[test]
    fn multiword_label_can_use_short_executable_name() {
        let (mut p, [mut menu, _]) = sample();
        p.name = "Example media player".into();
        menu.name = p.name.clone();
        menu.target = r"C:\Programs\Publisher\Example\example.exe".into();
        assert!(identify(&p, &[], &[menu]).is_ok());
    }

    #[test]
    fn ambiguous_and_contradictory_evidence_fails_closed() {
        let (p, entries) = sample();
        let r = identify(&p, &[], &entries).unwrap();
        for e in &entries {
            let mut many = entries.to_vec();
            many.push(e.clone());
            assert!(identify(&p, &[], &many).is_err());
            assert!(!present(&r, &many));
        }
        let mut wrong = entries.clone();
        wrong[1].version = "2.10".into();
        assert!(identify(&p, &[], &wrong).is_err());
        wrong[1].version.clear();
        wrong[1].publisher = "Other".into();
        assert!(identify(&p, &[], &wrong).is_err());
    }
}
