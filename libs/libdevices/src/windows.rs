//! Windows driver packages: search a folder tree for the INF file that fits a
//! device and copy the package to the driver store. The kernel reads the same
//! INF at every start and runs the driver.
use super::{date, display, drivers::Bundle, model::Hardware, t};
use alloc::{format, string::String, vec::Vec};
use anyos_std::{fs, process};
use core::cell::RefCell;
use libinf::{signature::{Catalog, Crypto}, Inf, Match, Setup};
use libwindrivers::{package::{self, copy_chosen, store, Fault}, Digests};

#[allow(dead_code)]
#[path = "../../../drivers/nt/image.rs"]
mod image;

pub(crate) const STORE: &str = "/System/Drivers/nt";
const STAGE: &str = "/System/Drivers/nt.pending";
/// Package that an update replaced, until the new driver runs
pub(crate) const PREVIOUS: &str = "/System/Drivers/nt.previous";
const FILE_LIMIT: u32 = 64 << 20;
/// Folders and files of one search
const ENTRIES: usize = 20_000;
pub(crate) type Result<T> = core::result::Result<T, String>;

/// What the signature list of a package says about its files
#[derive(Clone, Copy, PartialEq)]
pub enum Trust {
    /// Signed by Microsoft and unchanged
    Signed,
    /// Without a list that a known authority signed
    Unknown,
    /// Differs from what was signed
    Changed,
}

pub struct Package {
    pub trust: Trust,
    pub(crate) fit: Match,
    pub(crate) setup: Setup,
    inf: String,
    /// What was read and checked. The files may change after that.
    text: Vec<u8>,
    list: Option<SignatureList>,
    /// Folder of the INF file with everything below it
    files: Vec<String>,
    pub(crate) provider: String,
    pub(crate) date: String,
    pub(crate) version: String,
    /// A Wi-Fi driver of a kind that Windows gave up, see `outdated`
    old: bool,
}
/// The signature list that the INF names, read once
struct SignatureList {
    path: String,
    bytes: Vec<u8>,
    /// None if nobody trusted signed it
    signed: Option<Catalog>,
}
impl SignatureList {
    fn read(files: &[String], name: &str) -> Option<Self> {
        let path = locate(files, name)?.clone();
        let bytes = load(&path, FILE_LIMIT)?;
        let signed = Catalog::verify::<Digests>(&bytes);
        Some(Self { path, bytes, signed })
    }
}
pub enum Candidate {
    Native(Bundle),
    Windows(Package),
}
impl Candidate {
    pub fn note(&self) -> &'static str {
        match self {
            Self::Native(_) => t("Driver for anyOS.", "Treiber für anyOS."),
            Self::Windows(p) => match p.trust {
                Trust::Signed => t(
                    "Signature verified: signed by Microsoft, unchanged.",
                    "Signatur geprüft: von Microsoft signiert, unverändert.",
                ),
                Trust::Unknown if p.display() => t(
                    "No valid signature. Graphics drivers are not installed without one.",
                    "Keine gültige Signatur. Grafiktreiber werden nur mit Signatur installiert.",
                ),
                Trust::Unknown => t(
                    "Warning: no valid signature. Install only if you trust the source.",
                    "Warnung: keine gültige Signatur. Nur aus vertrauter Quelle installieren.",
                ),
                Trust::Changed => changed(),
            },
        }
    }
    pub fn allowed(&self) -> bool {
        // A graphics driver runs in the kernel and shows the screen.
        !matches!(self, Self::Windows(p) if p.trust == Trust::Changed
            || p.display() && p.trust != Trust::Signed)
    }
    pub fn title(&self) -> String {
        match self {
            Self::Native(b) => format!("anyOS · {}", b.name()),
            Self::Windows(p) => format!("Windows · {} · {} {}", p.provider, p.version, date::shown(&p.date)),
        }
    }
    /// What `sysupdate driver-add` needs to find exactly this package again:
    /// its kind, its digest and its folder. The question for an administrator
    /// depends on the kind, and the updater refuses one that is not true.
    pub fn order(&self) -> Result<(&'static str, String, &str)> {
        match self {
            Self::Native(b) if !b.approved() => {
                Err(t("This package is not approved by the system.", "Das System hat dieses Paket nicht freigegeben.").into())
            }
            Self::Native(b) => Ok(("anyos", b.digest(), b.folder())),
            Self::Windows(p) => {
                let kind = if p.trust == Trust::Signed { "signed" } else { "unsigned" };
                Ok((kind, p.digest()?, p.folder()))
            }
        }
    }
    /// Name of the device in the package
    pub fn device(&self) -> Option<&str> {
        match self {
            Self::Native(_) => None,
            Self::Windows(p) => Some(&p.fit.name),
        }
    }
}

