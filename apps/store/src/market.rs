//! Optional Microsoft catalog for the Store's search page. Only the explicit
//! search action starts a worker. Local WinGet products are independent of
//! this setting and remain available even if a request fails.

use crate::apkg::PackageInfo;
use alloc::{boxed::Box, string::String, vec::Vec};
use anyos_std::{process::Thread, sys::uptime_ms};
use core::{
    ptr,
    sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, Ordering},
};
use libmsstore::Product;

const KEY: &str = "store_microsoft_search";
const TIMEOUT_MS: u32 = 25_000;
const OFFLINE: &str = "Microsoft Store unavailable";
const TIMEOUT: &str = "Microsoft Store search timed out";

static WANTED: AtomicBool = AtomicBool::new(false);
static START: AtomicU32 = AtomicU32::new(0);
static REQUEST: AtomicPtr<String> = AtomicPtr::new(ptr::null_mut());
static RESPONSE: AtomicPtr<Vec<Product>> = AtomicPtr::new(ptr::null_mut());

fn expired() -> bool {
    uptime_ms().wrapping_sub(START.load(Ordering::Acquire)) >= TIMEOUT_MS
}

fn wanted() -> bool {
    WANTED.load(Ordering::Acquire) && !expired()
}

// Thread::spawn takes a plain function pointer. The single Store window starts
// at most one worker and joins it before reusing either slot.
fn take<T>(slot: &AtomicPtr<T>) -> Option<T> {
    let ptr = slot.swap(ptr::null_mut(), Ordering::AcqRel);
    // SAFETY: the swap transfers sole ownership of a Box::into_raw allocation.
    (!ptr.is_null()).then(|| unsafe { *Box::from_raw(ptr) })
}

fn worker() {
    let Some(query) = take(&REQUEST) else { return };
    if !wanted() {
        return;
    }
    if let Ok(products) = libmsstore::search(&query, "DE", wanted) {
        if wanted() {
            RESPONSE.store(Box::into_raw(Box::new(products)), Ordering::Release);
        }
    }
}

pub struct Market {
    pub enabled: bool,
    thread: Option<Thread>,
    query: String,
    pub message: &'static str,
    pub products: Vec<Product>,
}

impl Market {
    pub fn new() -> Self {
        Self {
            enabled: libconf_schema::profile("store")
                .read_bool(KEY)
                .unwrap_or(true),
            thread: None,
            query: String::new(),
            message: "",
            products: Vec::new(),
        }
    }

    pub fn enable(&mut self, value: bool) -> bool {
        if libconf_schema::profile("store")
            .write_bool(KEY, value)
            .is_err()
        {
            return false;
        }
        self.enabled = value;
        self.clear();
        true
    }

    /// Call when leaving the search page or changing the query.
    pub fn clear(&mut self) {
        WANTED.store(false, Ordering::Release);
        self.products.clear();
        self.message = "";
        self.query.clear();
    }

    pub fn busy(&self) -> bool {
        self.thread.is_some()
    }

    /// Call only from the "Search Microsoft Store" button. Never queue a
    /// second submission behind a cancelled request.
    pub fn start(&mut self, query: &str) {
        if !self.enabled || self.busy() {
            return;
        }
        self.clear();
        if query.trim().is_empty() {
            return;
        }
        if query.len() > 256 || query.chars().any(char::is_control) {
            self.message = "Enter a shorter search term without line breaks";
            return;
        }
        self.query = query.into();
        self.message = "Searching Microsoft Store…";
        START.store(uptime_ms(), Ordering::Release);
        WANTED.store(true, Ordering::Release);
        REQUEST.store(
            Box::into_raw(Box::new(self.query.clone())),
            Ordering::Release,
        );
        self.thread = Thread::spawn_with_stack(worker, 1024 * 1024, "store-search").ok();
        if self.thread.is_none() {
            WANTED.store(false, Ordering::Release);
            drop(take(&REQUEST));
            self.message = OFFLINE;
        }
    }

