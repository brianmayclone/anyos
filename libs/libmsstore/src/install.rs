//! Per-account ownership of installs performed by the Store. WXE handles the
//! program, the native authorization dialog and publication of menu entries.
use crate::{Installer, Product};
use alloc::{string::String, vec::Vec};
use core::sync::atomic::{AtomicBool, Ordering};
use receipt::Receipt;

mod commands;
mod discover;
mod matching;
mod msi;
mod receipt;
mod storage;

static BUSY: AtomicBool = AtomicBool::new(false);
struct Operation;
impl Operation {
    fn begin() -> Result<Self, &'static str> {
        BUSY.compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .map(|_| Self)
            .map_err(|_| "Windows installation already in progress")
    }
}
impl Drop for Operation {
    fn drop(&mut self) {
        BUSY.store(false, Ordering::Release);
    }
}

fn identity(p: &Product) -> bool {
    match p.source.as_str() {
        "msstore" => p.id.starts_with("XP") && crate::microsoft::valid_id(&p.id),
        "winget" => {
            p.id.len() <= 128
                && p.id.contains('.')
                && p.id.split('.').all(|part| {
                    !part.is_empty()
                        && part
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'_'))
                })
        }
        _ => false,
    }
}

fn valid_product(p: &Product) -> bool {
    identity(p)
        && !p.name.trim().is_empty()
        && p.installer.as_ref().is_some_and(crate::valid_installer)
}

fn same(a: &Product, b: &Product) -> bool {
    a.source == b.source && a.id.eq_ignore_ascii_case(&b.id)
}

fn package(p: &Product) -> Result<&Installer, &'static str> {
    p.installer
        .as_ref()
        .filter(|_| valid_product(p))
        .ok_or("Unsupported Windows installer")
}

// Two catalog identities may deliver exactly the same application. Never
// let its other listing update the installation before we check ownership.
fn preflight(
    product: &Product,
    old: &Receipt,
    now: &[discover::Entry],
) -> Result<(), &'static str> {
    if gone(old, now) {
        return Ok(());
    }
    let identical = package(&old.product)?
        .sha256
        .eq_ignore_ascii_case(&package(product)?.sha256);
    if same(&old.product, product) {
        if !matching::present(old, now) {
            return Err("Windows installation has changed");
        }
        if identical {
            return Err("Already installed");
        }
    } else if identical
        || product
            .name
            .trim()
            .eq_ignore_ascii_case(old.product.name.trim())
        || matching::launcher(product.name.trim(), &old.menu)
    {
        return Err("Already installed from another listing");
    }
    Ok(())
}

// The in-process lock cannot prevent another Store process from installing
// an app during a download. Only the second snapshot is valid for setup.
struct Prepared {
    payload: storage::Payload,
    records: Vec<Receipt>,
    before: Vec<discover::Entry>,
}

fn prepare(
    product: &Product,
    mut receipts: impl FnMut() -> Result<storage::Inventory, &'static str>,
    mut scan: impl FnMut() -> Result<Vec<discover::Entry>, &'static str>,
    download: impl FnOnce() -> Result<storage::Payload, &'static str>,
) -> Result<Prepared, &'static str> {
    let mut snapshot = |need_baseline: bool| {
        let storage::Inventory { records, damaged } = receipts()?;
        let now = if need_baseline || damaged || !records.is_empty() {
            scan()?
        } else {
            Vec::new()
        };
        for old in &records {
            preflight(product, old, &now)?;
        }
        // An unrelated bad record must not block a verified upgrade. Without
        // a matching receipt, an existing app may belong to another listing.
        if damaged {
            let verified = records
                .iter()
                .find(|r| same(&r.product, product) && matching::present(r, &now));
            if matching::possible_owner(product, &now, verified) {
                return Err("Windows installation has changed");
            }
        }
        Ok((records, now))
    };
    // A changed receipt for this ID might otherwise look like an upgrade
    // request and let a stale selection replace a newer installation.
    let selected = |records: &[Receipt]| {
        records
            .iter()
            .find(|r| same(&r.product, product))
            .map(|r| receipt::encode(r).ok_or("Invalid Microsoft Store receipt"))
            .transpose()
    };
    let original = selected(&snapshot(false)?.0)?;
    let payload = download()?;
    let (records, before) = snapshot(true)?;
    if selected(&records)? != original {
        return Err("Windows installation has changed");
    }
    Ok(Prepared {
        payload,
        records,
        before,
    })
}