pub(crate) fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or("")
}
/// A file of a package. It may be another one than the search saw, for example
/// one without an end, so the limit counts here too.
pub(crate) fn load(path: &str, limit: u32) -> Option<Vec<u8>> {
    let fd = fs::open(path, 0);
    if fd == u32::MAX {
        return None;
    }
    let mut data = Vec::new();
    let done = loop {
        let start = data.len();
        if start > limit as usize {
            break false;
        }
        data.resize(start + (256 << 10), 0);
        let n = fs::read(fd, &mut data[start..]) as usize;
        if n > data.len() - start {
            break false;
        }
        data.truncate(start + n);
        if n == 0 {
            break true;
        }
    };
    fs::close(fd);
    done.then_some(data)
}

/// Check the INF and all needed files against the list named in the INF. Of a
/// graphics package, which has gigabytes, only the driver: `copy` checks every
/// file that it stores.
fn check(inf: &[u8], setup: &Setup, files: &[String], list: Option<&SignatureList>) -> Trust {
    let Some(catalog) = list.and_then(|l| l.signed.as_ref()) else {
        return Trust::Unknown;
    };
    let whole = catalog.covers::<Digests>(inf)
        && if setup.display {
            display::contents(files, &setup.image).is_some_and(|b| catalog.covers::<Digests>(&b))
        } else {
            let good = |path: &String| load(path, FILE_LIMIT).is_some_and(|b| catalog.covers::<Digests>(&b));
            setup.needed().all(|name| locate(files, name).is_none_or(good))
        };
    if whole { Trust::Signed } else { Trust::Changed }
}

/// All files below a folder, without links
fn tree(root: &str) -> Vec<(String, u32)> {
    let mut found = Vec::new();
    let mut open = alloc::vec![(String::from(root.trim_end_matches('/')), 0)];
    let mut seen = 0;
    while let Some((folder, depth)) = open.pop() {
        let start = if folder.is_empty() { "/" } else { &folder };
        let Ok(entries) = fs::read_dir(start) else { continue };
        for e in entries {
            seen += 1;
            if seen > ENTRIES {
                return found;
            }
            if e.is_symlink || e.name.is_empty() || e.name == "." || e.name == ".." {
                continue;
            }
            let path = format!("{folder}/{}", e.name);
            if path.len() > 250 {
                continue;
            }
            if e.is_dir() && depth < 12 {
                open.push((path, depth + 1));
            } else if e.is_file() {
                found.push((path, e.size.min(u32::MAX as u64) as u32));
            }
        }
    }
    found
}

