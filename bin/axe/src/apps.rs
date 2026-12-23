//! Installed Android apps of one account. The APK lies where the Linux
//! container can read it, the record of what was verified in the private
//! store of the account. Each app has its own data folder.
extern crate alloc;
use crate::{repo, session, signature};
use anyos_std::{format, fs, process, String, Vec};
use libaxe::ManifestInfo;
use libtls::crypto::sha256::sha256;
use libzip::zip::ZipReader;

pub const LIMIT: usize = 512 << 20;
const SDK: u32 = 34;
/// Native rights, four bits each for owner, group and others.
const PRIVATE: u16 = 0xF00;
const READABLE: u16 = 0xF11;
type Result<T> = core::result::Result<T, String>;

/// Whether the general Android runtime is present.
pub fn ready() -> bool {
    let mut info = [0; 7];
    fs::lstat(&format!("{}{}/enter", session::ROOTFS, session::BASE), &mut info) == 0
        && fs::lstat(&format!("{}{}/tree/system/framework/axe.jar", session::ROOTFS, session::BASE), &mut info) == 0
}

/// A package whose signature and requirements were checked.
pub struct Checked {
    pub manifest: ManifestInfo,
    pub signer: String,
    pub digest: String,
    bytes: Vec<u8>,
}

impl Checked {
    pub fn from_bytes(bytes: Vec<u8>) -> Result<Self> {
        let zip = ZipReader::parse(bytes).ok_or("This file is not an Android package.")?;
        let xml = repo::member(&zip, "AndroidManifest.xml", 4 << 20).ok_or("This file is not an Android package.")?;
        let manifest = libaxe::manifest_info(&xml).ok_or("The description of this app is damaged.")?;
        if !repo::valid_id(&manifest.package) {
            return Err("The name of this package is invalid.".into());
        }
        let signer = signature::publisher(&zip, manifest.target)?;
        if manifest.split {
            return Err("This file is only one part of an app. Choose the complete APK.".into());
        }
        if manifest.min > SDK {
            return Err("This app needs a newer version of Android.".into());
        }
        let native = |abi: &str| zip.entries.iter().any(|e| {
            e.name.strip_prefix("lib/").and_then(|n| n.strip_prefix(abi)).is_some_and(|n| n.starts_with('/') && n.ends_with(".so"))
        });
        if !native("x86_64") {
            if native("arm64-v8a") || native("armeabi-v7a") || native("armeabi") {
                return Err("This app is only made for ARM processors. Those apps do not run yet.".into());
            }
            if native("x86") {
                return Err("This app is only made for 32-bit processors.".into());
            }
        }
        let digest = repo::hex(&sha256(&zip.data));
        Ok(Self { manifest, signer, digest, bytes: zip.data })
    }

    pub fn size(&self) -> usize {
        self.bytes.len()
    }
}

/// What was verified when the app was installed.
pub struct Record {
    pub id: String,
    pub title: String,
    pub version: String,
    pub code: u64,
    pub signer: String,
    pub digest: String,
}

impl Record {
    fn write(&self) -> String {
        format!(
            "id={}\ntitle={}\nversion={}\ncode={}\nsigner={}\ndigest={}\n",
            self.id, self.title, self.version, self.code, self.signer, self.digest
        )
    }
    fn parse(text: &str) -> Option<Self> {
        let get = |name: &str| {
            text.lines().find_map(|l| l.strip_prefix(name)?.strip_prefix('=')).map(String::from)
        };
        let record = Self {
            id: get("id")?,
            title: get("title")?,
            version: get("version")?,
            code: get("code")?.parse().ok()?,
            signer: get("signer")?,
            digest: get("digest")?,
        };
        (repo::valid_id(&record.id) && record.digest.len() == 64).then_some(record)
    }
}

fn info(path: &str) -> Option<[u32; 7]> {
    let mut data = [0; 7];
    (fs::lstat(path, &mut data) == 0).then_some(data)
}
fn is_file(path: &str) -> bool {
    info(path).is_some_and(|s| s[0] == 0 && s[2] & 1 == 0)
}
fn is_folder(path: &str) -> bool {
    info(path).is_some_and(|s| s[0] == 1 && s[2] & 1 == 0)
}

fn folder(path: &str, mode: u16) -> Result<()> {
    if info(path).is_none() && fs::mkdir(path) == 0 {
        fs::chmod(path, mode);
    }
    if is_folder(path) { Ok(()) } else { Err("The folder for Android apps is not available.".into()) }
}

/// The account's folder as the Linux side names it.
fn home() -> String {
    format!("/home/axe-{}", process::getuid())
}
fn native(path: &str) -> String {
    format!("{}{path}", session::ROOTFS)
}
fn package_file(id: &str) -> String {
    format!("{}/.apps/{id}.apk", home())
}
fn record_file(id: &str) -> Result<String> {
    Ok(format!("{}/apps/{id}.conf", libaxe::store_dir().ok_or("Your home folder is not available.")?))
}

pub fn find(id: &str) -> Option<Record> {
    let text = fs::read_to_string(&record_file(id).ok()?).ok()?;
    Record::parse(&text).filter(|r| r.id == id && is_file(&native(&package_file(id))))
}

/// Replace a file only by its complete successor.
fn publish(path: &str, bytes: &[u8], mode: u16) -> Result<()> {
    let part = format!("{path}.part");
    if info(&part).is_some() && fs::unlink(&part) != 0 {
        return Err("The app could not be saved.".into());
    }
    if fs::write_bytes(&part, bytes).is_err() || fs::chmod(&part, mode) != 0 || !settled(|| fs::rename(&part, path) == 0) {
        fs::unlink(&part);
        return Err("The app could not be saved. Check the free space.".into());
    }
    Ok(())
}

