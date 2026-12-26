//! Drives through the storage interface of Windows. Administrator rights come
//! from the user account control.
use super::{at, Drive, Order, CHUNK};
use std::{
    fs, io, mem,
    io::{Read, Seek, SeekFrom, Write},
    os::windows::{ffi::OsStrExt, fs::OpenOptionsExt, io::AsRawHandle},
    ptr,
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0},
    Storage::FileSystem::{FindFirstVolumeW, FindNextVolumeW, FindVolumeClose, BusTypeMmc, BusTypeSd, BusTypeUsb, FILE_FLAG_NO_BUFFERING, FILE_FLAG_WRITE_THROUGH},
    System::{
        Ioctl::*,
        Threading::{GetExitCodeProcess, WaitForSingleObject},
        IO::DeviceIoControl,
    },
    UI::{
        Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW},
        WindowsAndMessaging::SW_HIDE,
    },
};

/// Missing in windows-sys 0.59
const IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS: u32 = 0x0056_0000;

fn control(file: &fs::File, code: u32, input: &[u8], output: &mut [u8]) -> Option<usize> {
    let mut n = 0;
    let done = unsafe {
        DeviceIoControl(
            file.as_raw_handle() as HANDLE,
            code,
            input.as_ptr().cast(),
            input.len() as u32,
            output.as_mut_ptr().cast(),
            output.len() as u32,
            &mut n,
            ptr::null_mut(),
        )
    };
    (done != 0).then_some(n as usize)
}
fn word(b: &[u8], at: usize) -> usize {
    b.get(at..at + 4).map_or(0, |b| u32::from_le_bytes(b.try_into().unwrap()) as usize)
}
/// Every volume, also those without a letter. Windows refuses to write to the
/// part of a drive that belongs to a volume somebody else may use.
fn volumes() -> Vec<String> {
    let mut all = Vec::new();
    let mut b = [0u16; 64];
    unsafe {
        let search = FindFirstVolumeW(b.as_mut_ptr(), b.len() as u32);
        if search == INVALID_HANDLE_VALUE {
            return all;
        }
        loop {
            let end = b.iter().position(|c| *c == 0).unwrap_or(b.len());
            // With the last backslash it would be the root folder.
            all.push(String::from_utf16_lossy(&b[..end]).trim_end_matches('\\').to_string());
            if FindNextVolumeW(search, b.as_mut_ptr(), b.len() as u32) == 0 {
                break;
            }
        }
        FindVolumeClose(search);
    }
    all
}
/// Numbers of the disks below a volume such as `\\\\.\\C:`
fn disks(volume: &str) -> Option<Vec<usize>> {
    let volume = fs::OpenOptions::new().access_mode(0).open(volume).ok()?;
    let mut b = [0u8; 1024];
    control(&volume, IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS, &[], &mut b)?;
    Some((0..word(&b, 0).min(40)).map(|i| word(&b, 8 + i * 24)).collect())
}
fn look(n: usize) -> Option<Drive> {
    // Without access rights the properties are still readable.
    let file = fs::OpenOptions::new().access_mode(0).open(format!("\\\\.\\PhysicalDrive{n}")).ok()?;
    let mut b = [0u8; 1024];
    control(&file, IOCTL_STORAGE_QUERY_PROPERTY, &[0; 12], &mut b)?;
    let removable = b[mem::offset_of!(STORAGE_DEVICE_DESCRIPTOR, RemovableMedia)] != 0;
    let bus = word(&b, mem::offset_of!(STORAGE_DEVICE_DESCRIPTOR, BusType)) as i32;
    if !removable || ![BusTypeUsb, BusTypeSd, BusTypeMmc].contains(&bus) {
        return None;
    }
    let text = |at: usize| {
        let start = word(&b, at);
        let tail = if start == 0 { &[][..] } else { b.get(start..).unwrap_or(&[]) };
        let end = tail.iter().position(|c| *c == 0).unwrap_or(0);
        String::from_utf8_lossy(&tail[..end]).trim().to_string()
    };
    let name = format!(
        "{} {}",
        text(mem::offset_of!(STORAGE_DEVICE_DESCRIPTOR, VendorIdOffset)),
        text(mem::offset_of!(STORAGE_DEVICE_DESCRIPTOR, ProductIdOffset))
    );
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut g = [0u8; 256];
    control(&file, IOCTL_DISK_GET_DRIVE_GEOMETRY_EX, &[], &mut g)?;
    let at = mem::offset_of!(DISK_GEOMETRY_EX, DiskSize);
    let bytes = u64::from_le_bytes(g[at..at + 8].try_into().unwrap());
    (bytes > 0).then(|| Drive { id: n.to_string(), name: if name.is_empty() { "USB".into() } else { name }, bytes })
}
pub fn list() -> Vec<Drive> {
    let letter = std::env::var("SystemDrive").ok().and_then(|d| d.chars().next()).unwrap_or('C');
    // Without knowing the disk of Windows nothing is offered.
    let Some(own) = disks(&format!("\\\\.\\{letter}:")) else { return Vec::new() };
    (0..64).filter(|n| !own.contains(n)).filter_map(look).collect()
}

