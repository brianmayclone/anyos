// SPDX-License-Identifier: MIT
//! A driver sees just its loaded package. Its image directory is read-only.
//! Never hold the file table lock over VFS access or caller memory.
use super::{
    context::{self, Domain},
    field, kernel, memory, package_file, set, BAD_HANDLE, DENIED, INVALID, NOT_FOUND, NO_MEMORY, OK, TOO_SMALL,
    UNSUPPORTED,
};
use alloc::{string::String, sync::Arc, vec::Vec};
use core::sync::atomic::{AtomicU64, Ordering};

const NO_IMAGE: u32 = 0xc000_0225; // STATUS_NOT_FOUND
const REPOSITORY: &str = r"\SystemRoot\System32\DriverStore\FileRepository\";
const FIRST: u64 = 0x4649_0000_0000;
const LIMIT: u64 = FIRST + 0x1_0000_0000;
static NEXT: AtomicU64 = AtomicU64::new(FIRST);

struct File {
    handle: u64,
    data: Arc<Vec<u8>>,
    position: usize,
    folder: bool,
}

#[derive(Default)]
pub(crate) struct Table {
    object: u64,
    image: String,
    files: Vec<File>,
}

/// The same spelling as INF directory ID 13.
pub(crate) fn repository(folder: &str) -> String {
    alloc::format!("{REPOSITORY}{}", folder.rsplit('/').next().unwrap_or_default())
}

pub(crate) fn bind(domain: &Domain, object: u64, path: &str) {
    let Some((folder, file)) = path.rsplit_once('/') else {
        return;
    };
    let image = alloc::format!("{}\\{file}", repository(folder));
    let mut table = domain.files.lock();
    if !domain.dead() {
        table.object = object;
        table.image = image;
    }
}

pub(crate) fn end(domain: &Domain) {
    let files = core::mem::take(&mut *domain.files.lock());
    drop(files);
}

impl Table {
    fn keep(&mut self, data: Vec<u8>, folder: bool) -> Result<u64, u32> {
        if self.object == 0 {
            return Err(BAD_HANDLE);
        }
        let handle = NEXT
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| (n < LIMIT).then_some(n + 4))
            .map_err(|_| NO_MEMORY)?;
        self.files.push(File {
            handle,
            data: Arc::new(data),
            position: 0,
            folder,
        });
        Ok(handle)
    }
}

pub(super) unsafe extern "win64" fn close(handle: u64) -> u32 {
    // ZwClose also receives non-file handles from the other resolvers.
    if !(FIRST..LIMIT).contains(&handle) {
        return OK;
    }
    let Some(domain) = context::domain() else {
        return BAD_HANDLE;
    };
    let mut table = domain.files.lock();
    let Some(index) = table.files.iter().position(|f| f.handle == handle) else {
        return BAD_HANDLE;
    };
    let file = table.files.swap_remove(index);
    drop(table);
    drop(file);
    OK
}

unsafe fn file_name(string: *const u8) -> Result<String, u32> {
    if string.is_null() {
        return Err(INVALID);
    }
    let bytes = field::<u16>(string, 0);
    let p = field::<*const u16>(string, 8);
    if p.is_null() || bytes % 2 != 0 || bytes > field::<u16>(string, 2) {
        return Err(INVALID);
    }
    let units: Vec<_> = (0..usize::from(bytes) / 2).map(|i| p.add(i).read_unaligned()).collect();
    String::from_utf16(&units).map_err(|_| INVALID)
}

/// The contents of the file that a driver means
fn find(root: u64, path: &str) -> Result<Vec<u8>, u32> {
    let Some(domain) = context::domain() else {
        return Err(BAD_HANDLE);
    };
    if path.contains('\0') || path.split(['\\', '/']).any(|s| matches!(s, "." | "..")) {
        return Err(NOT_FOUND);
    }
    let normalized;
    let name = if root != 0 {
        if !domain.files.lock().files.iter().any(|f| f.handle == root && f.folder) {
            return Err(BAD_HANDLE);
        }
        // Rooted opens accept one relative component, never an absolute alias.
        path
    } else {
        // Keep the existing package-local lookup for other NT paths. Use
        // the same separators for the directory check and the file name.
        normalized = path.replace('/', "\\");
        let (given, leaf) = normalized.rsplit_once('\\').unwrap_or(("", &normalized));
        if normalized
            .get(..REPOSITORY.len())
            .is_some_and(|s| s.eq_ignore_ascii_case(REPOSITORY))
        {
            let table = domain.files.lock();
            let folder = table.image.rsplit_once('\\').ok_or(NOT_FOUND)?.0;
            // Packages are kept flat, also those whose INF files name folders below.
            let below = given.get(..folder.len()).is_some_and(|s| s.eq_ignore_ascii_case(folder));
            if !below || !matches!(given.as_bytes().get(folder.len()), None | Some(b'\\')) {
                return Err(NOT_FOUND);
            }
        }
        leaf
    };
    if name.is_empty() || name.starts_with('.') || name.contains(['\\', '/', ':', '\0']) {
        return Err(NOT_FOUND);
    }
    package_file(name).ok_or(NOT_FOUND)
}
fn load(root: u64, path: &str) -> Result<u64, u32> {
    let data = find(root, path)?;
    let domain = context::domain().ok_or(BAD_HANDLE)?;
    let result = domain.files.lock().keep(data, false);
    result
}

