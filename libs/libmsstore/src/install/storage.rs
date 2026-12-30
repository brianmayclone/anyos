// SPDX-License-Identifier: MIT
//! Private per-account receipts and a separate, short-lived setup directory.
use super::receipt::Receipt;
use alloc::{string::String, vec::Vec};

mod filename;

fn receipt_stem(name: &str) -> Option<&str> {
    let (stem, suffix) = name.rsplit_once('.')?;
    suffix.eq_ignore_ascii_case("receipt").then_some(stem)
}

fn owns_filename(p: &crate::Product, name: &str) -> bool {
    receipt_stem(name)
        .and_then(|stem| stem.split_once('.'))
        .is_some_and(|(source, id)| {
            source.eq_ignore_ascii_case(&p.source) && id.eq_ignore_ascii_case(&p.id)
        })
}

#[test]
fn damaged_receipt_is_bound_to_source_and_entire_id() {
    let p = crate::Product {
        id: "Example.Tool".into(),
        source: "winget".into(),
        name: "Example".into(),
        ..Default::default()
    };
    assert!(owns_filename(&p, "winget.Example.Tool.receipt"));
    assert!(owns_filename(&p, "WINGET.example.tool.RECEIPT"));
    for name in [
        "msstore.Example.Tool.receipt",
        "winget.Example.Tool.Beta.receipt",
        "winget.Example.Tool.partial",
        "é",
    ] {
        assert!(!owns_filename(&p, name));
    }
    let entry = super::discover::Entry {
        name: "Example 1.0 (x64)".into(),
        ..Default::default()
    };
    assert!(super::matching::possible_owner(&p, &[entry], None));
    assert!(!super::matching::possible_owner(&p, &[], None));
}

pub(super) struct Inventory {
    pub records: Vec<Receipt>,
    pub damaged: bool,
}

pub(super) struct Payload {
    pub native: String,
    pub windows: String,
    #[cfg(not(feature = "host"))]
    directory: String,
    #[cfg(not(feature = "host"))]
    name: String,
}

pub(super) use platform::{all, forget, save};

#[cfg(feature = "host")]
mod platform {
    use super::*;
    const UNAVAILABLE: &str = "Windows installation storage is unavailable on the host";

    pub fn all(_: Option<&crate::Product>) -> Result<Inventory, &'static str> {
        Err(UNAVAILABLE)
    }
    pub fn save(_: &Receipt) -> Result<(), &'static str> {
        Err(UNAVAILABLE)
    }
    pub fn forget(_: &Receipt) -> Result<(), &'static str> {
        Err(UNAVAILABLE)
    }
    impl Payload {
        pub fn fresh(_: &crate::Installer) -> Result<Self, &'static str> {
            Err(UNAVAILABLE)
        }
    }
}

#[cfg(not(feature = "host"))]
mod platform {
    use super::super::{discover, matching, receipt, valid_product};
    use super::*;
    use alloc::format;
    use anyos_std::{
        error::Error,
        fs::{self, Write},
        process, sys, user_dirs,
    };

    type Result<T> = core::result::Result<T, &'static str>;
    const PRIVATE: u16 = 0xf00;
    const UNSAFE: &str = "Cannot secure private Microsoft Store folder";
    const INVALID: &str = "Invalid Microsoft Store receipt";
    const WRITE: &str = "Cannot save Microsoft Store receipt";
    const SUFFIX: &str = ".receipt";

    fn stat(path: &str) -> Result<Option<[u32; 7]>> {
        if path.len() > fs::PATH_MAX {
            return Err(UNSAFE);
        }
        let mut info = [0; 7];
        match fs::lstat_result(path, &mut info) {
            Ok(_) if info[2] & 1 == 0 => Ok(Some(info)),
            Err(Error::NotFound) => Ok(None),
            _ => Err(UNSAFE),
        }
    }

    fn folder(path: &str, owner: u16) -> Result<()> {
        match stat(path)? {
            Some([1, _, _, uid, ..]) if uid == owner as u32 => Ok(()),
            _ => Err(UNSAFE),
        }
    }

    fn private(path: &str, kind: u32) -> Result<usize> {
        let [ty, size, _, uid, _, mode, _] = stat(path)?.ok_or(UNSAFE)?;
        if ty != kind || uid != process::getuid() as u32 || mode as u16 != PRIVATE {
            return Err(UNSAFE);
        }
        Ok(size as usize)
    }

    fn make_private(path: &str, fresh: bool) -> Result<()> {
        if stat(path)?.is_none() {
            if fs::mkdir(path) != 0 || fs::chmod(path, PRIVATE) != 0 {
                return Err(UNSAFE);
            }
            private(path, 1)?;
            // Nothing may have appeared while the initial permissions applied.
            if fs::read_dir(path)
                .map_err(|_| UNSAFE)?
                .any(|e| !matches!(e.name.as_str(), "." | ".."))
            {
                return Err(UNSAFE);
            }
        } else if fresh {
            return Err(UNSAFE);
        } else {
            private(path, 1)?;
        }
        Ok(())
    }

    fn location() -> Result<String> {
        let account = user_dirs::account().ok_or(UNSAFE)?;
        folder("/Users", 0)?;
        folder(account.home(), process::getuid())?;
        // A shared Downloads folder may be owned by a different runtime UID.
        // Keep both receipts and staging directories under our own private root.
        Ok(format!("{}/.msstore", account.home()))
    }

    fn root() -> Result<String> {
        let path = location()?;
        make_private(&path, false)?;
        Ok(path)
    }