/// All drivers for a device in a folder, the best one first
pub fn search(root: &str, hw: Hardware, device: &libinf::Hardware) -> Vec<Candidate> {
    search_why(root, hw, device).0
}
/// The same, and how far the best of the others came: `device` is a package
/// for other devices only, in `file` the driver itself is missing, and `kind`
/// is a driver that the kernel cannot run.
pub fn search_why(root: &str, hw: Hardware, device: &libinf::Hardware) -> (Vec<Candidate>, &'static str) {
    let steps = ["device", "file", "kind"];
    let mut step = 0;
    let files = tree(root);
    let mut native = Vec::new();
    let mut windows = Vec::new();
    for (path, size) in &files {
        let Some((folder, name)) = path.rsplit_once('/') else { continue };
        if name == "Info.conf" {
            native.extend(Bundle::load(folder, hw).ok());
        }
        if !name.to_ascii_lowercase().ends_with(".inf") || *size as usize > libinf::LIMIT {
            continue;
        }
        let Some(bytes) = load(path, FILE_LIMIT) else { continue };
        if !libinf::mentions(&bytes, core::slice::from_ref(device)) {
            continue;
        }
        let Some(inf) = Inf::parse(&bytes) else { continue };
        let Some(fit) = inf.find(device) else { continue };
        let Some(setup) = inf.setup(&fit) else { continue };
        let inside = format!("{folder}/");
        let limit = if setup.display { display::FILE_LIMIT } else { FILE_LIMIT };
        let package: Vec<String> = files
            .iter()
            .filter(|(p, s)| p.starts_with(&inside) && *s > 0 && *s <= limit)
            .map(|(p, _)| p.clone())
            .collect();
        step = step.max(1);
        // That of a graphics card may be packed.
        let driver = if setup.display { display::source(&package, &setup.image) } else { locate(&package, &setup.image) };
        let Some(driver) = driver else { continue };
        step = 2;
        // A driver of a kind that the kernel can run
        let mut old = false;
        if !setup.display {
            let Some(file) = load(driver, FILE_LIMIT).filter(|f| image::model(f).is_some()) else { continue };
            old = matches!(hw, Hardware::Pci { class: [2, 0x80, _], .. }) && image::before_wdi(&file);
        }
        let (date, version) = inf.version();
        let list = SignatureList::read(&package, &inf.catalog());
        let trust = check(&bytes, &setup, &package, list.as_ref());
        windows.push(Package {
            trust,
            fit,
            setup,
            inf: path.clone(),
            list,
            files: package,
            provider: inf.provider(),
            date,
            version,
            text: bytes,
            old,
        });
    }
    // Signed ones first, then those that run, then the closest match, then the newest
    windows.sort_by(|a, b| (a.trust as u8, a.old, &a.fit).cmp(&(b.trust as u8, b.old, &b.fit)).then(date::number(&b.date).cmp(&date::number(&a.date))));
    let native = native.into_iter().map(Candidate::Native);
    (native.chain(windows.into_iter().map(Candidate::Windows)).collect(), steps[step])
}
/// The first of these devices that an INF file is for
pub fn fitting(path: &str, devices: &[libinf::Hardware]) -> Option<usize> {
    let bytes = fs::read_to_vec(path).ok().filter(|b| b.len() <= libinf::LIMIT)?;
    if !libinf::mentions(&bytes, devices) {
        return None;
    }
    let inf = Inf::parse(&bytes)?;
    devices.iter().position(|d| inf.find(d).is_some())
}
/// A file by its name, the one closest to the INF first
pub(crate) fn locate<'a>(files: &'a [String], name: &str) -> Option<&'a String> {
    let same = files.iter().filter(|p| file_name(p).eq_ignore_ascii_case(name));
    same.min_by_key(|p| p.matches('/').count())
}