/// Unbuffered access moves whole sectors only, which `write` keeps to.
pub struct Raw(fs::File);
impl Read for Raw {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        let n = b.len().min(CHUNK);
        self.0.read(&mut b[..n])
    }
}
impl Write for Raw {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        self.0.write(b)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}
impl Seek for Raw {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.0.seek(to)
    }
}
pub struct Open {
    pub file: Raw,
    /// Locked while these are open
    volumes: Vec<fs::File>,
}
impl Open {
    pub fn finish(self) {
        control(&self.file.0, IOCTL_DISK_UPDATE_PROPERTIES, &[], &mut []);
        drop(self.volumes);
    }
}
pub fn open(drive: &Drive) -> io::Result<Open> {
    let busy = || io::Error::new(io::ErrorKind::ResourceBusy, "busy");
    let n: usize = drive.id.parse().map_err(|_| busy())?;
    let mut volumes = Vec::new();
    for name in self::volumes().iter().filter(|v| disks(v).is_some_and(|d| d.contains(&n))) {
        let volume = fs::OpenOptions::new().read(true).write(true).open(name).map_err(at("volume"))?;
        // Explorer often holds a stick for a moment.
        let locked = (0..20).any(|_| {
            control(&volume, FSCTL_LOCK_VOLUME, &[], &mut []).is_some() || {
                std::thread::sleep(std::time::Duration::from_millis(250));
                false
            }
        });
        if !locked || control(&volume, FSCTL_DISMOUNT_VOLUME, &[], &mut []).is_none() {
            return Err(busy());
        }
        volumes.push(volume);
    }
    let file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(FILE_FLAG_NO_BUFFERING | FILE_FLAG_WRITE_THROUGH)
        .open(format!("\\\\.\\PhysicalDrive{n}"))
        .map_err(at("drive"))?;
    Ok(Open { file: Raw(file), volumes })
}
pub fn settle(file: &mut Raw) -> io::Result<()> {
    // Access is unbuffered already. Some drives do not know this command.
    let _ = file.0.sync_all();
    Ok(())
}

pub struct Child(HANDLE);
unsafe impl Send for Child {}
impl Child {
    /// Exit code, if it ended
    pub fn try_wait(&mut self) -> io::Result<Option<u32>> {
        unsafe {
            if WaitForSingleObject(self.0, 0) != WAIT_OBJECT_0 {
                return Ok(None);
            }
            let mut code = 0;
            GetExitCodeProcess(self.0, &mut code);
            Ok(Some(code))
        }
    }
}
impl Drop for Child {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}
/// One argument as Windows programs read it
fn quoted(a: &str) -> String {
    let mut out = String::from("\"");
    let mut slashes = 0;
    for c in a.chars() {
        if c == '"' {
            out.extend(std::iter::repeat_n('\\', slashes + 1));
        }
        slashes = if c == '\\' { slashes + 1 } else { 0 };
        out.push(c);
    }
    out.extend(std::iter::repeat_n('\\', slashes));
    out + "\""
}
pub fn start_helper(order: &Order) -> io::Result<Child> {
    let wide = |s: &std::ffi::OsStr| s.encode_wide().chain([0]).collect::<Vec<u16>>();
    let own = wide(std::env::current_exe()?.as_os_str());
    let args = order.arguments().iter().map(|a| quoted(a)).collect::<Vec<_>>().join(" ");
    let (args, verb) = (wide(args.as_ref()), wide("runas".as_ref()));
    let mut info: SHELLEXECUTEINFOW = unsafe { mem::zeroed() };
    info.cbSize = mem::size_of::<SHELLEXECUTEINFOW>() as u32;
    info.fMask = SEE_MASK_NOCLOSEPROCESS;
    info.lpVerb = verb.as_ptr();
    info.lpFile = own.as_ptr();
    info.lpParameters = args.as_ptr();
    info.nShow = SW_HIDE;
    if unsafe { ShellExecuteExW(&mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(Child(info.hProcess))
}
