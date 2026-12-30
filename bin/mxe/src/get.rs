//! Installs a program of the list in `libmxecore::catalog` from its maker.
//! The App Store asks for lines `MXE-PROGRESS PERCENT TEXT` with `--progress`.
use crate::install::{self, Image, Progress};
use crate::private;
use anyos_std::{authorization::Action, format, fs, i18n, println, process, String};
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use libdmg::Source;
use libmxecore::catalog::{self, Item};
use libtls::crypto::sha256::Sha256;

type Result<T> = core::result::Result<T, String>;

/// Percent at which each part begins.
const CHECK: u32 = 60;
const UNPACK: u32 = 65;
const COPY: u32 = 70;

static SHOWN: AtomicU32 = AtomicU32::new(0);
static RECORDS: AtomicBool = AtomicBool::new(false);

fn show(percent: u32, text: &str) {
    let old = SHOWN.fetch_max(percent, Relaxed);
    if old >= percent {
        return;
    }
    if RECORDS.load(Relaxed) {
        println!("MXE-PROGRESS {} {}", percent, text);
    } else if [1, CHECK, UNPACK, COPY].iter().any(|&start| old < start && percent >= start) {
        println!("{}...", text);
    }
}

extern "C" fn downloaded(done: u32, _total: u32, size: u64) {
    show(1 + (done as u64 * (CHECK - 2) as u64 / size.max(1)).min((CHECK - 2) as u64) as u32, "Downloading");
}

/// The downloaded file, deleted at the end.
struct Download(String);

impl Drop for Download {
    fn drop(&mut self) {
        fs::unlink(&self.0);
    }
}

/// The file, checked and open. It is installed through this handle.
fn fetch(item: &Item) -> Result<(Download, Image)> {
    // Not in `/tmp`, where others could change it after the check.
    let folder = private::work(&crate::home()?)?;
    let file = Download(format!("{}/get-{}", folder, process::getpid()));
    let free = fs::statfs(&folder).map_or(u64::MAX, |s| s.free_bytes);
    if item.size > free {
        return Err(format!("not enough space to download {}", item.name));
    }
    fs::unlink(&file.0);
    if !libhttp_client::init() || !libhttp_client::download_progress(item.url, &file.0, downloaded, item.size) {
        return Err("the download failed, check the network and try again".into());
    }
    let image = Image::open(&file.0)?;
    verify(item, &image)?;
    Ok((file, image))
}

fn verify(item: &Item, file: &Image) -> Result<()> {
    show(CHECK, "Checking the download");
    let wrong = || String::from("the downloaded file is not the expected one, nothing was installed");
    if file.len() != item.size {
        return Err(wrong());
    }
    let mut hash = Sha256::new();
    let mut buf = anyos_std::vec![0u8; 1 << 20];
    let mut at = 0;
    while at < item.size {
        let part = &mut buf[..(item.size - at).min(1 << 20) as usize];
        file.read_at(at, part).map_err(|_| wrong())?;
        hash.update(part);
        at += part.len() as u64;
    }
    let digest: String = hash.finalize().iter().map(|b| format!("{:02x}", b)).collect();
    if digest == item.sha256 { Ok(()) } else { Err(wrong()) }
}

fn copied(percent: u32) {
    show(COPY + percent * (99 - COPY) / 100, "Installing");
}

pub fn get(id: &str, records: bool) -> Result<()> {
    RECORDS.store(records, Relaxed);
    i18n::init();
    let item = catalog::find(id, i18n::lang()).ok_or_else(|| format!("{} is not in the list, see: mxe catalog", id))?;
    // Asked first, so that nobody waits for a download in vain.
    let _approval = Action::Applications.request().map_err(String::from)?;
    println!("{} {} from {}", item.name, item.version, item.url);
    let (_file, image) = fetch(&item)?;
    show(UNPACK, "Unpacking");
    let progress = Progress::reporting(copied);
    let found = install::load_open(image, &progress)?;
    if !matches!(&found.apps[..], [(app, _)] if app.id == item.bundle) {
        return Err("the downloaded file contains a different program".into());
    }
    progress.begin(found.size());
    for path in install::install_all(found, &progress, |_, _| Ok(()))? {
        println!("Installed {}", path);
    }
    Ok(())
}

pub fn list() -> Result<()> {
    i18n::init();
    for item in catalog::items(i18n::lang()) {
        println!("{:<14} {} {}", item.id, item.name, item.version);
    }
    Ok(())
}