pub(crate) fn folder(id: [u16; 2]) -> String {
    format!("{STORE}/{:04x}-{:04x}", id[0], id[1])
}
pub(crate) fn exists(path: &str) -> bool {
    fs::lstat(path, &mut [0; 7]) == 0
}
pub(crate) fn choice(folder: &str) -> Vec<u8> {
    fs::read_to_vec(&format!("{folder}/install.conf")).unwrap_or_default()
}
/// A package that nobody installed for this device but that serves it too. One
/// folder can hold the driver of many devices, for example when anyOS Install
/// Preparation added it. The kernel chooses the closest match as well.
pub(crate) struct Shared {
    folder: String,
    version: String,
}
pub(crate) fn shared(device: &libinf::Hardware) -> Option<Shared> {
    let own = folder([device.vendor, device.device]);
    let mut best: Option<(Match, Shared)> = None;
    for e in fs::read_dir(STORE).ok()?.filter(|e| e.is_dir()) {
        let folder = format!("{STORE}/{}", e.name);
        if e.name == "." || e.name == ".." || folder == own
            || libinf::skipped(&choice(&folder)).contains(&(device.vendor, device.device))
        {
            continue;
        }
        let Ok(entries) = fs::read_dir(&folder) else { continue };
        let files: Vec<String> =
            entries.filter(|e| e.is_file()).map(|e| format!("{folder}/{}", e.name)).collect();
        for path in files.iter().filter(|p| p.to_ascii_lowercase().ends_with(".inf")) {
            let Ok(bytes) = fs::read_to_vec(path) else { continue };
            if bytes.len() > libinf::LIMIT || !libinf::mentions(&bytes, core::slice::from_ref(device)) {
                continue;
            }
            let Some(inf) = Inf::parse(&bytes) else { continue };
            let Some(fit) = inf.find(device) else { continue };
            if inf.setup(&fit).is_none_or(|s| locate(&files, &s.image).is_none()) {
                continue;
            }
            if best.as_ref().is_none_or(|(known, _)| fit < *known) {
                let version = inf.version().1;
                best = Some((fit, Shared { folder: folder.clone(), version }));
            }
        }
    }
    best.map(|(_, found)| found)
}
/// A shared package leaves devices with an anyOS driver alone. Only a device
/// that the kernel gave to a Windows driver has a status.
fn serves(at: [u8; 3], device: &libinf::Hardware) -> Option<Shared> {
    anyos_std::sys::windows_driver_status(at)?;
    shared(device)
}
/// A Windows driver package is in use for this device.
pub fn installed(at: [u8; 3], device: &libinf::Hardware) -> bool {
    exists(&folder([device.vendor, device.device])) || serves(at, device).is_some()
}
/// Version of the installed package
pub fn installed_version(at: [u8; 3], device: &libinf::Hardware) -> Option<String> {
    let folder = folder([device.vendor, device.device]);
    if !exists(&folder) {
        return serves(at, device).map(|s| s.version);
    }
    version_in(&folder)
}
pub(crate) fn version_in(folder: &str) -> Option<String> {
    let mut entries = fs::read_dir(folder).ok()?;
    let name = entries.find(|e| e.name.to_ascii_lowercase().ends_with(".inf"))?.name;
    Some(Inf::parse(&fs::read_to_vec(&format!("{folder}/{name}")).ok()?)?.version().1)
}
/// Packages that the updater fetched. Only administrators can write here, so
/// nobody can exchange the files.
pub const DOWNLOAD: &str = "/System/Drivers/download";

/// Where the updater puts a package that it fetches without rights. `gather`
/// takes only the chosen package from there.
pub fn own_download() -> Option<String> {
    anyos_std::user_dirs::home().map(|home| format!("{home}/.cache/drivers"))
}

/// Remove a folder with everything in it.
pub fn clear(path: &str) -> bool {
    if let Ok(entries) = fs::read_dir(path) {
        for e in entries.filter(|e| e.name != "." && e.name != "..") {
            let inner = format!("{path}/{}", e.name);
            if e.is_dir() && !e.is_symlink {
                clear(&inner);
            } else {
                fs::unlink(&inner);
            }
        }
        fs::unlink(path);
    }
    !exists(path)
}
pub(crate) fn failed() -> String {
    t(
        "Driver changes could not be saved.",
        "Treiberänderungen konnten nicht gespeichert werden.",
    )
    .into()
}
pub(crate) fn lacks(name: &str) -> String {
    format!("{} {name}", t("The package lacks a file:", "Im Paket fehlt eine Datei:"))
}
pub fn changed() -> &'static str {
    t(
        "This package was changed after it was signed. It is not installed.",
        "Dieses Paket wurde nach dem Signieren verändert und wird nicht installiert.",
    )
}
pub(crate) fn administrator() -> Result<()> {
    if process::getuid() == 0 {
        return Ok(());
    }
    Err(t("Administrator access required.", "Administratorrechte erforderlich.").into())
}

