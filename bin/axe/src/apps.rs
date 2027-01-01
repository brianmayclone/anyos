//! Installed Android apps of one account. The APK lies where the Linux
//! container can read it, the record of what was verified in the private
//! store of the account. Each app has its own data folder.
extern crate alloc;
use crate::{repo, session, signature};
use anyos_std::{format, fs, i18n::t, ipc, process, sys, String, Vec};
use libaxe::bundle::{self, Presence, State};
use libaxe::ManifestInfo;
use libtls::crypto::sha256::sha256;
use libzip::zip::ZipReader;

pub const LIMIT: usize = 512 << 20;
const SDK: u32 = 34;
const MAX_APKS: usize = 200;
/// Native rights, four bits each for owner, group and others.
pub const PRIVATE: u16 = 0xF00;
const READABLE: u16 = 0xF11;
type Result<T> = core::result::Result<T, String>;

/// Whether Android apps can run, perhaps after a short preparation.
pub fn available() -> bool {
    bundle::installed() != Presence::Missing
}

/// How long the preparation may stand still
const STUCK_MS: u32 = 60_000;
/// What an earlier attempt said does not count.
const FRESH_MS: u32 = 2000;

/// After an installation or an update, Android has to be unpacked. Waits for
/// that. `seen` gets the state often and ends the wait with `false`.
pub fn wait_until_ready(mut seen: impl FnMut(State) -> bool) -> Result<bool> {
    let start = sys::uptime_ms();
    let (mut last, mut moved, mut asked) = (None, start, false);
    loop {
        match bundle::installed() {
            Presence::Ready => return Ok(true),
            Presence::Missing => return Err(NO_RUNTIME.into()),
            Presence::Packed => {}
        }
        if !asked {
            asked = true;
            ask_lxed("ANDROID");
        }
        let now = sys::uptime_ms();
        let state = fs::read_to_string(bundle::STATE).ok().and_then(|t| State::parse(&t));
        if state != last {
            (last, moved) = (state, now);
        }
        let failed = || Err(t("Android apps could not be prepared. Restart the computer and try again.").into());
        match state {
            _ if now.wrapping_sub(start) < FRESH_MS => {}
            Some(State::NoRoom(mb)) => {
                return Err(t("There is not enough space for Android apps. {} MB are missing.").replace("{}", &format!("{mb}")));
            }
            Some(State::Failed) => return failed(),
            // Only the user can end this.
            Some(State::Waiting) => {}
            _ if now.wrapping_sub(moved) > STUCK_MS => return failed(),
            _ => {}
        }
        if !seen(state.filter(|s| matches!(s, State::Unpacking(_) | State::Waiting)).unwrap_or(State::Unpacking(0))) {
            return Ok(false);
        }
        process::sleep(20);
    }
}

/// A package whose signature and requirements were checked.
pub struct Checked {
    pub manifest: ManifestInfo,
    pub signer: String,
    pub digest: String,
    bytes: Vec<u8>,
    /// Further APKs of the same app: code for this processor, languages, features.
    parts: Vec<Vec<u8>>,
}

/// One APK of an app.
struct Piece {
    manifest: ManifestInfo,
    signer: String,
    abis: Vec<&'static str>,
    /// Size of the native code for x86-64 and for ARM64.
    code: [u64; 2],
    bytes: Vec<u8>,
}

/// As they appear in an APK and in the name of a part.
const ABIS: [(&str, &str); 5] = [
    ("x86_64", "x86_64"),
    ("arm64-v8a", "arm64_v8a"),
    ("armeabi-v7a", "armeabi_v7a"),
    ("armeabi", "armeabi"),
    ("x86", "x86"),
];
const DAMAGED: &str = "This package is damaged or incomplete.";
const FOREIGN: &str = "This file is not an Android package.";
pub const NO_RUNTIME: &str = "The support for Android apps is missing on this computer.";