/// `ZwQueryFullAttributesFile`. The times of FILE_NETWORK_OPEN_INFORMATION stay zero, as
/// where a file system does not know them.
pub(super) unsafe extern "win64" fn file_facts(object: *const u8, out: *mut u8) -> u32 {
    if object.is_null() || out.is_null() {
        return INVALID;
    }
    let size = match file_name(field(object, 0x10)).and_then(|path| find(field(object, 8), &path)) {
        Ok(data) => data.len(),
        Err(code) => return code,
    };
    out.write_bytes(0, 0x38);
    set(out, 0x20, size.next_multiple_of(4096) as u64);
    set(out, 0x28, size as u64);
    set(out, 0x30, 0x80u32); // FILE_ATTRIBUTE_NORMAL
    OK
}

unsafe fn open(out: *mut u64, object: *const u8, status: *mut u64, write: bool) -> u32 {
    if out.is_null() || object.is_null() {
        return INVALID;
    }
    let path = file_name(field(object, 0x10));
    let result = match &path {
        _ if write => Err(DENIED),
        Ok(path) => load(field(object, 8), path),
        Err(code) => Err(*code),
    };
    let code = match result {
        Ok(handle) => {
            out.write_unaligned(handle);
            OK
        }
        Err(code) => {
            let name = path.as_ref().map_or("", |p| p.rsplit(['\\', '/']).next().unwrap_or(""));
            crate::serial_println!("NT driver: file {} refused with {:#x}", name, code);
            code
        }
    };
    if !status.is_null() {
        status.write_unaligned(code.into());
        status.add(1).write_unaligned(u64::from(code == OK));
    }
    code
}
#[allow(clippy::too_many_arguments)]
pub(super) unsafe extern "win64" fn create_file(
    out: *mut u64,
    _access: u32,
    object: *const u8,
    status: *mut u64,
    _size: u64,
    _attributes: u32,
    _share: u32,
    disposition: u32,
    _options: u32,
    _ea: u64,
    _ea_bytes: u32,
) -> u32 {
    // Replacing, creating and truncating change the file.
    open(out, object, status, !matches!(disposition, 1 | 3))
}
pub(super) unsafe extern "win64" fn open_file(
    out: *mut u64,
    _access: u32,
    object: *const u8,
    status: *mut u64,
    _share: u32,
    _options: u32,
) -> u32 {
    open(out, object, status, false)
}
#[allow(clippy::too_many_arguments)]
pub(super) unsafe extern "win64" fn read_file(
    handle: u64,
    event: *mut u8,
    _apc: u64,
    _context: u64,
    status: *mut u64,
    out: *mut u8,
    bytes: u32,
    offset: *const i64,
    _key: u64,
) -> u32 {
    if status.is_null() || (bytes != 0 && out.is_null()) {
        return INVALID;
    }
    // Minus two stands for the current position.
    let wanted = if offset.is_null() { -1 } else { offset.read_unaligned() };
    let Some(domain) = context::domain() else {
        return BAD_HANDLE;
    };
    // Display events are handles. Pin the object before moving the file cursor
    // and signal only after both data and IO_STATUS_BLOCK have been published.
    let completion = if !event.is_null() && domain.apart.load(Ordering::Relaxed) {
        match super::events::get(event as u64, 2) { // EVENT_MODIFY_STATE
            Ok(object) => Some(object),
            Err(code) => return code,
        }
    } else {
        None
    };
    let mut table = domain.files.lock();
    let Some(f) = table.files.iter_mut().find(|f| f.handle == handle && !f.folder) else {
        return BAD_HANDLE;
    };
    let start = usize::try_from(wanted).unwrap_or(f.position);
    let n = f.data.len().saturating_sub(start).min(bytes as usize);
    let code = if n == 0 && bytes != 0 { 0xc000_0011 } else { OK }; // STATUS_END_OF_FILE
    let data = f.data.clone();
    if n > 0 {
        f.position = start + n;
    }
    drop(table);
    if n > 0 {
        out.copy_from_nonoverlapping(data.as_ptr().add(start), n);
    }
    status.write(code.into());
    status.add(1).write(n as u64);
    if let Some(object) = completion {
        kernel::set_event(object.ptr());
    } else if event as u64 >= 0xffff_8000_0000_0000 {
        kernel::set_event(event);
    }
    code
}
/// The package table grants neither write nor append access. A valid handle
/// identifies a read-only snapshot, never a writable VFS file to flush.
pub(super) unsafe extern "win64" fn flush_file(handle: u64, status: *mut u64) -> u32 {
    if context::irql() != 0 {
        return 0xc000_0184; // STATUS_INVALID_DEVICE_STATE
    }
    if status.is_null() {
        return INVALID;
    }
    let valid = context::domain().is_some_and(|domain| {
        let table = domain.files.lock();
        !domain.dead() && table.files.iter().any(|file| file.handle == handle)
    });
    let code = if valid { DENIED } else { BAD_HANDLE };
    status.write_unaligned(code.into());
    status.add(1).write_unaligned(0);
    code
}

