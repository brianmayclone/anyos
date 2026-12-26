//! Drives through sysfs. Administrator rights come from polkit.
use super::{Drive, Order};
use std::{
    collections::BTreeSet,
    fs, io,
    os::{fd::AsRawFd, unix::fs::OpenOptionsExt},
    path::Path,
    process::{Child, Command, Stdio},
};

fn text(path: impl AsRef<Path>) -> String {
    fs::read_to_string(path).unwrap_or_default().trim().to_string()
}
/// Mounted places with their device numbers
fn mounts() -> Vec<(String, String)> {
    let all = text("/proc/self/mountinfo");
    let row = |l: &str| {
        let mut f = l.split(' ');
        Some((f.nth(2)?.to_string(), f.nth(1)?.replace("\\040", " ")))
    };
    all.lines().filter_map(row).collect()
}
/// Device numbers of a block device, its partitions and everything on top of
/// them, such as encrypted volumes
fn numbers(folder: &Path, found: &mut BTreeSet<String>) {
    if !found.insert(text(folder.join("dev"))) {
        return;
    }
    for e in fs::read_dir(folder.join("holders")).into_iter().flatten().flatten() {
        numbers(&Path::new("/sys/class/block").join(e.file_name()), found);
    }
    for e in fs::read_dir(folder).into_iter().flatten().flatten() {
        if e.path().join("partition").exists() {
            numbers(&e.path(), found);
        }
    }
}
fn look(name: &str) -> Option<Drive> {
    let folder = Path::new("/sys/block").join(name);
    let real = fs::canonicalize(&folder).ok()?;
    let usb = real.components().any(|c| c.as_os_str().to_string_lossy().starts_with("usb"));
    let card = name.starts_with("mmcblk") && text(folder.join("device/type")) == "SD";
    let removable = text(folder.join("removable")) == "1";
    if !(usb && removable && name.starts_with("sd") || card) || text(folder.join("ro")) != "0" {
        return None;
    }
    let bytes = text(folder.join("size")).parse::<u64>().ok()? * 512;
    let mut own = BTreeSet::new();
    numbers(&folder, &mut own);
    // A stick can also hold the running system.
    let places = ["/", "/usr", "/boot", "/boot/efi", "/efi", "/home", "/var", "/nix", "/cdrom", "/run/live/medium"];
    let system = mounts().iter().any(|(n, at)| own.contains(n) && places.contains(&at.as_str()));
    let swap = text("/proc/swaps").lines().skip(1).filter_map(|l| l.split_whitespace().next()).any(|d| {
        let name = Path::new(d).file_name().unwrap_or_default();
        own.contains(&text(Path::new("/sys/class/block").join(name).join("dev")))
    });
    if bytes == 0 || system || swap {
        return None;
    }
    let part = |n| text(folder.join("device").join(n));
    let name_ = format!("{} {}", part("vendor"), if card { part("name") } else { part("model") });
    let name_ = name_.split_whitespace().collect::<Vec<_>>().join(" ");
    Some(Drive { id: name.into(), name: if name_.is_empty() { "USB".into() } else { name_ }, bytes })
}
pub fn list() -> Vec<Drive> {
    let names = fs::read_dir("/sys/block").into_iter().flatten().flatten();
    let mut all: Vec<_> = names.filter_map(|e| look(e.file_name().to_str()?)).collect();
    all.sort_by(|a, b| a.id.cmp(&b.id));
    all
}

pub struct Open {
    pub file: fs::File,
}
impl Open {
    pub fn finish(self) {
        // Let the system read the new content.
        unsafe { libc::ioctl(self.file.as_raw_fd(), 0x125f) }; // BLKRRPART
    }
}
pub fn open(drive: &Drive) -> io::Result<Open> {
    let mut own = BTreeSet::new();
    numbers(&Path::new("/sys/block").join(&drive.id), &mut own);
    for (_, at) in mounts().iter().rev().filter(|(n, _)| own.contains(n)) {
        let done = Command::new("umount").arg("--").arg(at).stdin(Stdio::null()).status()?;
        if !done.success() {
            return Err(io::Error::new(io::ErrorKind::ResourceBusy, "busy"));
        }
    }
    // O_EXCL: the kernel refuses a drive that is still in use. O_DSYNC: each
    // block waits for the drive, so the progress is the real one.
    let mut how = fs::OpenOptions::new();
    how.read(true).write(true).custom_flags(libc::O_EXCL | libc::O_CLOEXEC | libc::O_DSYNC);
    let file = how.open(Path::new("/dev").join(&drive.id))?;
    let mut bytes = 0u64;
    let known = unsafe { libc::ioctl(file.as_raw_fd(), 0x8008_1272, &mut bytes) } == 0; // BLKGETSIZE64
    if !known || bytes != drive.bytes {
        return Err(io::Error::new(io::ErrorKind::NotFound, "drive"));
    }
    Ok(Open { file })
}
pub fn settle(file: &mut fs::File) -> io::Result<()> {
    file.sync_all()?;
    // Forget what is in memory, so that the drive itself has to answer.
    if unsafe { libc::ioctl(file.as_raw_fd(), 0x1261) } != 0 { // BLKFLSBUF
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
pub fn start_helper(order: &Order) -> io::Result<Child> {
    let own = std::env::var_os("APPIMAGE").map_or_else(std::env::current_exe, |p| Ok(p.into()))?;
    let root = unsafe { libc::geteuid() } == 0;
    let mut command = if root { Command::new(own) } else { let mut c = Command::new("pkexec"); c.arg(own); c };
    command.args(order.arguments()).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()
}