impl Piece {
    fn read(zip: ZipReader) -> Result<Self> {
        let xml = repo::member(&zip, "AndroidManifest.xml", 4 << 20).ok_or(FOREIGN)?;
        let manifest = libaxe::manifest_info(&xml).ok_or("The description of this app is damaged.")?;
        if !repo::valid_id(&manifest.package) {
            return Err("The name of this package is invalid.".into());
        }
        let signer = signature::publisher(&zip, manifest.target)?;
        let belongs = |name: &str, abi: &str| {
            name.strip_prefix("lib/").and_then(|n| n.strip_prefix(abi)).is_some_and(|n| n.starts_with('/') && n.ends_with(".so"))
        };
        let native = |abi: &str| zip.entries.iter().any(|e| belongs(&e.name, abi));
        let code = ["x86_64", "arm64-v8a"].map(|abi| {
            zip.entries.iter().filter(|e| belongs(&e.name, abi)).map(|e| u64::from(e.uncompressed_size) + 1).sum()
        });
        let abis = ABIS.iter().map(|(folder, _)| *folder).filter(|abi| native(abi)).collect();
        Ok(Self { manifest, signer, abis, code, bytes: zip.data })
    }

    /// The processor a part was made for, by its name.
    fn made_for(&self) -> Option<&'static str> {
        let (_, kind) = self.manifest.part.as_deref()?.rsplit_once("config.")?;
        ABIS.iter().find(|(_, name)| *name == kind).map(|(folder, _)| *folder)
    }
}

/// Every APK in a bundle of an app store: .apks, .apkm or .xapk.
fn bundle(zip: &ZipReader) -> Result<Vec<Piece>> {
    let mut pieces = Vec::new();
    let mut total = 0;
    for e in &zip.entries {
        if e.name.ends_with(".obb") {
            return Err("This app brings a separate data file. That is not supported yet.".into());
        }
        if !e.name.ends_with(".apk") {
            continue;
        }
        total += e.uncompressed_size as usize;
        if total > LIMIT || pieces.len() == MAX_APKS {
            return Err("This file is too large.".into());
        }
        let bytes = repo::member(zip, &e.name, LIMIT).ok_or(DAMAGED)?;
        pieces.push(Piece::read(ZipReader::parse(bytes).ok_or(DAMAGED)?)?);
    }
    Ok(pieces)
}

impl Checked {
    pub fn from_bytes(bytes: Vec<u8>) -> Result<Self> {
        // The list of contents is at the end: a download that broke off has none.
        let begun = bytes.starts_with(b"PK\x03\x04");
        let zip = ZipReader::parse(bytes)
            .ok_or(if begun { "This file is damaged or was not downloaded completely. Download it again." } else { FOREIGN })?;
        let single = zip.entries.iter().any(|e| e.name == "AndroidManifest.xml");
        let pieces = if single { alloc::vec![Piece::read(zip)?] } else { bundle(&zip)? };
        if single && pieces[0].manifest.split {
            return Err("This file is only one part of an app. Choose the complete package.".into());
        }
        Self::from_pieces(pieces)
    }

    fn from_pieces(mut pieces: Vec<Piece>) -> Result<Self> {
        let main = pieces.iter().position(|p| p.manifest.part.is_none()).ok_or(FOREIGN)?;
        // Removing the base must preserve the order covered by the digest.
        let main = pieces.remove(main);
        for (i, p) in pieces.iter().enumerate() {
            let name = p.manifest.part.as_ref().ok_or("This file contains more than one app.")?;
            if p.manifest.package != main.manifest.package || p.manifest.code != main.manifest.code
                || pieces[..i].iter().any(|other| other.manifest.part.as_ref() == Some(name))
            {
                return Err(DAMAGED.into());
            }
            if p.signer != main.signer {
                return Err("The parts of this app come from different publishers.".into());
            }
        }
        if main.manifest.min > SDK {
            return Err("This app needs a newer version of Android than anyOS offers (Android 14).".into());
        }
        // ARM64 code is translated while it runs.
        let has = |abi: &str| main.abis.contains(&abi) || pieces.iter().any(|p| p.abis.contains(&abi) || p.made_for() == Some(abi));
        // Some apps bring only a helper for x86-64 and forgot the program itself.
        // The launcher decides the same way, see enter.c.
        let [own, arm] = [0, 1].map(|i| main.code[i] + pieces.iter().map(|p| p.code[i]).sum::<u64>());
        let order = if arm / 4 > own { ["arm64-v8a", "x86_64"] } else { ["x86_64", "arm64-v8a"] };
        let chosen = order.into_iter().find(|abi| has(abi));
        if chosen.is_none() && ABIS.iter().any(|(abi, _)| has(abi)) {
            return Err("This app is only made for 32-bit processors.".into());
        }
        pieces.retain(|p| p.made_for().map_or(true, |abi| Some(abi) == chosen));
        if main.manifest.split && pieces.is_empty() {
            return Err("Parts of this app are missing. Choose the complete package.".into());
        }
        let parts: Vec<Vec<u8>> = pieces.into_iter().map(|p| p.bytes).collect();
        let digest = digest(&main.bytes, &parts);
        Ok(Self { manifest: main.manifest, signer: main.signer, digest, bytes: main.bytes, parts })
    }

