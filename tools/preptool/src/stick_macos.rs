//! Drives through diskutil. Administrator rights come from the usual dialog.
use super::{Drive, Order};
use serde_json::Value;
use std::{
    fs, io,
    io::Write,
    os::fd::AsRawFd,
    process::{Child, Command, Stdio},
};

/// Output of diskutil as JSON
fn ask(args: &[&str]) -> Option<Value> {
    let list = Command::new("/usr/sbin/diskutil").args(args).output().ok()?;
    let mut convert = Command::new("/usr/bin/plutil")
        .args(["-convert", "json", "-o", "-", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut to = convert.stdin.take()?;
    let writer = std::thread::spawn(move || to.write_all(&list.stdout));
    let out = convert.wait_with_output().ok()?;
    writer.join().ok()?.ok()?;
    serde_json::from_slice(&out.stdout).ok()
}
fn look(id: &str) -> Option<Drive> {
    let i = ask(&["info", "-plist", id])?;
    let yes = |k: &str| i[k].as_bool().unwrap_or(false);
    let bus = i["BusProtocol"].as_str().unwrap_or("");
    let card = bus == "Secure Digital";
    let fits = yes("WholeDisk") && yes("WritableMedia") && (bus == "USB" && !yes("Internal") || card);
    // Media that can be taken out, not external hard disks
    if !fits || !(yes("RemovableMedia") || yes("Removable")) || i["VirtualOrPhysical"].as_str() == Some("Virtual") {
        return None;
    }
    let bytes = i["TotalSize"].as_u64().or(i["Size"].as_u64()).filter(|n| *n > 0)?;
    let name = i["MediaName"].as_str().unwrap_or("").trim();
    Some(Drive { id: id.into(), name: if name.is_empty() { "USB".into() } else { name.into() }, bytes })
}
/// The disk with the running system
fn system() -> Option<String> {
    let i = ask(&["info", "-plist", "/"])?;
    let store = i["APFSPhysicalStores"][0]["APFSPhysicalStore"].as_str().or(i["ParentWholeDisk"].as_str())?;
    let digits = store.strip_prefix("disk")?.split('s').next()?;
    Some(format!("disk{digits}"))
}
pub fn list() -> Vec<Drive> {
    let (Some(all), Some(own)) = (ask(&["list", "-plist", "physical"]), system()) else { return Vec::new() };
    let names = all["WholeDisks"].as_array().cloned().unwrap_or_default();
    names.iter().filter_map(Value::as_str).filter(|n| *n != own).filter_map(look).collect()
}

pub struct Open {
    pub file: fs::File,
    id: String,
}
impl Open {
    pub fn finish(self) {
        drop(self.file);
        let _ = Command::new("/usr/sbin/diskutil").args(["eject", &self.id]).output();
    }
}
pub fn open(drive: &Drive) -> io::Result<Open> {
    let done = Command::new("/usr/sbin/diskutil").args(["unmountDisk", "force", &drive.id]).output()?;
    if !done.status.success() {
        return Err(io::Error::new(io::ErrorKind::ResourceBusy, "busy"));
    }
    // The raw device goes past the memory of the system.
    let file = fs::OpenOptions::new().read(true).write(true).open(format!("/dev/r{}", drive.id))?;
    Ok(Open { file, id: drive.id.clone() })
}
pub fn settle(file: &mut fs::File) -> io::Result<()> {
    // Not every drive knows the command to empty its cache.
    unsafe { libc::fcntl(file.as_raw_fd(), libc::F_FULLFSYNC) };
    Ok(())
}
pub fn start_helper(order: &Order) -> io::Result<Child> {
    let own = std::env::current_exe()?;
    // Quoted for the shell, then for AppleScript
    let shell = |s: &str| format!("'{}'", s.replace('\'', "'\\''"));
    let mut line = shell(&own.to_string_lossy());
    for a in order.arguments() {
        line += " ";
        line += &shell(&a);
    }
    let script = line.replace('\\', "\\\\").replace('"', "\\\"");
    let script = format!("do shell script \"{script}\" with administrator privileges");
    Command::new("/usr/bin/osascript").args(["-e", &script]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()
}
