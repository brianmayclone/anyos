//! Windows driver packages: search a folder tree for the INF file that fits a
//! device and copy the package to the driver store. The kernel reads the same
//! INF at every start and runs the driver.
use super::{drivers::Bundle, model::Hardware, t};
use alloc::{format, string::String, vec::Vec};
use anyos_std::{fs, process};
use libinf::{Inf, Match, Setup};

#[allow(dead_code)]
#[path = "../../../drivers/nt/image.rs"]
mod image;

const STORE: &str = "/System/Drivers/nt";
const STAGE: &str = "/System/Drivers/nt.pending";
const FILE_LIMIT: u32 = 64 << 20;
/// Folders and files of one search
const ENTRIES: usize = 20_000;
type Result<T> = core::result::Result<T, String>;

pub struct Package {
    fit: Match,
    setup: Setup,
    inf: String,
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
    pub fn title(&self) -> String {
        match self {
            Self::Native(b) => format!("anyOS · {}", b.name()),
            Self::Windows(p) => format!("Windows · {} · {} {}", p.provider, p.version, p.date),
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
                found.push((path, e.size));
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
        let Ok(bytes) = fs::read_to_vec(path) else { continue };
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
        if fs::read_to_vec(driver).ok().and_then(|f| image::model(&f)).is_none() {
            continue;
        }
        let (date, version) = inf.version();
        windows.push(Package {
            fit,
            setup,
            inf: path.clone(),
            files: package,
            provider: inf.provider(),
            date,
            version,
        });
    }
    // The closest match first, then the newest
    windows.sort_by(|a, b| a.fit.cmp(&b.fit).then(day(&b.date).cmp(&day(&a.date))));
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
/// The user installed a Windows driver for this kind of device.
pub fn installed(id: [u16; 2]) -> bool {
    exists(&folder(id))
}
fn clear(path: &str) -> bool {
    if let Ok(entries) = fs::read_dir(path) {
        for e in entries.filter(|e| e.name != "." && e.name != "..") {
            fs::unlink(&format!("{path}/{}", e.name));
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
fn administrator() -> Result<()> {
    if process::getuid() == 0 {
        return Ok(());
    }
    Err(t("Administrator access required.", "Administratorrechte erforderlich.").into())
}

impl Package {
    pub fn install(&self, id: [u16; 2]) -> Result<()> {
        administrator()?;
        if installed(id) || !clear(STAGE) {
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
        take(&self.inf, file_name(&self.inf))?;
        // The signature list that belongs to the INF
        let catalog = format!("{}.cat", file_name(&self.inf).rsplit_once('.').map_or("", |p| p.0));
        if let Some(path) = locate(&self.files, &catalog) {
            take(path, file_name(path))?;
        }
        for name in &self.setup.files {
            // Parts for the Windows user interface have no use here.
            let lower = name.to_ascii_lowercase();
            if lower.ends_with(".dll") || lower.ends_with(".exe") {
                continue;
            }
            let Some(path) = locate(&self.files, name) else {
                return Err(format!(
                    "{} {name}",
                    t("The package lacks a file:", "Im Paket fehlt eine Datei:")
                ));
            };
            take(path, file_name(path))?;
        }
        let choice = format!("device={:04X}:{:04X}\n", id[0], id[1]);
        put("install.conf", choice.as_bytes())?;
        if fs::rename(STAGE, &folder(id)) != 0 {
            return Err(failed());
        }
        Ok(())
    }
}
pub fn remove(id: [u16; 2]) -> Result<()> {
    administrator()?;
    if !clear(STAGE) || fs::rename(&folder(id), STAGE) != 0 {
        return Err(failed());
    }
    // From here on the kernel no longer sees the package.
    clear(STAGE);
    fs::sync();
    Ok(())
}
/// Start the installed package now if the device is free.
pub fn activate(at: [u8; 3]) -> &'static str {
    match anyos_std::sys::start_windows_driver(at) {
        0 => t("Installed and started.", "Installiert und gestartet."),
        -95 => t(
            "Installed. Restart anyOS to switch the device to this driver.",
            "Installiert. Nach einem Neustart von anyOS nutzt das Gerät diesen Treiber.",
        ),
        _ => t("Installed. Restart anyOS.", "Installiert. anyOS bitte neu starten."),
    }
}
