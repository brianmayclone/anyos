//! Bounded PE staging for the Win64 loader. Large DLLs can be imported by
//! multiple workers concurrently. Their temporary writable relocation buffers
//! must not require a multi-hundred-megabyte hole in the kernel heap.
use super::*;
use crate::fs::{file::FileFlags, vfs};
use crate::memory::{physical, physmap, FRAME_SIZE};

pub(super) struct File(pub(super) u32);
impl Drop for File {
    fn drop(&mut self) {
        vfs::decref(self.0);
    }
}

pub(super) fn read_exact(file: &File, mut offset: usize, bytes: &mut [u8]) -> Result<(), &'static str> {
    for chunk in bytes.chunks_mut(65536) {
        let mut rest = chunk;
        while !rest.is_empty() {
            let n = vfs::read_at(file.0, offset as u64, rest)
                .map_err(|_| "wxe: program read failed")?;
            if n == 0 || n > rest.len() {
                return Err("wxe: short program read");
            }
            offset += n;
            rest = &mut rest[n..];
        }
    }
    Ok(())
}

fn grow(mut data: Vec<u8>, end: usize) -> Result<Vec<u8>, &'static str> {
    data.try_reserve_exact(end - data.len())
        .map_err(|_| "wxe: insufficient image memory")?;
    data.resize(end, 0);
    Ok(data)
}

// Pin one file across header inspection and all subsequent reads. In
// particular, never allocate an installer's trailing self-extracting archive.
fn read<T: core::ops::DerefMut<Target = [u8]>>(
    file: File,
    allocate: impl FnOnce(Vec<u8>, usize) -> Result<T, &'static str>,
) -> Result<T, &'static str> {
    let len = vfs::fstat(file.0).map_err(|_| "wxe: stat failed")?.1;
    let prefix = len.min(128 << 10) as usize;
    let mut data = grow(Vec::new(), prefix)?;
    read_exact(&file, 0, &mut data)?;
    let pe = inspect_pe_headers(&data, len, true, true)?;
    let mut end = prefix.max(pe.size_of_headers as usize);
    for i in 0..pe.section_count as usize {
        let section = parse_section(&data, pe.sections_offset + i * 40)?;
        if section.raw_size != 0 {
            end = end.max(section.raw_ptr as usize + section.raw_size as usize);
        }
    }
    if end as u64 > len || end as u64 > MAX_PE_IMAGE_SIZE {
        return Err("wxe: invalid PE file extent");
    }
    let mut image = allocate(data, end)?;
    read_exact(&file, prefix, &mut image[prefix..])?;
    Ok(image)
}

pub(super) fn program(path: &str) -> Result<Vec<u8>, &'static str> {
    let file = File(vfs::open(path, FileFlags::READ_ONLY).map_err(|_| "wxe: open failed")?);
    read(file, grow)
}

/// An opened PE32 library. The path is resolved once, with links and the read
/// permission of the file they lead to, so what was checked is what is read.
pub(super) struct Library32 {
    file: File,
    pub(super) size: u64,
}

impl Library32 {
    /// `None` if there is no such file.
    pub(super) fn open(path: &str) -> Result<Option<Self>, ()> {
        let file = match vfs::open_readable(path) {
            Ok(slot) => File(slot),
            Err(vfs::FsError::NotFound) => return Ok(None),
            Err(_) => return Err(()),
        };
        match vfs::fstat(file.0) {
            Ok((crate::fs::file::FileType::Regular, size, ..)) => Ok(Some(Self { file, size })),
            _ => Err(()),
        }
    }

    pub(super) fn read(self) -> Result<Vec<u8>, &'static str> {
        let mut data = grow(Vec::new(), self.size as usize)?;
        read_exact(&self.file, 0, &mut data)?;
        Ok(data)
    }
}

pub(super) struct DllImage(Storage);

enum Storage {
    Heap(Vec<u8>),
    Frames { base: PhysAddr, len: usize },
    Shared(shared::Opened),
}

impl DllImage {
    pub(super) fn shared(&self) -> Option<&shared::Opened> {
        match &self.0 {
            Storage::Shared(image) => Some(image),
            _ => None,
        }
    }
}