/// Download into a new account-private folder. Keep the payload until WXE has
/// waited for setup and synchronized its shortcuts, including on cancellation.
pub fn install(product: &Product, progress: fn(u32, u32)) -> Result<(), &'static str> {
    let _operation = Operation::begin()?;
    let i = package(product)?;
    let Prepared {
        payload,
        records,
        before,
    } = prepare(
        product,
        || storage::all(Some(product)),
        discover::scan,
        || {
            let payload = storage::Payload::fresh(i)?;
            crate::download(i, &payload.native, progress)?;
            Ok(payload)
        },
    )?;
    let line = commands::setup(i, &payload.native, &payload.windows)?;
    commands::execute(&line, commands::run)?;
    let after = discover::scan()?;
    if i.kind == "msi" && msi::code(&i.sha256)?.is_none() {
        return Err("Windows Installer package was not registered");
    }
    let mut r = matching::identify(product, &before, &after)?;
    for old in &records {
        if !same(&old.product, product) && old.menu.bundle.eq_ignore_ascii_case(&r.menu.bundle) {
            if !gone(old, &before) {
                return Err("Another product owns this shortcut");
            }
            // Prevent the old record reviving when the same link is reused.
            storage::forget(old)?;
        }
    }
    if r.product.version.is_empty() {
        r.product.version = r.registration.version.clone();
    }
    storage::save(&r)
}

fn current() -> Vec<Receipt> {
    let Ok(storage::Inventory { mut records, .. }) = storage::all(None) else {
        return Vec::new();
    };
    if records.is_empty() {
        return records;
    }
    let Ok(now) = discover::scan() else {
        return Vec::new();
    };
    records.retain(|r| {
        matching::present(r, &now)
            && package(&r.product)
                .is_ok_and(|i| i.kind != "msi" || matches!(msi::code(&i.sha256), Ok(Some(_))))
    });
    records
}

fn entries() -> impl Iterator<Item = (Product, String)> {
    current().into_iter().map(|r| (r.product, r.menu.bundle))
}

/// Return offline product snapshots paired with their native launchers.
/// Use this on a worker when both are needed, so discovery runs only once.
pub fn installed_entries() -> Vec<(Product, String)> {
    entries().collect()
}

// current() has already verified the MSI cache and matched both entries.
// For EXEs use exactly the same command restrictions as remove().
fn removal_supported(r: &Receipt) -> bool {
    r.product
        .installer
        .as_ref()
        .is_some_and(|i| i.kind == "msi" || commands::remove_exe(r).is_ok())
}

/// Offline snapshot, native launcher and availability of a supported removal
/// command. This does not predict authorization or the command's exit code.
/// remove() independently rechecks the installation before starting WXE.
pub fn installed_actions() -> Vec<(Product, String, bool)> {
    current()
        .into_iter()
        .map(|r| {
            let supported = removal_supported(&r);
            (r.product, r.menu.bundle, supported)
        })
        .collect()
}

/// Product ID, installed version and native application bundle.
pub fn installed() -> Vec<(String, String, String)> {
    entries()
        .map(|(product, bundle)| (product.id, product.version, bundle))
        .collect()
}

/// Offline snapshots. A stale receipt alone never makes an app installed.
pub fn installed_products() -> Vec<Product> {
    entries().map(|(product, _)| product).collect()
}

fn gone(r: &Receipt, now: &[discover::Entry]) -> bool {
    !now.iter().any(|e| {
        e.bundle.eq_ignore_ascii_case(&r.menu.bundle)
            || (!r.registration.key.is_empty() && e.key.eq_ignore_ascii_case(&r.registration.key))
    })
}

// Some EXE uninstallers copy themselves to a temporary directory and
// return before that child removes the original files and registration.
// Only repeat the read-only scan, never the command or authorization.
fn confirm_removal(
    receipt: &Receipt,
    mut scan: impl FnMut() -> Result<Vec<discover::Entry>, &'static str>,
    mut sleep: impl FnMut(u32),
) -> Result<(), &'static str> {
    if gone(receipt, &scan()?) {
        return Ok(());
    }
    for delay in [25, 50, 100, 200, 400, 800, 1600] {
        sleep(delay);
        if gone(receipt, &scan()?) {
            return Ok(());
        }
    }
    Err("Windows removal not confirmed")
}