    fn unique(parent: &str) -> Result<String> {
        let mut salt = [0; 8];
        if !sys::random_strong(&mut salt) {
            return Err(UNSAFE);
        }
        Ok(format!("{parent}/stage-{:016x}", u64::from_le_bytes(salt)))
    }

    fn filename(r: &Receipt) -> Result<String> {
        let p = &r.product;
        if !valid_product(p)
            || !matching::present(r, &[r.menu.clone(), r.registration.clone()])
            || !p.source.bytes().all(|b| b.is_ascii_alphanumeric())
            || !p
                .id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b'+'))
        {
            return Err(INVALID);
        }
        let name = format!("{}.{}{SUFFIX}", p.source, p.id);
        if name.len() > 255 {
            return Err(INVALID);
        }
        Ok(name)
    }

    fn read(path: &str) -> Result<Vec<u8>> {
        let size = private(path, 0)?;
        if size == 0 || size > 128 * 1024 {
            return Err(INVALID);
        }
        discover::read(path, 128 * 1024).ok_or(UNSAFE)
    }

    fn load(path: &str, name: &str) -> Result<Receipt> {
        let r = receipt::decode(&read(path)?).ok_or(INVALID)?;
        if filename(&r)? != name {
            return Err(INVALID);
        }
        Ok(r)
    }

    pub fn all(installing: Option<&crate::Product>) -> Result<Inventory> {
        let dir = root()?;
        let mut receipts = Vec::new();
        let mut damaged = false;
        for entry in fs::read_dir(&dir).map_err(|_| UNSAFE)? {
            let name = entry.name;
            if receipt_stem(&name).is_none() {
                continue;
            }
            if entry.is_symlink || entry.file_type != 0 || name.contains(['/', '\\', '\0']) {
                return Err(INVALID);
            }
            match load(&format!("{dir}/{name}"), &name) {
                Ok(r) => receipts.push(r),
                Err(INVALID) => {
                    // Preserve the damaged file. Never let it authorize a
                    // removal or let setup overwrite its own broken record.
                    anyos_std::println!("Store: ignoring an invalid Windows installation receipt");
                    if installing.is_some_and(|p| owns_filename(p, &name)) {
                        return Err("Windows installation has changed");
                    }
                    damaged = true;
                }
                Err(error) => return Err(error),
            }
        }
        Ok(Inventory {
            records: receipts,
            damaged,
        })
    }

    pub fn save(r: &Receipt) -> Result<()> {
        let name = filename(r)?;
        let data = receipt::encode(r).ok_or(INVALID)?;
        let dir = root()?;
        let target = format!("{dir}/{name}");
        let replace = stat(&target)?.is_some();
        if target.len() >= 256 {
            return Err(INVALID);
        }
        if replace {
            load(&target, &name)?;
        }
        let stage = unique(&dir)?;
        if stat(&stage)?.is_some() {
            return Err(WRITE);
        }
        let mut file =
            fs::File::open_with(&stage, fs::O_CREATE | fs::O_WRITE).map_err(|_| WRITE)?;
        let result = (|| {
            if fs::chmod(&stage, PRIVATE) != 0 || private(&stage, 0)? != 0 {
                return Err(WRITE);
            }
            file.write_all(&data).map_err(|_| WRITE)?;
            if !fs::fsync(file.fd() as i32) {
                return Err(WRITE);
            }
            file.finish().map_err(|_| WRITE)?;
            if read(&stage)? != data {
                return Err(WRITE);
            }
            if replace {
                if fs::rename(&stage, &target) != 0 {
                    return Err(WRITE);
                }
            } else {
                fs::rename_new(&stage, &target).map_err(|_| WRITE)?;
            }
            Ok(())
        })();
        if result.is_err() {
            fs::unlink(&stage);
        }
        result
    }

    pub fn forget(r: &Receipt) -> Result<()> {
        let name = filename(r)?;
        let path = format!("{}/{name}", root()?);
        // Never discard a different snapshot that has since replaced this one.
        if read(&path)? != receipt::encode(r).ok_or(INVALID)? {
            return Err(INVALID);
        }
        if fs::unlink(&path) != 0 {
            return Err("Cannot remove Microsoft Store receipt");
        }
        Ok(())
    }

    impl Payload {
        pub fn fresh(installer: &crate::Installer) -> Result<Self> {
            let account = user_dirs::account().ok_or(UNSAFE)?;
            let directory = unique(&root()?)?;
            let name = filename::choose(
                &installer.url,
                installer.kind == "msi",
                254usize.saturating_sub(directory.len()),
            );
            let native = format!("{directory}/{name}");
            let shown = user_dirs::windows::named(&native, Some(&account));
            let windows = format!("C:{}", shown.replace('/', "\\"));
            if native.len() >= 256 || windows.encode_utf16().count() >= 260 {
                return Err(UNSAFE);
            }
            make_private(&directory, true)?;
            Ok(Self {
                native,
                windows,
                directory,
                name: name.into(),
            })
        }
    }

    impl Drop for Payload {
        fn drop(&mut self) {
            let Ok(parent) = location() else { return };
            if self
                .directory
                .rsplit_once('/')
                .is_some_and(|(dir, _)| dir == parent)
                && private(&parent, 1).is_ok()
                && private(&self.directory, 1).is_ok()
                && filename::bound(&self.native, &self.directory, &self.name)
            {
                fs::unlink(&self.native);
                // Only an empty directory may be removed.
                fs::unlink(&self.directory);
            }
        }
    }
}
