//! An app runs once for each user, as on Android: two processes would overwrite
//! each other's settings and databases. A second start hands its files to the
//! first one. The lock belongs to the kernel and ends with the process.

use anyos_std::{format, fs, process, sys, String, Vec};

/// How long a start waits for an app that is just closing or busy.
const WAIT_MS: u32 = 10_000;

pub struct Running {
    /// None if nothing can be written here. The app starts all the same.
    lock: Option<fs::File>,
    dir: String,
    package: String,
}

impl Running {
    /// Keep a closed app from starting while its package is replaced.
    /// None if it runs. The start of the app waits for the end of this.
    pub fn closed(package: &str) -> Option<fs::File> {
        let dir = format!("{}/running", libaxe::store_dir()?);
        fs::mkdir(&dir);
        let path = format!("{dir}/{package}");
        if fs::stat(&path, &mut [0; 7]) != 0 {
            fs::write_bytes(&path, b"").ok()?;
        }
        fs::File::open_with(&path, fs::O_EXLOCK).ok()
    }

    /// Keep a second installer window from working at the same time. None if
    /// there is one.
    pub fn installer() -> Option<Option<fs::File>> {
        let Some(store) = libaxe::store_dir() else { return Some(None) };
        fs::mkdir(&store);
        // No package has a name without a dot.
        match Self::closed("installer") {
            Some(lock) => Some(Some(lock)),
            // Without the file nothing is locked. Installing says what is wrong.
            None if fs::stat(&format!("{store}/running/installer"), &mut [0; 7]) != 0 => Some(None),
            None => None,
        }
    }

    /// Become the running app. None if another process is and took `file`,
    /// which is a path, `--share ` and paths, or nothing to show the window.
    pub fn enter(package: &str, file: &str) -> Result<Option<Self>, String> {
        let dir = libaxe::store_dir().map(|store| {
            fs::mkdir(&store);
            format!("{store}/running")
        }).unwrap_or_default();
        fs::mkdir(&dir);
        let path = format!("{dir}/{package}");
        let mut stat = [0; 7];
        if fs::stat(&path, &mut stat) != 0 && fs::write_bytes(&path, b"").is_err() {
            return Ok(Some(Self { lock: None, dir, package: package.into() }));
        }
        let lock = || fs::File::open_with(&path, fs::O_EXLOCK).ok();
        let own = |lock| Ok(Some(Self { lock: Some(lock), dir: dir.clone(), package: package.into() }));
        if let Some(lock) = lock() {
            return own(lock).map(|running| running.inspect(|r| drop(r.requests())));
        }
        let request = format!("{path}.{}", process::getpid());
        let part = format!("{request}-");
        if fs::write_bytes(&part, file.as_bytes()).is_err() || fs::rename(&part, &request) != 0 {
            return Err("The app is already open.".into());
        }
        let start = sys::uptime_ms();
        while sys::uptime_ms().wrapping_sub(start) < WAIT_MS {
            process::sleep(50);
            if fs::stat(&request, &mut stat) != 0 {
                return Ok(None);
            }
            // The app has ended without looking.
            if let Some(lock) = lock() {
                fs::unlink(&request);
                return own(lock);
            }
        }
        fs::unlink(&request);
        Err("The app is already open, but does not respond.".into())
    }

    /// Run without a window. None if the app already runs. A start by the user
    /// waits until this has ended, see `wanted`.
    pub fn unseen(package: &str) -> Option<Self> {
        let dir = format!("{}/running", libaxe::store_dir()?);
        Some(Self { lock: Some(Self::closed(package)?), dir, package: package.into() })
    }

    /// Use the same lock as replacement and removal throughout the session.
    pub fn installed(&self) -> Result<crate::apps::Record, String> {
        self.lock.as_ref().ok_or("The app could not be locked.")?;
        crate::apps::verified(&self.package)
    }

    /// Whether another start waits.
    pub fn wanted(&self) -> bool {
        !self.waiting().is_empty()
    }

    /// What other starts have asked for since the last call.
    pub fn requests(&self) -> Vec<String> {
        self.waiting().into_iter()
            .filter_map(|path| {
                let text = fs::read_to_string(&path).ok();
                fs::unlink(&path);
                text
            })
            .collect()
    }

    fn waiting(&self) -> Vec<String> {
        if self.lock.is_none() {
            return Vec::new();
        }
        let Ok(items) = fs::read_dir(&self.dir) else { return Vec::new() };
        items.into_iter()
            .filter(|item| {
                // No part of a package name begins with a digit.
                item.name.strip_prefix(self.package.as_str()).and_then(|rest| rest.strip_prefix('.'))
                    .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
            })
            .map(|item| format!("{}/{}", self.dir, item.name))
            .collect()
    }
}