/// The caller selects an identity. Only the local, freshly matched installation
/// can supply the uninstall target, even if the catalog offers a newer version.
pub fn remove(product: &Product) -> Result<(), &'static str> {
    let _operation = Operation::begin()?;
    if !identity(product) {
        return Err("Invalid Windows product");
    }
    let mut records = storage::all(None)?
        .records
        .into_iter()
        .filter(|r| same(&r.product, product));
    let r = records.next().ok_or("Windows product not installed")?;
    if records.next().is_some() || !matching::present(&r, &discover::scan()?) {
        return Err("Windows installation has changed");
    }
    let i = package(&r.product)?;
    let line = if i.kind == "msi" {
        let code = msi::code(&i.sha256)?.ok_or("Original MSI package not found")?;
        commands::remove_msi(i, &code)?
    } else {
        commands::remove_exe(&r)?
    };
    commands::execute(&line, commands::run)?;
    if i.kind == "msi" {
        if !gone(&r, &discover::scan()?) || msi::code(&i.sha256)?.is_some() {
            return Err("Windows removal not confirmed");
        }
    } else {
        confirm_removal(&r, discover::scan, anyos_std::process::sleep)?;
    }
    storage::forget(&r)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn catalog_ids() {
        let all = crate::bundled();
        assert!(!all.is_empty() && all.iter().all(valid_product));
        for id in ["A..B", "../A", "A.B/../C", "XP000000000001", "X.", "A B.C"] {
            assert!(!identity(&Product {
                id: id.into(),
                source: "winget".into(),
                ..Default::default()
            }));
        }
    }

    #[test]
    fn serialization() {
        let first = Operation::begin().unwrap();
        assert!(Operation::begin().is_err());
        drop(first);
        assert!(Operation::begin().is_ok());
    }

    #[test]
    fn alternate_listing_before_setup() {
        let p = crate::bundled()
            .into_iter()
            .find(|p| p.installer.is_some())
            .unwrap();
        let mut other = p.clone();
        other.id = "XP000000000001".into();
        other.source = "msstore".into();
        let mut digest = other.installer.as_ref().unwrap().sha256.clone();
        digest.replace_range(..1, if digest.starts_with('0') { "1" } else { "0" });
        other.installer.as_mut().unwrap().sha256 = digest;
        let old = Receipt {
            product: p,
            menu: discover::Entry {
                bundle: "/Applications/Example.app".into(),
                ..Default::default()
            },
            registration: discover::Entry {
                key: "HKCU/Example".into(),
                ..Default::default()
            },
        };
        for entry in [&old.menu, &old.registration] {
            assert_eq!(
                preflight(&other, &old, core::slice::from_ref(entry)),
                Err("Already installed from another listing")
            );
        }
        assert_eq!(preflight(&other, &old, &[]), Ok(()));
        other.name = "Other".into();
        assert_eq!(
            preflight(&other, &old, core::slice::from_ref(&old.menu)),
            Ok(())
        );
        other.installer = old.product.installer.clone();
        assert!(preflight(&other, &old, core::slice::from_ref(&old.menu)).is_err());
    }

    #[cfg(feature = "host")]
    #[test]
    fn check_ownership_before_download_and_again_before_setup() {
        let p = crate::bundled().into_iter().find(valid_product).unwrap();
        let menu = discover::Entry {
            bundle: "/Applications/Example.app".into(),
            ..Default::default()
        };
        let other_listing = || {
            let mut product = p.clone();
            product.id = "XP000000000001".into();
            product.source = "msstore".into();
            alloc::vec![Receipt {
                product,
                menu: menu.clone(),
                registration: Default::default(),
            }]
        };
        let payload = || {
            Ok(storage::Payload {
                native: "/example".into(),
                windows: "example".into(),
            })
        };
        let valid = |records| {
            Ok(storage::Inventory {
                records,
                damaged: false,
            })
        };
        let conflict = Some("Already installed from another listing");
        let active = || Ok(alloc::vec![menu.clone()]);
        assert_eq!(
            prepare(
                &p,
                || valid(other_listing()),
                active,
                || panic!("duplicate download")
            )
            .err(),
            conflict
        );
        let mut receipts = [Vec::new(), other_listing()].into_iter();
        assert_eq!(
            prepare(&p, || valid(receipts.next().unwrap()), active, payload).err(),
            conflict
        );
        let mut scans = [Vec::new(), alloc::vec![menu.clone()]].into_iter();
        assert_eq!(
            prepare(
                &p,
                || valid(other_listing()),
                || Ok(scans.next().unwrap()),
                payload
            )
            .err(),
            conflict
        );
        let version = |suffix: &str| {
            let mut product = p.clone();
            product.version.push_str(suffix);
            Receipt {
                product,
                menu: menu.clone(),
                registration: Default::default(),
            }
        };
        for initial in [Vec::new(), alloc::vec![version(".1")]] {
            let mut receipts = [initial, alloc::vec![version(".2")]].into_iter();
            assert_eq!(
                prepare(
                    &p,
                    || valid(receipts.next().unwrap()),
                    || Ok(Vec::new()),
                    payload
                )
                .err(),
                Some("Windows installation has changed")
            );
        }
        prepare(
            &p,
            || valid(alloc::vec![version(".1")]),
            || Ok(Vec::new()),
            payload,
        )
        .unwrap();
        let first = prepare(&p, || valid(Vec::new()), active, payload).unwrap();
        assert_eq!(first.before, [menu]);
        assert!(first.records.is_empty());
    }

    #[cfg(feature = "host")]
    #[test]
    fn unrelated_damage_preserves_verified_upgrades_only() {
        let mut old = crate::bundled().into_iter().find(valid_product).unwrap();
        old.name = "Example".into();
        old.publisher = "Publisher".into();
        old.version = "1.0".into();
        let mut next = old.clone();
        next.version = "2.0".into();
        next.installer.as_mut().unwrap().sha256 = "a".repeat(64);
        let entries = alloc::vec![
            discover::Entry {
                name: old.name.clone(),
                bundle: "/Applications/Example.app".into(),
                target: r"C:\Programs\Example\Example.exe".into(),
                ..Default::default()
            },
            discover::Entry {
                name: old.name.clone(),
                publisher: old.publisher.clone(),
                version: old.version.clone(),
                key: "HKCU/Example".into(),
                ..Default::default()
            }
        ];
        let scan = || Ok(entries.clone());
        let inventory = |records| {
            Ok(storage::Inventory {
                records,
                damaged: true,
            })
        };
        assert_eq!(
            prepare(
                &next,
                || inventory(Vec::new()),
                scan,
                || panic!("unverified download")
            )
            .err(),
            Some("Windows installation has changed")
        );
        prepare(
            &next,
            || inventory(alloc::vec![matching::identify(&old, &[], &entries).unwrap()]),
            scan,
            || {
                Ok(storage::Payload {
                    native: "/example".into(),
                    windows: "example".into(),
                })
            },
        )
        .unwrap();
        next.name = "Other".into();
        let mut mixed = entries.clone();
        mixed.push(discover::Entry {
            name: "Other 1.0".into(),
            key: "HKCU/Other".into(),
            ..Default::default()
        });
        assert_eq!(
            prepare(
                &next,
                || inventory(alloc::vec![matching::identify(&old, &[], &entries).unwrap()]),
                || Ok(mixed.clone()),
                || panic!("conflicting update")
            )
            .err(),
            Some("Windows installation has changed")
        );
    }

    #[test]
    fn delayed_child_removal_requires_both_entries_to_disappear() {
        let r = Receipt {
            product: Product::default(),
            menu: discover::Entry {
                bundle: "/Applications/Example.app".into(),
                ..Default::default()
            },
            registration: discover::Entry {
                key: "HKCU/Example".into(),
                ..Default::default()
            },
        };
        let mut snapshots = [
            alloc::vec![r.menu.clone(), r.registration.clone()],
            alloc::vec![r.registration.clone()],
            Vec::new(),
        ]
        .into_iter();
        let mut delays = Vec::new();
        confirm_removal(&r, || Ok(snapshots.next().unwrap()), |ms| delays.push(ms)).unwrap();
        assert_eq!(delays, [25, 50]);
        for entry in [&r.menu, &r.registration] {
            let mut count = 0;
            assert_eq!(
                confirm_removal(&r, || Ok(alloc::vec![entry.clone()]), |_| count += 1),
                Err("Windows removal not confirmed")
            );
            assert_eq!(count, 7);
        }
        assert_eq!(
            confirm_removal(&r, || Err("scan failed"), |_| panic!()),
            Err("scan failed")
        );
        confirm_removal(&r, || Ok(Vec::new()), |_| panic!()).unwrap();
    }
}