    /// Poll even after cancellation so that the next click can start a worker.
    /// Returns true for changes to products, message or button availability.
    pub fn poll(&mut self, query: &str) -> bool {
        let changed = !self.query.is_empty() && (!self.enabled || self.query != query);
        if changed {
            self.clear();
        }
        let Some(thread) = &mut self.thread else {
            return changed;
        };
        let timeout = WANTED.load(Ordering::Acquire) && expired();
        if timeout {
            WANTED.store(false, Ordering::Release);
            self.message = TIMEOUT;
        }
        if thread.try_join().is_none() {
            return changed || timeout;
        }
        self.thread = None;
        drop(take(&REQUEST));
        let reply = take(&RESPONSE);
        if !WANTED.swap(false, Ordering::AcqRel) {
            return true;
        }
        self.message = match reply {
            None => OFFLINE,
            Some(products) => {
                self.products = products;
                if self.products.is_empty() {
                    "No free Microsoft Store results"
                } else {
                    "Microsoft Store included"
                }
            }
        };
        true
    }
}

/// Convert online and bundled metadata alike. Installation state is resolved
/// separately from the local inventory, never inferred from an online record.
pub fn package(product: &Product) -> PackageInfo {
    let category = match product.category.as_str() {
        "Developer tools" => "dev",
        "Photo & video" => "graphics",
        "Music" | "Entertainment" => "media",
        "Business" | "Productivity" => "office",
        "Social" | "Communication" => "net",
        "Education" => "education",
        "Games" => "games",
        "Tools" | "Utilities & tools" => "utils",
        "editor" | "graphics" | "media" | "net" | "office" | "utils" => product.category.as_str(),
        _ => "misc",
    };
    PackageInfo {
        windows: Some(crate::catalog::WindowsSource { id: product.id.clone(), link: None }),
        product: Some(Box::new(product.clone())),
        linux: None,
        android: None,
        mac: None,
        name: product.name.clone(),
        description: if product.source == "winget" {
            anyos_std::i18n::t(&product.description).into()
        } else {
            product.description.clone()
        },
        version: product.version.clone(),
        bundle: None,
        present: false,
        outdated: false,
        category: category.into(),
        pkg_type: if product.source == "winget" {
            "WinGet"
        } else {
            "Microsoft Store"
        }
        .into(),
        size: product.size,
        size_installed: 0,
        depends: Vec::new(),
        filename: String::new(),
    }
}

/// Resolve installed editions only against the library's verified receipts.
/// The path identifies the menu shortcut, whose WXE ID is not a product ID.
#[derive(Default)]
pub struct Inventory {
    offline: Vec<Product>,
    installed: Vec<(String, String, String)>,
    removable: Vec<String>,
}

impl Inventory {
    pub fn installed_version(&self, pkg: &PackageInfo) -> Option<&str> {
        let product = pkg.product.as_ref()?;
        let path = pkg.bundle.as_deref()?;
        crate::windows_choices::installed_version(&self.installed, &product.id, path)
    }

    pub fn can_remove(&self, product: &Product) -> bool {
        self.removable.contains(&product.id)
    }

    pub fn reload(&mut self, packages: &mut Vec<PackageInfo>) {
        let entries = libmsstore::installed_actions();
        self.removable.clear();
        self.installed.clear();
        self.offline.clear();
        for (product, path, removable) in entries {
            if removable {
                self.removable.push(product.id.clone());
            }
            self.installed
                .push((product.id.clone(), product.version.clone(), path));
            self.offline.push(product);
        }
        packages.retain(|p| {
            p.windows.is_none()
                || !self.installed.iter().any(|(id, _, path)| {
                    p.bundle.as_ref() == Some(path) && self.offline.iter().any(|app| &app.id == id)
                })
        });
        self.offline.extend(
            libmsstore::bundled()
                .into_iter()
                .filter(|p| crate::windows_choices::snapshot_available(&p.id, &p.version)),
        );
    }

    pub fn append(&self, packages: &mut Vec<PackageInfo>, online: &[Product]) {
        use crate::windows_choices::{choose, Offer};
        let items: Vec<_> = self.offline.iter().chain(online).collect();
        let offers: Vec<_> = items
            .iter()
            .map(|p| Offer {
                id: &p.id,
                version: &p.version,
                installable: p.installer.is_some(),
            })
            .collect();
        for c in choose(&offers, &self.installed) {
            let mut pkg = package(items[c.index]);
            pkg.present = c.bundle.is_some();
            pkg.bundle = c.bundle.map(String::from);
            pkg.outdated = c.outdated;
            if let Some(category) =
                crate::identity::category(crate::identity::Platform::Windows, pkg.source_id().1)
            {
                pkg.category = category.into();
            }
            packages.push(pkg);
        }
    }
}
