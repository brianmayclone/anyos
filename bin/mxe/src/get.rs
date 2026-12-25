//! Installs a program of the list in `libmxecore::catalog` from its maker.
//! The App Store asks for lines `MXE-PROGRESS PERCENT TEXT` with `--progress`.
use crate::install::{self, Loaded, Progress};
use anyos_std::{authorization::Action, format, fs, i18n, println, process, String};
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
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

fn fetch(item: &Item) -> Result<Download> {
    let file = Download(format!("/tmp/.mxe-get-{}", process::getpid()));
    let free = fs::statfs("/tmp").map_or(u64::MAX, |s| s.free_bytes);
    if item.size > free {
        return Err(format!("not enough space to download {}", item.name));
    }
    fs::unlink(&file.0);
    if !libhttp_client::init() || !libhttp_client::download_progress(item.url, &file.0, downloaded, item.size) {
        return Err("the download failed, check the network and try again".into());
    }
    verify(item, &file.0)?;
    Ok(file)
}

fn verify(item: &Item, path: &str) -> Result<()> {
    show(CHECK, "Checking the download");
    let wrong = || String::from("the downloaded file is not the expected one, nothing was installed");
    let fd = fs::open(path, 0);
    if fd == u32::MAX {
        return Err(wrong());
    }
    let (mut hash, mut len) = (Sha256::new(), 0u64);
    let mut buf = anyos_std::vec![0u8; 1 << 20];
    loop {
        match fs::read(fd, &mut buf) {
            0 | u32::MAX => break,
            n => {
                hash.update(&buf[..n as usize]);
                len += n as u64;
            }
        }
    }
    fs::close(fd);
    let digest: String = hash.finalize().iter().map(|b| format!("{:02x}", b)).collect();
    if len == item.size && digest == item.sha256 { Ok(()) } else { Err(wrong()) }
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
    let file = fetch(&item)?;
    show(UNPACK, "Unpacking");
    let progress = Progress::reporting(copied);
    let Loaded { volume, apps, .. } = install::load(&file.0, &progress)?;
    if !matches!(&apps[..], [(app, _)] if app.id == item.bundle) {
        return Err("the downloaded file contains a different program".into());
    }
    progress.begin(apps.iter().map(|(app, _)| app.size).sum());
    for path in install::install_all(&volume, &apps, &progress)? {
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