/// A PE32+ library for the processor of the program, with its layout. Unusual files, and PE32 ones, come as
/// a private copy of the file.
pub(super) fn dll64(path: &str, libraries: Libraries) -> Result<(DllImage, PeImageInfo), &'static str> {
    if let Some(image) = shared::open(path)? {
        let info = image.image.info();
        libraries.fits(&info)?;
        return Ok((DllImage(Storage::Shared(image)), info));
    }
    let data = dll(path)?;
    let info = inspect_pe(&data, true)?;
    libraries.fits(&info)?;
    Ok((data, info))
}

/// Map a library from dll64(). A process that uses the shared address for
/// something else gets a copy elsewhere.
pub(super) fn map64(data: &mut DllImage, path: &str, pd: PhysAddr, info: &mut PeImageInfo) -> Result<u32, &'static str> {
    if let Some(image) = data.shared() {
        if let Ok(pages) = image.map(pd) {
            return Ok(pages);
        }
        *data = dll(path)?;
        *info = inspect_pe64(data)?;
    }
    map_pe_module_into_pd(data, pd, info)
}

impl Drop for DllImage {
    fn drop(&mut self) {
        if let Storage::Frames { base, len } = self.0 {
            for offset in (0..len).step_by(FRAME_SIZE) {
                physical::free_frame(PhysAddr::new(base.as_u64() + offset as u64));
            }
        }
    }
}

impl core::ops::Deref for DllImage {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        match &self.0 {
            Storage::Heap(v) => v,
            Storage::Shared(image) => image.image.bytes(),
            Storage::Frames { base, len } => {
                // All frames are initialized before the owner is returned.
                unsafe { core::slice::from_raw_parts(physmap::phys_to_virt(*base).unwrap(), *len) }
            }
        }
    }
}

impl core::ops::DerefMut for DllImage {
    fn deref_mut(&mut self) -> &mut [u8] {
        match &mut self.0 {
            Storage::Heap(v) => v,
            Storage::Shared(_) => unreachable!("shared images are immutable"),
            Storage::Frames { base, len } => {
                // Unique owner until relocations finish and the Arc is published.
                unsafe {
                    core::slice::from_raw_parts_mut(physmap::phys_to_virt(*base).unwrap(), *len)
                }
            }
        }
    }
}

pub(super) fn dll(path: &str) -> Result<DllImage, &'static str> {
    let file = File(
        vfs::open(path, FileFlags::READ_ONLY).map_err(|error| match error {
            vfs::FsError::NotFound => "wxe: imported DLL missing",
            _ => "wxe: cannot open DLL",
        })?,
    );
    read(file, |data, len| {
        if len >= 8 << 20 {
            let pages = len.div_ceil(FRAME_SIZE);
            if let Some(base) =
                physical::alloc_contiguous_with(pages, physical::FrameAllocPolicy::Any)
            {
                let owner = DllImage(Storage::Frames { base, len });
                if let Some(ptr) = physmap::phys_to_virt(base)
                    .filter(|_| base.as_u64() + len as u64 <= physmap::limit())
                {
                    // The buddy allocation exclusively owns this mapped RAM.
                    unsafe {
                        core::ptr::copy_nonoverlapping(data.as_ptr(), ptr, data.len());
                        ptr.add(data.len()).write_bytes(0, len - data.len());
                    }
                    return Ok(owner);
                }
            }
        }
        // Fragmented physical memory or an image larger than the largest
        // buddy order can still use the fallible virtually contiguous path.
        grow(data, len).map(|v| DllImage(Storage::Heap(v)))
    })
}

pub(super) fn manifest(path: &str, max: usize) -> Option<Vec<u8>> {
    use crate::fs::permissions::{check_permission, PERM_READ};
    let (uid, gid, mode) = vfs::get_permissions(path).ok()?;
    if !check_permission(uid, gid, mode, PERM_READ) { return None; }
    let file = File(vfs::open(path, FileFlags::READ_ONLY).ok()?);
    let len = usize::try_from(vfs::fstat(file.0).ok()?.1).ok()?;
    if len == 0 || len > max { return None; }
    let mut data = grow(Vec::new(), len).ok()?;
    read_exact(&file, 0, &mut data).ok()?;
    Some(data)
}