    pub fn size(&self) -> usize {
        self.bytes.len() + self.parts.iter().map(Vec::len).sum::<usize>()
    }
}

/// Of the package, or of the digests of all its parts in their order.
fn digest(main: &[u8], parts: &[Vec<u8>]) -> String {
    let first = sha256(main);
    if parts.is_empty() {
        return repo::hex(&first);
    }
    let mut all = Vec::from(first);
    for part in parts {
        all.extend_from_slice(&sha256(part));
    }
    repo::hex(&sha256(&all))
}

/// What was verified when the app was installed.
pub struct Record {
    pub id: String,
    pub title: String,
    pub version: String,
    pub code: u64,
    pub signer: String,
    pub digest: String,
    /// Only filled from the verified base APK, never persisted in the record.
    pub internet: bool,
    /// Number of APKs beside the first one.
    pub parts: usize,
}

impl Record {
    fn write(&self) -> String {
        format!(
            "id={}\ntitle={}\nversion={}\ncode={}\nsigner={}\ndigest={}\nparts={}\n",
            self.id, self.title, self.version, self.code, self.signer, self.digest, self.parts
        )
    }
    fn parse(text: &str) -> Option<Self> {
        let get = |name: &str| {
            text.lines().find_map(|l| l.strip_prefix(name)?.strip_prefix('=')).map(String::from)
        };
        let record = Self {
            internet: false,
            id: get("id")?,
            title: get("title")?,
            version: get("version")?,
            code: get("code")?.parse().ok()?,
            signer: get("signer")?,
            digest: get("digest")?,
            parts: get("parts").map_or(Some(0), |n| n.parse().ok())?,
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

pub fn folder(path: &str, mode: u16) -> Result<()> {
    if info(path).is_none() && fs::mkdir(path) == 0 {
        fs::chmod(path, mode);
    }
    if is_folder(path) { Ok(()) } else { Err("The folder for Android apps is not available.".into()) }
}

/// A request to the service of the Linux side, which has the rights of the system
fn ask_lxed(word: &str) -> bool {
    let pipe = || Some(ipc::pipe_open("lxed")).filter(|p| *p != 0 && *p != u32::MAX);
    if pipe().is_none() {
        let tid = process::spawn("/System/bin/svc", "/System/bin/svc start lxed");
        if tid != 0 && tid != u32::MAX {
            process::waitpid(tid);
        }
        settled(|| pipe().is_some());
    }
    let Some(pipe) = pipe() else { return false };
    ipc::pipe_write(pipe, format!("{}\t{word}\n", process::getpid()).as_bytes());
    true
}

/// Only root creates names in /home of the Linux base. Its service does it for
/// ordinary accounts, and before every start of a Linux program.
fn prepare_home(mode: u16) -> Result<()> {
    let path = native(&home());
    if process::getuid() != 0 && !is_folder(&path) {
        if ask_lxed("HOME") {
            settled(|| info(&path).is_some_and(|s| s[3] == process::getuid() as u32));
        }
    }
    folder(&path, mode)
}

/// Also before an app starts that comes with the system and was never installed.
/// The launcher makes the folder of root itself.
pub fn prepare_start() -> Result<()> {
    if process::getuid() == 0 { Ok(()) } else { prepare_home(PRIVATE) }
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
/// Numbered from one, in the order covered by the installation digest.
fn part_file(package: &str, number: usize) -> String {
    format!("{package}.{number}")
}
/// Delete the parts of a package from this number on.
fn drop_parts(package: &str, from: usize) -> bool {
    (from..).map(|n| part_file(package, n)).take_while(|p| info(p).is_some()).all(|p| settled(|| fs::unlink(&p) == 0))
}
fn record_file(id: &str) -> Result<String> {
    Ok(format!("{}/apps/{id}.conf", libaxe::store_dir().ok_or("Your home folder is not available.")?))
}

pub fn find(id: &str) -> Option<Record> {
    let text = fs::read_to_string(&record_file(id).ok()?).ok()?;
    Record::parse(&text).filter(|r| r.id == id && is_file(&native(&package_file(id))))
}

/// The name of a file at the top of an app's data, next to what the app sees.
pub fn beside(id: &str, name: &str) -> String {
    native(&format!("{}/{id}/{name}", home()))
}

/// Give the app a file there before it starts. The launcher keeps the folder.
pub fn hand_over(id: &str, name: &str, bytes: &[u8]) -> Result<()> {
    const ANDROID: u16 = 10100; // What the launcher makes of the administrator
    prepare_home(PRIVATE)?;
    let path = beside(id, name);
    folder(&native(&format!("{}/{id}", home())), PRIVATE)?;
    publish(&path, bytes, PRIVATE)?;
    if process::getuid() == 0 && fs::chown(&path, ANDROID, ANDROID) != 0 {
        fs::unlink(&path);
        return Err("The app could not be saved.".into());
    }
    Ok(())
}

/// Replace a file only by its complete successor.
pub(crate) fn publish(path: &str, bytes: &[u8], mode: u16) -> Result<()> {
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
    files: session::Accepted,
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
            drop_parts(&self.staged, 1);
            settled(|| fs::unlink(&self.staged) == 0);
        }
    }
}

/// Stage a package and ask the runtime for its name and icon.
pub fn prepare(app: Checked) -> Result<Prepared> {
    wait_until_ready(|_| true)?;
    let id = app.manifest.package.clone();
    if id.len() > 150 {
        return Err("The name of this package is too long.".into());
    }
    if crate::services::provides(&id) {
        return Err("This app is already part of anyOS.".into());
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
    prepare_home(shared)?;
    folder(&native(&format!("{}/.apps", home())), shared)?;
    let staged = native(&format!("{}/.apps/{id}.new", home()));
    if !drop_parts(&staged, 1) {
        return Err("The app could not be saved.".into());
    }
    let size = app.size();
    let version = app.manifest.version.as_deref().unwrap_or("");
    let mut prepared = Prepared {
        size,
        record: Record {
            internet: false,
            title: id.clone(),
            version: version.chars().filter(|c| !c.is_control()).take(40).collect(),
            code: app.manifest.code,
            signer: app.signer,
            digest: app.digest,
            parts: app.parts.len(),
            id,
        },
        icon: None,
        files: Default::default(),
        previous: old.map(|o| o.version),
        staged,
        done: false,
    };
    // From here on, leaving early removes what was written.
    publish(&prepared.staged, &app.bytes, READABLE)?;
    for (i, part) in app.parts.iter().enumerate() {
        publish(&part_file(&prepared.staged, i + 1), part, READABLE)?;
    }
    let session::Description { title, icon, files } = session::describe(prepared.id(), &format!("staged:{}", prepared.record.parts))?;
    if !title.is_empty() {
        prepared.record.title = title;
    }
    prepared.icon = icon;
    prepared.files = files;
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
pub fn finish(app: Prepared) -> Result<()> {
    if try_finish(app)? {
        Ok(())
    } else {
        Err("The app could not be saved. Close it and try again.".into())
    }
}

/// Background updates leave a running app for the next round.
pub fn try_finish(mut app: Prepared) -> Result<bool> {
    let store = libaxe::store_dir().ok_or("Your home folder is not available.")?;
    if process::getuid() == 0 {
        folder("/System/axe", READABLE)?;
    }
    folder(&store, PRIVATE)?;
    folder(&format!("{store}/apps"), PRIVATE)?;
    let record = &app.record;
    let Some(_closed) = crate::running::Running::closed(&record.id) else {
        return Ok(false);
    };
    let package = native(&package_file(&record.id));
    if !settled(|| fs::rename(&app.staged, &package) == 0) {
        return Err("The app could not be saved. Close it and try again.".into());
    }
    for n in 1..=app.record.parts {
        if !settled(|| fs::rename(&part_file(&app.staged, n), &part_file(&package, n)) == 0) {
            return Err("The app could not be saved. Install it again.".into());
        }
    }
    app.done = true;
    let record = &app.record;
    if !drop_parts(&package, record.parts + 1) {
        return Err("The app could not be saved. Install it again.".into());
    }
    publish(&record_file(&record.id)?, record.write().as_bytes(), PRIVATE)?;
    crate::ahead::start();
    crate::store::desktop::add(&store, record, app.icon.as_deref(), &app.files)?;
    Ok(true)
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

/// The record of an app whose package is still what was installed.
pub fn verified(id: &str) -> Result<Record> {
    let mut record = find(id).ok_or("This app is not installed.")?;
    let package = native(&package_file(id));
    if record.parts >= MAX_APKS || info(&part_file(&package, record.parts + 1)).is_some() {
        return Err(DAMAGED.into());
    }
    let mut remaining = LIMIT;
    let mut pieces = Vec::new();
    for n in 0..=record.parts {
        let path = if n == 0 { package.clone() } else { part_file(&package, n) };
        let bytes = crate::store::read(&path, remaining)?;
        remaining -= bytes.len();
        let piece = Piece::read(ZipReader::parse(bytes).ok_or(DAMAGED)?)?;
        if piece.manifest.part.is_some() != (n != 0) {
            return Err(DAMAGED.into());
        }
        pieces.push(piece);
    }
    let checked = Checked::from_pieces(pieces)?;
    if checked.manifest.package != id || checked.manifest.code != record.code || checked.signer != record.signer
        || checked.digest != record.digest || checked.parts.len() != record.parts
    {
        return Err("The app was changed after its installation. Install it again.".into());
    }
    record.internet = checked.manifest.internet;
    Ok(record)
}

pub fn open(id: &str, file: Option<&str>) -> Result<()> {
    let record = find(id).ok_or("This app is not installed.")?;
    let store = libaxe::store_dir();
    if let Some(entry) = store.as_ref().and_then(|store| crate::store::desktop::renew(store, id)) {
        // This process still has the rights of the old entry.
        if process::launch_app(&entry, file.unwrap_or("")) != u32::MAX {
            return Ok(());
        }
    }
    let icon = store.and_then(|store| crate::store::desktop::icon_of(&store, id));
    session::run(id, &record.title, "installed", icon.as_deref(), file)
}

/// Delete a folder without following links out of it.
fn delete(path: &str, depth: usize) -> bool {
    if !is_folder(path) {
        return info(path).is_none() || fs::unlink(path) == 0;
    }
    if depth == 0 {
        return false;
    }
    // A folder made by an Android app lets nobody delete in it from outside.
    fs::chmod(path, PRIVATE);
    let Ok(items) = fs::read_dir(path) else { return false };
    let names: Vec<String> = items.into_iter().map(|e| e.name).filter(|n| n != "." && n != "..").collect();
    names.iter().all(|name| delete(&format!("{path}/{name}"), depth - 1)) && fs::unlink(path) == 0
}

/// The folder where the launcher puts what it has compiled for a package.
fn compiled(id: &str) -> String {
    native(&format!("{}.oat", package_file(id)))
}
pub fn is_compiled(id: &str) -> bool {
    is_folder(&compiled(id))
}
pub fn drop_compiled(id: &str) {
    crate::ahead::forget(id);
    let path = compiled(id);
    delete(&path, 3);
    delete(&format!("{path}.new"), 3);
}

/// Remove an app together with everything it has stored.
pub fn remove(id: &str) -> Result<()> {
    let record = find(id).ok_or("This app is not installed.")?;
    let _closed = crate::running::Running::closed(id).ok_or("The app could not be removed. Close it and try again.")?;
    let package = native(&package_file(id));
    if !drop_parts(&package, 1) || !settled(|| fs::unlink(&package) == 0) {
        return Err("The app could not be removed. Close it and try again.".into());
    }
    fs::unlink(&record_file(id)?);
    drop_compiled(id);
    if let Some(store) = libaxe::store_dir() {
        crate::store::desktop::drop_entry(&store, &record.id);
        fs::unlink(&format!("{store}/apps/{id}.folders"));
        // What it made in the folders of the user stays there, as theirs.
        fs::unlink(&format!("{store}/apps/{id}.files"));
    }
    // The launcher made this folder, with the same rights. Root needs none.
    if process::getuid() != 0 {
        fs::chmod(&native(&home()), PRIVATE);
    }
    if !delete(&native(&format!("{}/{id}", home())), 64) {
        return Err("The app was removed, but some of its data remains.".into());
    }
    Ok(())
}
