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

/// Download into a new account-private folder. Keep the payload until WXE has
/// waited for setup and synchronized its shortcuts, including on cancellation.
pub fn install(product: &Product, progress: fn(u32, u32)) -> Result<(), &'static str> {
    let _operation = Operation::begin()?;
    let i = package(product)?;
    let records = storage::all()?;
    let payload = storage::Payload::fresh(i.kind == "msi")?;
    crate::download(i, &payload.native, progress)?;
    let before = discover::scan()?;
    for old in records.iter().filter(|r| same(&r.product, product)) {
        if matching::present(old, &before)
            && package(&old.product)?
                .sha256
                .eq_ignore_ascii_case(&i.sha256)
        {
            return Err("Already installed");
        }
    }
    let line = commands::setup(i, &payload.native, &payload.windows)?;
    commands::execute(&line, commands::run)?;
    let after = discover::scan()?;
    if i.kind == "msi" && msi::code(&i.sha256)?.is_none() {
        return Err("Windows Installer package was not registered");
    }
    let mut r = matching::identify(product, &before, &after)?;
    if records
        .iter()
        .any(|old| !same(&old.product, product) && old.menu.bundle == r.menu.bundle)
    {
        return Err("Another product owns this shortcut");
    }
    if r.product.version.is_empty() {
        r.product.version = r.registration.version.clone();
    }
    storage::save(&r)
}

fn current() -> Vec<Receipt> {
    let Ok(mut records) = storage::all() else {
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

/// Product ID, installed version and native application bundle.
pub fn installed() -> Vec<(String, String, String)> {
    current()
        .into_iter()
        .map(|r| (r.product.id, r.product.version, r.menu.bundle))
        .collect()
}

/// Offline snapshots. A stale receipt alone never makes an app installed.
pub fn installed_products() -> Vec<Product> {
    current().into_iter().map(|r| r.product).collect()
}

fn gone(r: &Receipt, now: &[discover::Entry]) -> bool {
    !now.iter().any(|e| {
        e.bundle.eq_ignore_ascii_case(&r.menu.bundle)
            || (!r.registration.key.is_empty() && e.key.eq_ignore_ascii_case(&r.registration.key))
    })
}

/// The caller selects an identity. Only the local, freshly matched installation
/// can supply the uninstall target, even if the catalog offers a newer version.
pub fn remove(product: &Product) -> Result<(), &'static str> {
    let _operation = Operation::begin()?;
    if !identity(product) {
        return Err("Invalid Windows product");
    }
    let mut records = storage::all()?
        .into_iter()
        .filter(|r| same(&r.product, product));
    let r = records.next().ok_or("Windows product not installed")?;
    if records.next().is_some() || !matching::present(&r, &discover::scan()?) {
        return Err("Windows installation has changed");
    }
    let i = package(&r.product)?;
    let line = if i.kind == "msi" {
        let code = msi::code(&i.sha256)?.ok_or("Original MSI package not found")?;
        commands::remove_msi(&code)
    } else {
        commands::remove_exe(&r)?
    };
    commands::execute(&line, commands::run)?;
    if !gone(&r, &discover::scan()?) || (i.kind == "msi" && msi::code(&i.sha256)?.is_some()) {
        return Err("Windows removal not confirmed");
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
}
