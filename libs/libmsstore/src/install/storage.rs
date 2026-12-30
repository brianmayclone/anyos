// SPDX-License-Identifier: MIT
//! Private per-account receipts and a separate, short-lived setup directory.
use super::receipt::Receipt;
use alloc::{string::String, vec::Vec};

pub(super) struct Payload {
    pub native: String,
    pub windows: String,
    #[cfg(not(feature = "host"))]
    directory: String,
}

pub(super) use platform::{all, forget, save};

#[cfg(feature = "host")]
mod platform {
    use super::*;
    const UNAVAILABLE: &str = "Windows installation storage is unavailable on the host";

    pub fn all() -> Result<Vec<Receipt>, &'static str> {
        Err(UNAVAILABLE)
    }
    pub fn save(_: &Receipt) -> Result<(), &'static str> {
        Err(UNAVAILABLE)
    }
    pub fn forget(_: &Receipt) -> Result<(), &'static str> {
        Err(UNAVAILABLE)
    }
    impl Payload {
        pub fn fresh(_: bool) -> Result<Self, &'static str> {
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

    fn location(downloads: bool) -> Result<String> {
        let account = user_dirs::account().ok_or(UNSAFE)?;
        folder("/Users", 0)?;
        folder(account.home(), process::getuid())?;
        let mut path = String::from(account.home());
        if downloads {
            // WXE maps this folder into C:\Users\NAME. For root the shared
            // user folders belong to the administrator's Linux identity.
            path.push_str("/Downloads");
            folder(&path, account.owner())?;
        }
        path.push_str("/.msstore");
        Ok(path)
    }

    fn root(downloads: bool) -> Result<String> {
        let path = location(downloads)?;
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
        private(path, 0)?;
        discover::read(path, 128 * 1024).ok_or(INVALID)
    }

    fn load(path: &str, name: &str) -> Result<Receipt> {
        let r = receipt::decode(&read(path)?).ok_or(INVALID)?;
        if filename(&r)? != name {
            return Err(INVALID);
        }
        Ok(r)
    }

    pub fn all() -> Result<Vec<Receipt>> {
        let dir = root(false)?;
        let mut receipts = Vec::new();
        for entry in fs::read_dir(&dir).map_err(|_| UNSAFE)? {
            let name = entry.name;
            if !name.ends_with(SUFFIX) {
                continue;
            }
            if entry.is_symlink || entry.file_type != 0 || name.contains(['/', '\\', '\0']) {
                return Err(INVALID);
            }
            receipts.push(load(&format!("{dir}/{name}"), &name)?);
        }
        Ok(receipts)
    }

    pub fn save(r: &Receipt) -> Result<()> {
        let name = filename(r)?;
        let data = receipt::encode(r).ok_or(INVALID)?;
        let dir = root(false)?;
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
        let path = format!("{}/{name}", root(false)?);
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
        pub fn fresh(msi: bool) -> Result<Self> {
            let account = user_dirs::account().ok_or(UNSAFE)?;
            let directory = unique(&root(true)?)?;
            let ext = if msi { "msi" } else { "exe" };
            let native = format!("{directory}/setup.{ext}");
            let shown = user_dirs::windows::shown(&native, &account).ok_or(UNSAFE)?;
            let windows = format!("C:{}", shown.replace('/', "\\"));
            if native.len() >= 256 || windows.encode_utf16().count() >= 260 {
                return Err(UNSAFE);
            }
            make_private(&directory, true)?;
            Ok(Self {
                native,
                windows,
                directory,
            })
        }
    }

    impl Drop for Payload {
        fn drop(&mut self) {
            let Ok(parent) = location(true) else { return };
            if self
                .directory
                .rsplit_once('/')
                .is_some_and(|(dir, _)| dir == parent)
                && private(&parent, 1).is_ok()
                && private(&self.directory, 1).is_ok()
                && matches!(
                    self.native.strip_prefix(&self.directory),
                    Some("/setup.exe" | "/setup.msi")
                )
            {
                fs::unlink(&self.native);
                // Only an empty directory may be removed.
                fs::unlink(&self.directory);
            }
        }
    }
}