/// A checked package in the account's store, ready to replace its predecessor.
pub struct Prepared {
    record: Record,
    pub icon: Option<Vec<u8>>,
    /// Version that is installed now.
    pub previous: Option<String>,
    pub size: usize,
    staged: String,
    done: bool,
}
impl Prepared {
    pub fn id(&self) -> &str {
        &self.record.id
    }
    pub fn title(&self) -> &str {
        &self.record.title
    }
    pub fn version(&self) -> &str {
        &self.record.version
    }
}
impl Drop for Prepared {
    fn drop(&mut self) {
        if !self.done {
            settled(|| fs::unlink(&self.staged) == 0);
        }
    }
}

/// Stage a package and ask the runtime for its name and icon.
pub fn prepare(app: Checked) -> Result<Prepared> {
    if !ready() {
        return Err("The Android runtime is not installed.".into());
    }
    let id = app.manifest.package.clone();
    if id.len() > 150 {
        return Err("The name of this package is too long.".into());
    }
    let old = find(&id);
    if let Some(old) = &old {
        if old.signer != app.signer {
            return Err("The installed app comes from a different publisher. Remove it first.".into());
        }
        if old.code > app.manifest.code {
            return Err("A newer version of this app is already installed.".into());
        }
    }
    let shared = if process::getuid() == 0 { READABLE } else { PRIVATE };
    folder(&native(&home()), shared)?;
    folder(&native(&format!("{}/.apps", home())), shared)?;
    let staged = native(&format!("{}/.apps/{id}.new", home()));
    publish(&staged, &app.bytes, READABLE)?;
    let version = app.manifest.version.as_deref().unwrap_or("");
    let mut prepared = Prepared {
        size: app.bytes.len(),
        record: Record {
            title: id.clone(),
            version: version.chars().filter(|c| !c.is_control()).take(40).collect(),
            code: app.manifest.code,
            signer: app.signer,
            digest: app.digest,
            id,
        },
        icon: None,
        previous: old.map(|o| o.version),
        staged,
        done: false,
    };
    let (title, icon) = session::describe(prepared.id(), "staged")?;
    if !title.is_empty() {
        prepared.record.title = title;
    }
    prepared.icon = icon;
    Ok(prepared)
}

/// Change a package file. The last threads of an app that has just ended
/// can hold its files for a moment longer.
fn settled(change: impl Fn() -> bool) -> bool {
    for _ in 0..150 {
        if change() {
            return true;
        }
        process::sleep(20);
    }
    false
}

/// Put a prepared package in place and add its entry in Applications.
pub fn finish(mut app: Prepared) -> Result<()> {
    let store = libaxe::store_dir().ok_or("Your home folder is not available.")?;
    if process::getuid() == 0 {
        folder("/System/axe", READABLE)?;
    }
    folder(&store, PRIVATE)?;
    folder(&format!("{store}/apps"), PRIVATE)?;
    let record = &app.record;
    let package = native(&package_file(&record.id));
    if !settled(|| fs::rename(&app.staged, &package) == 0) {
        return Err("The app could not be saved. Close it and try again.".into());
    }
    app.done = true;
    let record = &app.record;
    publish(&record_file(&record.id)?, record.write().as_bytes(), PRIVATE)?;
    crate::store::desktop::add(&store, record, app.icon.as_deref())
}

pub fn install(app: Checked) -> Result<()> {
    finish(prepare(app)?)
}

/// Every installed package by its name.
pub fn installed() -> alloc::collections::BTreeMap<String, Record> {
    let mut out = alloc::collections::BTreeMap::new();
    let Some(store) = libaxe::store_dir() else { return out };
    let Ok(items) = fs::read_dir(&format!("{store}/apps")) else { return out };
    for item in items {
        if let Some(record) = item.name.strip_suffix(".conf").and_then(find) {
            out.insert(record.id.clone(), record);
        }
    }
    out
}

/// Run an installed app until its window closes.
pub fn open(id: &str) -> Result<()> {
    let record = find(id).ok_or("This app is not installed.")?;
    let package = package_file(id);
    let bytes = fs::read_to_vec(&native(&package)).map_err(|_| "The app could not be read.")?;
    if repo::hex(&sha256(&bytes)) != record.digest {
        return Err("The app was changed after its installation. Install it again.".into());
    }
    drop(bytes);
    session::run(id, &record.title, "installed")
}

/// Delete a folder without following links out of it.
fn delete(path: &str, depth: usize) -> bool {
    if !is_folder(path) {
        return info(path).is_none() || fs::unlink(path) == 0;
    }
    if depth == 0 {
        return false;
    }
    let Ok(items) = fs::read_dir(path) else { return false };
    let names: Vec<String> = items.into_iter().map(|e| e.name).filter(|n| n != "." && n != "..").collect();
    names.iter().all(|name| delete(&format!("{path}/{name}"), depth - 1)) && fs::unlink(path) == 0
}

/// Remove an app together with everything it has stored.
pub fn remove(id: &str) -> Result<()> {
    let record = find(id).ok_or("This app is not installed.")?;
    let package = native(&package_file(id));
    if !settled(|| fs::unlink(&package) == 0) {
        return Err("The app could not be removed. Close it and try again.".into());
    }
    fs::unlink(&record_file(id)?);
    if let Some(store) = libaxe::store_dir() {
        crate::store::desktop::drop_entry(&store, &record.id);
    }
    if !delete(&native(&format!("{}/{id}", home())), 64) {
        return Err("The app was removed, but some of its data remains.".into());
    }
    Ok(())
}
