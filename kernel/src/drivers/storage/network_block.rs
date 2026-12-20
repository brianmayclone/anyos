//! Network disks use synchronous ordered I/O and monotonically retired disk IDs.
use super::{
    blockdev::{self, BlockDevice, Transport},
    network_iscsi, network_nvme,
    network_spec::{self, Spec},
};
use crate::fs::{
    partition::{self, PartitionType},
    vfs::{self, FsError},
};
use crate::sync::{mutex::Mutex, spinlock::Spinlock};
use alloc::{format, string::String, sync::Arc, vec::Vec};
enum Session {
    I(network_iscsi::Session),
    N(network_nvme::Session),
}
impl Session {
    fn sectors(&self) -> u64 {
        match self {
            Self::I(s) => s.sectors,
            Self::N(s) => s.sectors,
        }
    }
    fn read(&mut self, l: u64, n: u32, b: &mut [u8]) -> bool {
        match self {
            Self::I(s) => s.read(l, n, b),
            Self::N(s) => s.read(l, n, b),
        }
    }
    fn write(&mut self, l: u64, n: u32, b: &[u8]) -> bool {
        match self {
            Self::I(s) => s.write(l, n, b),
            Self::N(s) => s.write(l, n, b),
        }
    }
    fn flush(&mut self) -> bool {
        match self {
            Self::I(s) => s.flush(),
            Self::N(s) => s.flush(),
        }
    }
}
struct Entry {
    disk: u8,
    path: String,
    spec: Spec,
    session: Arc<Mutex<Session>>,
}
static REGISTRY: Spinlock<Vec<Entry>> = Spinlock::new(Vec::new());
static CONTROL: Mutex<()> = Mutex::new(());
static NEXT: Spinlock<u8> = Spinlock::new(26);
static OWNED: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
fn session(d: u8) -> Option<Arc<Mutex<Session>>> {
    REGISTRY
        .lock()
        .iter()
        .find(|e| e.disk == d)
        .map(|e| e.session.clone())
}
pub fn owns(d: u8) -> bool {
    d < 32 && OWNED.load(core::sync::atomic::Ordering::Acquire) & (1u32 << d) != 0
}
pub fn read(d: u8, l: u32, n: u32, b: &mut [u8]) -> bool {
    if crate::net::namespace::current().id() != 0 {
        return false;
    }
    let Some(s) = session(d) else {
        return false;
    };
    if b.len() < n as usize * 512 {
        return false;
    }
    let mut s = s.lock();
    if !network_spec::transfer_fits(s.sectors(),l as u64,n,b.len()){return false;}
    let mut done = 0;
    while done < n {
        let k = (n - done).min(8);
        let off = done as usize * 512;
        if !s.read(
            l as u64 + done as u64,
            k,
            &mut b[off..off + k as usize * 512],
        ) {
            return false;
        }
        done += k;
    }
    true
}
pub fn write(d: u8, l: u32, n: u32, b: &[u8]) -> bool {
    if crate::net::namespace::current().id() != 0 {
        return false;
    }
    let Some(s) = session(d) else {
        return false;
    };
    if b.len() < n as usize * 512 {
        return false;
    }
    let mut s = s.lock();
    if !network_spec::transfer_fits(s.sectors(),l as u64,n,b.len()){return false;}
    let mut done = 0;
    while done < n {
        let k = (n - done).min(8);
        let off = done as usize * 512;
        if !s.write(l as u64 + done as u64, k, &b[off..off + k as usize * 512]) {
            return false;
        }
        done += k;
    }
    true
}
pub fn flush(d: u8) -> bool {
    if crate::net::namespace::current().id() != 0 {
        return false;
    }
    session(d).map(|s| s.lock().flush()).unwrap_or(false)
}
pub fn is_mount(path: &str) -> bool {
    REGISTRY.lock().iter().any(|e| e.path == path)
}
pub fn mount(path: &str, uri: &str, kind: u32) -> Result<(), FsError> {
    let _guard = CONTROL.lock();
    if crate::net::namespace::current().id() != 0 {
        return Err(FsError::PermissionDenied);
    }
    let spec = network_spec::parse(uri, kind == 10).ok_or(FsError::InvalidPath)?;
    if REGISTRY.lock().iter().any(|e| {
        e.path == path
            || (e.spec.nvme == spec.nvme
                && e.spec.ip == spec.ip
                && e.spec.port == spec.port
                && e.spec.target == spec.target
                && e.spec.unit == spec.unit)
    }) {
        return Err(FsError::Busy);
    }
    let raw = if spec.nvme {
        Session::N(
            network_nvme::Session::connect(spec.ip, spec.port, &spec.target, spec.unit as u32)
                .map_err(|_| FsError::IoError)?,
        )
    } else {
        Session::I(
            network_iscsi::Session::connect(spec.ip, spec.port, &spec.target, spec.unit)
                .map_err(|_| FsError::IoError)?,
        )
    };
    let capacity = raw.sectors();
    if capacity == 0 || capacity > u32::MAX as u64 + 1 {
        return Err(FsError::InvalidPath);
    }
    let shared = Arc::new(Mutex::new(raw));
    let table = partition::scan_disk(|l, b| shared.lock().read(l, 1, b));
    let mut candidates = Vec::new();
    let mut ranges = Vec::new();
    if table.partitions.is_empty() {
        ranges.push((None, 0, capacity));
    } else {
        for p in &table.partitions {
            if p.start_lba
                .checked_add(p.size_sectors)
                .map_or(true, |end| end > capacity)
            {
                return Err(FsError::InvalidPath);
            }
            ranges.push((Some(p.index), p.start_lba, p.size_sectors));
        }
    }
    for &(part, start, size) in &ranges {
        if let Some(wanted) = spec.part {
            if (wanted == 0 && part.is_some()) || (wanted != 0 && part != Some(wanted - 1)) {
                continue;
            }
        }
        let mut boot = [0; 512];
        if !shared.lock().read(start, 1, &mut boot) {
            return Err(FsError::IoError);
        }
        let fs = if &boot[3..11] == b"EXFAT   " {
            let length = u64::from_le_bytes(boot[72..80].try_into().unwrap());
            if boot[108] != 9 || length == 0 || length > size {
                return Err(FsError::InvalidPath);
            }
            Some(0)
        } else if size >= 16 {
            let mut sb = [0; 4096];
            if shared.lock().read(start + 8, 8, &mut sb) && &sb[..8] == b"COREFSDF" {
                Some(6)
            } else {
                None
            }
        } else {
            None
        };
        if let Some(fs) = fs {
            if spec.fs.map_or(true, |f| f == fs) && !(fs == 6 && part.is_none()) {
                candidates.push((part, start, size, fs));
            }
        }
    }
    if candidates.len() != 1 {
        return Err(FsError::InvalidPath);
    }
    let (part, start, size, fs) = candidates[0];
    if blockdev::device_count() + if part.is_some(){2}else{1} > 32 {return Err(FsError::IoError);}
    let disk = {
        let mut n = NEXT.lock();
        if *n >= 32 {
            return Err(FsError::IoError);
        }
        while *n < 32
            && (blockdev::find_device(*n, None).is_some()
                || blockdev::is_removable(*n)
                || super::has_io_override(*n))
        {
            *n += 1;
        }
        if *n >= 32 {
            return Err(FsError::IoError);
        }
        let d = *n;
        *n += 1;
        OWNED.fetch_or(1u32 << d, core::sync::atomic::Ordering::Release);
        d
    };
    let transport = if spec.nvme {
        Transport::NvmeTcp
    } else {
        Transport::Iscsi
    };
    let mut label = [0; 40];
    let bytes = spec.target.as_bytes();
    let n = bytes.len().min(40);
    label[..n].copy_from_slice(&bytes[..n]);
    REGISTRY.lock().push(Entry {
        disk,
        path: path.into(),
        spec,
        session: shared,
    });
    super::register_device_io(disk, read, write);
    blockdev::mark_removable(disk);
    let whole = blockdev::register_device(BlockDevice {
        transport,
        id: 0,
        disk_id: disk,
        partition: None,
        part_type: PartitionType::Unknown(0),
        start_lba: 0,
        size_sectors: capacity,
        label,
    });
    let mut selected = whole;
    for &(p, l, n) in &ranges {
        if let Some(p) = p {
            if Some(p)!=part || l!=start || n!=size {continue;}
            let id = blockdev::register_device(BlockDevice {
                transport,
                id: 0,
                disk_id: disk,
                partition: Some(p),
                part_type: PartitionType::Unknown(0),
                start_lba: l,
                size_sectors: n,
                label,
            });
            if Some(p) == part && l == start && n == size {
                selected = id;
            }
        }
    }
    let result = vfs::mount_fs(path, &format!("{}", selected), fs);
    if result.is_err() {
        blockdev::detach(disk, true);
        let removed = {
            let mut r = REGISTRY.lock();
            let i = r.iter().position(|e| e.disk == disk).unwrap();
            r.remove(i)
        };
        drop(removed);
    }
    result
}
pub fn unmount(path: &str) -> Result<(), FsError> {
    if crate::net::namespace::current().id() != 0 {
        return Err(FsError::PermissionDenied);
    }
    let _guard = CONTROL.lock();
    let disk = REGISTRY
        .lock()
        .iter()
        .find(|e| e.path == path)
        .map(|e| e.disk)
        .ok_or(FsError::InvalidPath)?;
    if !blockdev::detach(disk, false) {
        return Err(FsError::Busy);
    }
    let removed = {
        let mut r = REGISTRY.lock();
        let i = r.iter().position(|e| e.disk == disk).unwrap();
        r.remove(i)
    };
    drop(removed);
    Ok(())
}