pub(super) unsafe extern "win64" fn query_file(
    handle: u64,
    status: *mut u64,
    out: *mut u8,
    bytes: u32,
    class: u32,
) -> u32 {
    let Some(domain) = context::domain() else {
        return BAD_HANDLE;
    };
    let table = domain.files.lock();
    let Some(f) = table.files.iter().find(|f| f.handle == handle) else {
        return BAD_HANDLE;
    };
    let (folder, size, position) = (f.folder, f.data.len(), f.position);
    drop(table);
    if status.is_null() || out.is_null() {
        return INVALID;
    }
    // Basic, standard, position
    let need = match class {
        4 => 0x28,
        5 => 0x18,
        14 => 8,
        _ => return 0xc000_0003, // STATUS_INVALID_INFO_CLASS
    };
    if bytes < need {
        return TOO_SMALL;
    }
    out.write_bytes(0, need as usize);
    match class {
        4 => set(out, 0x20, if folder { 0x10u32 } else { 0x80 }),
        5 => {
            set(out, 0x00, size.next_multiple_of(4096) as u64);
            set(out, 0x08, size as u64);
            set(out, 0x10, 1u32);
            set(out, 0x15, u8::from(folder));
        }
        _ => set(out, 0, position as u64),
    }
    status.write(OK.into());
    status.add(1).write(need.into());
    OK
}
pub(super) unsafe extern "win64" fn change_file(
    handle: u64,
    status: *mut u64,
    from: *const u8,
    bytes: u32,
    class: u32,
) -> u32 {
    if class != 14 || bytes < 8 {
        return DENIED;
    }
    if status.is_null() || from.is_null() {
        return INVALID;
    }
    let position = field::<i64>(from, 0).max(0) as usize;
    let Some(domain) = context::domain() else {
        return BAD_HANDLE;
    };
    let mut table = domain.files.lock();
    let Some(f) = table.files.iter_mut().find(|f| f.handle == handle) else {
        return BAD_HANDLE;
    };
    if f.folder {
        return DENIED;
    }
    f.position = position;
    drop(table);
    status.write(OK.into());
    status.add(1).write(0);
    OK
}
pub(super) unsafe extern "win64" fn driver_folder(driver: u64, kind: u32, flags: u32, out: *mut u64) -> u32 {
    if driver == 0 || out.is_null() || flags != 0 || kind > 2 || context::irql() != 0 {
        return INVALID;
    }
    let Some(domain) = context::domain() else {
        return INVALID;
    };
    let mut table = domain.files.lock();
    if table.object != driver || domain.dead() {
        return INVALID;
    }
    // No writable private or shared driver-data directories.
    if kind != 0 {
        return UNSUPPORTED;
    }
    let handle = table.keep(Vec::new(), true);
    drop(table);
    match handle {
        Ok(handle) => {
            out.write_unaligned(handle);
            OK
        }
        Err(code) => code,
    }
}

pub(super) unsafe extern "win64" fn driver_path(driver: u64, out: *mut u8) -> u32 {
    if driver == 0 || out.is_null() || context::irql() > 1 {
        return INVALID;
    }
    let Some(domain) = context::domain() else {
        return NO_IMAGE;
    };
    let table = domain.files.lock();
    if table.object != driver || domain.dead() {
        return NO_IMAGE;
    }
    let path = table.image.clone();
    drop(table);
    let text: Vec<u16> = path.encode_utf16().chain([0]).collect();
    let Ok(bytes) = u16::try_from(text.len() * 2) else {
        return 0xc000_0106;
    }; // STATUS_NAME_TOO_LONG
    let p = memory::allocate(bytes.into());
    if p.is_null() {
        return NO_MEMORY;
    }
    p.copy_from_nonoverlapping(text.as_ptr().cast(), bytes.into());
    set(out, 0, bytes - 2);
    set(out, 2, bytes);
    set(out, 8, p as u64);
    OK
}