impl Package {
    /// Name of the device in the package
    pub fn device(&self) -> &str {
        &self.fit.name
    }
    pub fn version(&self) -> &str {
        &self.version
    }
    /// Full path of the INF file
    pub fn inf(&self) -> &str {
        &self.inf
    }
    /// A graphics package. `display::activate` starts it.
    pub fn display(&self) -> bool {
        self.setup.display
    }
    /// A Wi-Fi driver that does not speak WDI. Makers such as Broadcom have
    /// both kinds for the same card, and the newest may be the older kind.
    pub fn outdated(&self) -> bool {
        self.old
    }
    /// The folder of the INF file
    pub fn folder(&self) -> &str {
        self.inf.rsplit_once('/').map(|(folder, _)| folder).filter(|f| !f.is_empty()).unwrap_or("/")
    }
    /// Read every file that is stored once, check it and hand it over. The answer
    /// identifies all of them, by name and content.
    fn each(&self, put: impl Fn(&str, &[u8]) -> Result<()>) -> Result<String> {
        let mut known = alloc::vec![(file_name(&self.inf), &self.text[..])];
        known.extend(self.list.iter().map(|l| (file_name(&l.path), &l.bytes[..])));
        let signed = self.list.as_ref().and_then(|l| l.signed.as_ref());
        let read = |name: &str| {
            if self.display() {
                return Some((String::from(name), display::contents(&self.files, name)?));
            }
            let path = locate(&self.files, name)?;
            Some((String::from(file_name(path)), load(path, FILE_LIMIT)?))
        };
        // The kernel starts a driver by the kind of its file, whatever the INF says.
        let good = |name: &str, data: &[u8]| {
            signed.is_none_or(|s| s.covers::<Digests>(data))
                && (!self.display() || !name.eq_ignore_ascii_case(&self.setup.image) || image::model(data) == Some("display"))
        };
        let all = RefCell::new(Vec::new());
        let put = |name: &str, data: &[u8]| {
            all.borrow_mut().extend(Digests::sha256(name.as_bytes()));
            all.borrow_mut().extend(Digests::sha256(data));
            put(name, data)
        };
        store(&known, self.setup.needed(), read, good, put).map_err(|fault| match fault {
            Fault::Missing(name) => lacks(&name),
            Fault::Changed => changed().into(),
            Fault::Write(error) => error,
        })?;
        let digest = Digests::sha256(&all.borrow());
        Ok(digest.iter().map(|b| format!("{b:02x}")).collect())
    }
    /// Identifies the files that are installed. Of a graphics package this
    /// reads gigabytes.
    pub fn digest(&self) -> Result<String> {
        self.each(|_, _| Ok(()))
    }
    /// Copy the files to `DOWNLOAD`, where nobody else can exchange them. True
    /// if they are those of the digest. Every file is read once, so what is
    /// written is what was compared.
    pub fn gather(&self, digest: &str) -> Result<bool> {
        administrator()?;
        let start = || if clear(DOWNLOAD) && fs::mkdir(DOWNLOAD) == 0 { Ok(()) } else { Err(failed()) };
        let write = |name: &str, data: &[u8]| {
            fs::write_bytes(&format!("{DOWNLOAD}/{name}"), data).map_err(|_| failed())
        };
        let copied = copy_chosen(|take| self.each(take), |found| found == digest, start, write);
        if copied.is_err() {
            clear(DOWNLOAD);
        }
        copied
    }
    pub fn install(&self, id: [u16; 2]) -> Result<()> {
        if exists(&folder(id)) {
            return Err(failed());
        }
        self.put(id, None)
    }
    /// Install a graphics package if its files are those of the digest. They are
    /// copied only once, to a folder that nobody else can change, and take
    /// their place after the comparison.
    pub fn install_chosen(&self, id: [u16; 2], digest: &str) -> Result<()> {
        if exists(&folder(id)) {
            return Err(failed());
        }
        self.put(id, Some(digest))
    }
    /// Install in place of the present package, which `undo` brings back.
    pub fn replace(&self, id: [u16; 2]) -> Result<()> {
        administrator()?;
        if !clear(PREVIOUS) {
            return Err(failed());
        }
        self.put(id, None)
    }
    fn put(&self, id: [u16; 2], pin: Option<&str>) -> Result<()> {
        administrator()?;
        // Read again: the files may lie on a removable disk.
        let trust = check(&self.text, &self.setup, &self.files, self.list.as_ref());
        if trust != self.trust || trust == Trust::Changed {
            return Err(changed().into());
        }
        if self.display() {
            if trust != Trust::Signed {
                return Err(changed().into());
            }
            display::room(&self.files, &self.setup)?;
        }
        if !clear(STAGE) {
            return Err(failed());
        }
        let result = self.copy(id, pin);
        if result.is_err() {
            clear(STAGE);
        }
        fs::sync();
        result
    }
    fn copy(&self, id: [u16; 2], pin: Option<&str>) -> Result<()> {
        if !exists(STORE) && fs::mkdir(STORE) != 0 || fs::mkdir(STAGE) != 0 {
            return Err(failed());
        }
        let put = |name: &str, data: &[u8]| {
            let path = format!("{STAGE}/{name}");
            // Read back what the kernel is going to run.
            let good = fs::write_bytes(&path, data).is_ok()
                && fs::read_to_vec(&path).is_ok_and(|copy| copy == data);
            if good { Ok(()) } else { Err(failed()) }
        };
        let digest = self.each(put)?;
        if pin.is_some_and(|pin| pin != digest) {
            return Err(changed().into());
        }
        let mut choice = package::device(id);
        if self.display() {
            choice.push_str(package::DISPLAY);
            let about = [&self.provider[..], &self.version, &self.date];
            choice.push_str(&package::notes(file_name(&self.inf), about, &self.fit, &self.setup));
        }
        put("install.conf", choice.as_bytes())?;
        let folder = folder(id);
        let old = exists(&folder);
        if old && fs::rename(&folder, PREVIOUS) != 0 {
            return Err(failed());
        }
        if fs::rename(STAGE, &folder) != 0 {
            if old {
                fs::rename(PREVIOUS, &folder);
            }
            return Err(failed());
        }
        Ok(())
    }
}
/// The new driver runs: forget the replaced package.
pub fn keep() {
    clear(PREVIOUS);
    fs::sync();
}
/// The new driver does not run: remove it and bring back what was there.
pub fn undo(id: [u16; 2]) -> Result<()> {
    take_out(id)?;
    if exists(PREVIOUS) && fs::rename(PREVIOUS, &folder(id)) != 0 {
        return Err(failed());
    }
    fs::sync();
    Ok(())
}
/// Remove the driver of a device. A package that may serve others stays and
/// leaves this device alone.
pub fn remove(device: &libinf::Hardware) -> Result<()> {
    administrator()?;
    let id = [device.vendor, device.device];
    if exists(&folder(id)) {
        take_out(id)?;
    }
    super::wireless::forget(id);
    while let Some(package) = shared(device) {
        let mut text = choice(&package.folder);
        if text.last().is_some_and(|b| *b != b'\n') {
            text.push(b'\n');
        }
        text.extend(format!("skip={:04X}:{:04X}\n", id[0], id[1]).into_bytes());
        let path = format!("{}/install.conf", package.folder);
        if fs::write_bytes(&path, &text).is_err() || choice(&package.folder) != text {
            return Err(failed());
        }
    }
    fs::sync();
    Ok(())
}
pub(crate) fn take_out(id: [u16; 2]) -> Result<()> {
    administrator()?;
    display::cancel(id)?;
    if !clear(STAGE) || fs::rename(&folder(id), STAGE) != 0 {
        return Err(failed());
    }
    // From here on the kernel no longer sees the package.
    clear(STAGE);
    fs::sync();
    Ok(())
}
/// Kinds of devices whose driver the user removed, one per line. The system
/// does not install one by itself again.
const DECLINED: &str = "/System/Drivers/nt.declined";
pub fn declined(id: [u16; 2]) -> bool {
    let line = format!("{:04X}:{:04X}", id[0], id[1]);
    fs::read_to_string(DECLINED).is_ok_and(|text| text.lines().any(|l| l == line))
}
pub fn decline(id: [u16; 2]) {
    if !declined(id) {
        let mut text = fs::read_to_string(DECLINED).unwrap_or_default();
        text.push_str(&format!("{:04X}:{:04X}\n", id[0], id[1]));
        let _ = fs::write_bytes(DECLINED, text.as_bytes());
    }
}
/// A driver took the device within a second.
fn served(at: [u8; 3]) -> bool {
    (0..10).any(|_| {
        process::sleep(100);
        anyos_std::sys::driver_targets().iter().any(|t| t.place == at && (t.usb || !t.missing))
    })
}
/// Hand the device back to its anyOS driver after the package is removed.
/// The answer is for `message`, as is that of `activate`.
pub fn give_back(at: [u8; 3]) -> &'static str {
    match anyos_std::sys::start_windows_driver(at) {
        0 if served(at) => "DRIVER RETURNED",
        0 => "DRIVER GONE",
        _ => "DRIVER REMOVED",
    }
}
/// Switch the device to the installed package.
pub fn activate(at: [u8; 3]) -> &'static str {
    match anyos_std::sys::start_windows_driver(at) {
        0 => "DRIVER STARTED",
        -95 => "DRIVER WAITS",
        _ => "DRIVER STORED",
    }
}
/// The text for the user. The updater does not know their language.
pub fn message(answer: &str) -> Option<&'static str> {
    Some(match answer {
        "DRIVER RETURNED" => t("Removed. The device uses its anyOS driver again.",
               "Entfernt. Das Gerät nutzt wieder seinen anyOS-Treiber."),
        "DRIVER GONE" => t("Removed. The device has no driver now.",
               "Entfernt. Das Gerät hat jetzt keinen Treiber."),
        "DRIVER REMOVED" => t("Removed. The device may not work until you restart anyOS.",
               "Entfernt. Das Gerät funktioniert eventuell erst nach einem Neustart von anyOS wieder."),
        "DRIVER STAYS" => t("Removed. The running driver stays until the next start.",
               "Entfernt. Der laufende Treiber bleibt bis zum nächsten Start aktiv."),
        "GRAPHICS STARTED" => display::outcome(display::Live::Active),
        "GRAPHICS STORED" => display::outcome(display::Live::Kept),
        "GRAPHICS WAITS" => display::outcome(display::Live::Restart),
        "GRAPHICS FAILED" => display::outcome(display::Live::Failed),
        "GRAPHICS REMOVED" => display::removed(),
        "DRIVER STARTED" => t("Installed and started.", "Installiert und gestartet."),
        "DRIVER WAITS" => t(
            "Installed. Restart anyOS to switch the device to this driver.",
            "Installiert. Nach einem Neustart von anyOS nutzt das Gerät diesen Treiber.",
        ),
        "DRIVER STORED" => t("Installed. Restart anyOS.", "Installiert. anyOS bitte neu starten."),
        _ => return None,
    })
}
