//! Windows driver packages: search a folder tree for the INF file that fits a
//! device and copy the package to the driver store. The kernel reads the same
//! INF at every start and runs the driver.
use super::{drivers::Bundle, model::Hardware, t};
use alloc::{format, string::String, vec::Vec};
use anyos_std::{fs, process};
use libinf::{signature::{Catalog, Crypto}, Inf, Match, Setup};
use libwindrivers::Digests;

#[allow(dead_code)]
#[path = "../../../drivers/nt/image.rs"]
mod image;

const STORE: &str = "/System/Drivers/nt";
const STAGE: &str = "/System/Drivers/nt.pending";
/// Package that an update replaced, until the new driver runs
const PREVIOUS: &str = "/System/Drivers/nt.previous";
const FILE_LIMIT: u32 = 64 << 20;
/// Folders and files of one search
const ENTRIES: usize = 20_000;
type Result<T> = core::result::Result<T, String>;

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
    fit: Match,
    setup: Setup,
    inf: String,
    catalog: String,
    /// Folder of the INF file with everything below it
    files: Vec<String>,
    provider: String,
    date: String,
    version: String,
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
                Trust::Unknown => t(
                    "Warning: no valid signature. Install only if you trust the source.",
                    "Warnung: keine gültige Signatur. Nur aus vertrauter Quelle installieren.",
                ),
                Trust::Changed => changed(),
            },
        }
    }
    pub fn allowed(&self) -> bool {
        !matches!(self, Self::Windows(p) if p.trust == Trust::Changed)
    }
    pub fn title(&self) -> String {
        match self {
            Self::Native(b) => format!("anyOS · {}", b.name()),
            Self::Windows(p) => format!("Windows · {} · {} {}", p.provider, p.version, p.date),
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

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or("")
}
/// Month/day/year as a number that grows with time
fn day(date: &str) -> u32 {
    let mut n = date.split('/').map(|p| p.trim().parse().unwrap_or(0));
    let (m, d, y): (u32, u32, u32) =
        (n.next().unwrap_or(0), n.next().unwrap_or(0), n.next().unwrap_or(0));
    y.saturating_mul(10_000).saturating_add(m * 100).saturating_add(d)
}

/// A file of a package. It may be another one than the search saw, for example
/// one without an end, so the limit counts here too.
fn load(path: &str) -> Option<Vec<u8>> {
    let fd = fs::open(path, 0);
    if fd == u32::MAX {
        return None;
    }
    let mut data = Vec::new();
    let done = loop {
        let start = data.len();
        if start > FILE_LIMIT as usize {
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

/// Check the INF and all needed files against the list named in the INF.
fn check(inf: &str, setup: &Setup, files: &[String], list: &str) -> Trust {
    let bytes = |path: &String| load(path);
    let Some(catalog) = locate(files, list)
        .and_then(bytes)
        .and_then(|b| Catalog::verify::<Digests>(&b))
    else {
        return Trust::Unknown;
    };
    let good = |path: &String| bytes(path).is_some_and(|b| catalog.covers::<Digests>(&b));
    let whole = good(&String::from(inf))
        && setup.needed().all(|name| locate(files, name).is_none_or(good));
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
        let Some(bytes) = load(path) else { continue };
        if !libinf::mentions(&bytes, core::slice::from_ref(device)) {
            continue;
        }
        let Some(inf) = Inf::parse(&bytes) else { continue };
        let Some(fit) = inf.find(device) else { continue };
        let Some(setup) = inf.setup(&fit) else { continue };
        let inside = format!("{folder}/");
        let package: Vec<String> = files
            .iter()
            .filter(|(p, s)| p.starts_with(&inside) && *s > 0 && *s <= FILE_LIMIT)
            .map(|(p, _)| p.clone())
            .collect();
        let Some(driver) = locate(&package, &setup.image) else { continue };
        // A driver of a kind that the kernel can run
        if load(driver).and_then(|f| image::model(&f)).is_none() {
            continue;
        }
        let (date, version) = inf.version();
        let trust = check(path, &setup, &package, &inf.catalog());
        windows.push(Package {
            trust,
            fit,
            setup,
            inf: path.clone(),
            catalog: inf.catalog(),
            files: package,
            provider: inf.provider(),
            date,
            version,
        });
    }
    // Signed ones first, then the closest match, then the newest
    windows.sort_by(|a, b| (a.trust as u8, &a.fit).cmp(&(b.trust as u8, &b.fit)).then(day(&b.date).cmp(&day(&a.date))));
    let native = native.into_iter().map(Candidate::Native);
    native.chain(windows.into_iter().map(Candidate::Windows)).collect()
}
/// A file by its name, the one closest to the INF first
fn locate<'a>(files: &'a [String], name: &str) -> Option<&'a String> {
    let same = files.iter().filter(|p| file_name(p).eq_ignore_ascii_case(name));
    same.min_by_key(|p| p.matches('/').count())
}

fn folder(id: [u16; 2]) -> String {
    format!("{STORE}/{:04x}-{:04x}", id[0], id[1])
}
fn exists(path: &str) -> bool {
    fs::lstat(path, &mut [0; 7]) == 0
}
fn choice(folder: &str) -> Vec<u8> {
    fs::read_to_vec(&format!("{folder}/install.conf")).unwrap_or_default()
}
/// A package that nobody installed for this device but that serves it too. One
/// folder can hold the driver of many devices, for example when anyOS Install
/// Preparation added it. The kernel chooses the closest match as well.
struct Shared {
    folder: String,
    version: String,
}
fn shared(device: &libinf::Hardware) -> Option<Shared> {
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
    let mut entries = fs::read_dir(&folder).ok()?;
    let name = entries.find(|e| e.name.to_ascii_lowercase().ends_with(".inf"))?.name;
    Some(Inf::parse(&fs::read_to_vec(&format!("{folder}/{name}")).ok()?)?.version().1)
}
/// Packages that the updater fetched. Only administrators can write here, so
/// nobody can exchange the files.
pub const DOWNLOAD: &str = "/System/Drivers/download";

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
fn failed() -> String {
    t(
        "Driver changes could not be saved.",
        "Treiberänderungen konnten nicht gespeichert werden.",
    )
    .into()
}
pub fn changed() -> &'static str {
    t(
        "This package was changed after it was signed. It is not installed.",
        "Dieses Paket wurde nach dem Signieren verändert und wird nicht installiert.",
    )
}
fn administrator() -> Result<()> {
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
    /// The folder of the INF file
    pub fn folder(&self) -> &str {
        self.inf.rsplit_once('/').map(|(folder, _)| folder).filter(|f| !f.is_empty()).unwrap_or("/")
    }
    /// The files that are installed: INF, signature list, driver files
    fn parts(&self) -> Result<Vec<&String>> {
        let mut parts = alloc::vec![&self.inf];
        parts.extend(locate(&self.files, &self.catalog));
        for name in self.setup.needed() {
            parts.push(locate(&self.files, name).ok_or_else(|| {
                format!("{} {name}", t("The package lacks a file:", "Im Paket fehlt eine Datei:"))
            })?);
        }
        Ok(parts)
    }
    /// Identifies the files that are installed, by name and content.
    pub fn digest(&self) -> Result<String> {
        self.contents().map(|(digest, _)| digest)
    }
    /// The digest and the bytes that it is made of
    fn contents(&self) -> Result<(String, Vec<(&str, Vec<u8>)>)> {
        let (mut all, mut files) = (Vec::new(), Vec::new());
        for path in self.parts()? {
            let (name, data) = (file_name(path), load(path).ok_or_else(failed)?);
            all.extend(Digests::sha256(name.as_bytes()));
            all.extend(Digests::sha256(&data));
            files.push((name, data));
        }
        Ok((Digests::sha256(&all).iter().map(|b| format!("{b:02x}")).collect(), files))
    }
    /// Copy the files to `DOWNLOAD`, where nobody else can exchange them. True
    /// if they are those of the digest. Every file is read once, so what is
    /// written is what was compared.
    pub fn gather(&self, digest: &str) -> Result<bool> {
        administrator()?;
        let (found, files) = self.contents()?;
        if found != digest {
            return Ok(false);
        }
        if !clear(DOWNLOAD) || fs::mkdir(DOWNLOAD) != 0 {
            return Err(failed());
        }
        for (name, data) in files {
            fs::write_bytes(&format!("{DOWNLOAD}/{name}"), &data).map_err(|_| failed())?;
        }
        Ok(true)
    }
    pub fn install(&self, id: [u16; 2]) -> Result<()> {
        if exists(&folder(id)) {
            return Err(failed());
        }
        self.put(id)
    }
    /// Install in place of the present package, which `undo` brings back.
    pub fn replace(&self, id: [u16; 2]) -> Result<()> {
        administrator()?;
        if !clear(PREVIOUS) {
            return Err(failed());
        }
        self.put(id)
    }
    fn put(&self, id: [u16; 2]) -> Result<()> {
        administrator()?;
        // Read again: the files may lie on a removable disk.
        let trust = check(&self.inf, &self.setup, &self.files, &self.catalog);
        if trust != self.trust || trust == Trust::Changed {
            return Err(changed().into());
        }
        if !clear(STAGE) {
            return Err(failed());
        }
        let result = self.copy(id);
        if result.is_err() {
            clear(STAGE);
        }
        fs::sync();
        result
    }
    fn copy(&self, id: [u16; 2]) -> Result<()> {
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
        let take = |from: &str, name: &str| put(name, &fs::read_to_vec(from).map_err(|_| failed())?);
        for path in self.parts()? {
            take(path, file_name(path))?;
        }
        let choice = format!("device={:04X}:{:04X}\n", id[0], id[1]);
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
fn take_out(id: [u16; 2]) -> Result<()> {
    administrator()?;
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
        "DRIVER REMOVED" => t("Removed. The change takes effect after a restart.",
               "Entfernt. Die Änderung wirkt nach einem Neustart."),
        "DRIVER STAYS" => t("Removed. The running driver stays until the next start.",
               "Entfernt. Der laufende Treiber bleibt bis zum nächsten Start aktiv."),
        "DRIVER STARTED" => t("Installed and started.", "Installiert und gestartet."),
        "DRIVER WAITS" => t(
            "Installed. Restart anyOS to switch the device to this driver.",
            "Installiert. Nach einem Neustart von anyOS nutzt das Gerät diesen Treiber.",
        ),
        "DRIVER STORED" => t("Installed. Restart anyOS.", "Installiert. anyOS bitte neu starten."),
        _ => return None,
    })
}
