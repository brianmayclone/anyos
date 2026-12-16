//! Runtime discovery of user-space video providers. No codec is linked into
//! this library. See codec.h for the stable provider ABI.
#![no_std]
extern crate alloc;
use alloc::{boxed::Box, format, vec::Vec};
use anyos_std::fs;
use core::{
    ffi::c_void,
    ptr::NonNull,
    sync::atomic::{AtomicBool, Ordering},
};

#[repr(C)]
#[derive(Default)]
struct Info {
    width: u32,
    height: u32,
    fps_milli: u32,
    reserved: u32,
    duration_ms: u64,
}

struct FileInput {
    file: fs::File,
    offset: u64,
}

#[repr(C)]
struct Source {
    user: *mut c_void,
    length: u64,
    read_at: extern "C" fn(*mut c_void, u64, *mut u8, i32) -> i32,
}

extern "C" fn read_at(ctx: *mut c_void, offset: u64, dst: *mut u8, count: i32) -> i32 {
    if ctx.is_null() || dst.is_null() || count <= 0 || offset > i32::MAX as u64 {
        return -1;
    }
    // Providers perform reads only inside a serialized call. FileInput lives
    // at a stable address until close has returned.
    let input = unsafe { &mut *ctx.cast::<FileInput>() };
    let fd = input.file.fd();
    if input.offset != offset {
        if fs::lseek(fd, offset as i32, fs::SEEK_SET) != offset as u32 {
            return -1;
        }
        input.offset = offset;
    }
    let bytes = unsafe { core::slice::from_raw_parts_mut(dst, count as usize) };
    let got = fs::read(fd, bytes);
    if got > count as u32 {
        return -1;
    }
    input.offset += got as u64;
    got as i32
}

#[repr(C)]
struct Api {
    version: u32,
    size: u32,
    open: extern "C" fn(*const Source, *mut Info) -> *mut c_void,
    next: extern "C" fn(*mut c_void, *mut u32, u64, *mut u64) -> i32,
    seek: extern "C" fn(*mut c_void, u64) -> i32,
    close: extern "C" fn(*mut c_void),
}

// A single-threaded decoder may also use per-library allocator state.
// Serialize entry points across decoders in the same process.
struct ProviderGuard;
static BUSY: AtomicBool = AtomicBool::new(false);
impl ProviderGuard {
    fn lock() -> Self {
        while BUSY
            .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            anyos_std::process::sleep(1);
        }
        Self
    }
}
impl Drop for ProviderGuard {
    fn drop(&mut self) {
        BUSY.store(false, Ordering::Release);
    }
}

pub struct Decoder {
    api: &'static Api,
    handle: NonNull<c_void>,
    info: Info,
    // Moving a Decoder must not invalidate the provider's callback context.
    _input: Box<FileInput>,
}
impl Decoder {
    pub fn open(file: fs::File) -> Option<Self> {
        let length = file.metadata().ok()?[1] as u64;
        if length == 0 || length > i32::MAX as u64 {
            return None;
        }
        if fs::lseek(file.fd(), 0, fs::SEEK_SET) != 0 {
            return None;
        }
        let mut input = Box::new(FileInput { file, offset: 0 });
        let source = Source {
            user: core::ptr::from_mut(&mut *input).cast(),
            length,
            read_at,
        };
        let _guard = ProviderGuard::lock();
        let dir = "/Libraries/Codecs";
        let Ok(entries) = anyos_std::fs::read_dir(dir) else {
            return None;
        };
        let mut providers: Vec<_> = entries
            .filter(|item| item.is_file() && item.name.ends_with(".so") && !item.name.contains('/'))
            .map(|item| item.name)
            .collect();
        providers.sort_unstable();
        for name in providers {
            let path = format!("{}/{}", dir, name);
            let Some(module) = dynlink::dl_open(&path) else {
                continue;
            };
            let Some(entry) = dynlink::dl_sym(&module, "anyos_video_api") else {
                continue;
            };
            // Only system-installed libraries are searched. As with other
            // anyOS .so files, mappings live until process exit.
            let factory: extern "C" fn() -> *const Api = unsafe { core::mem::transmute(entry) };
            let ptr = factory();
            if ptr.is_null()
                || unsafe {
                    (*ptr).version != 1 || (*ptr).size < core::mem::size_of::<Api>() as u32
                }
            {
                continue;
            }
            let api = unsafe { &*ptr };
            let mut info = Info::default();
            let Some(handle) = NonNull::new((api.open)(&source, &mut info)) else {
                continue;
            };
            if info.width == 0
                || info.height == 0
                || info.fps_milli == 0
                || u64::from(info.width) * u64::from(info.height) > 4096 * 2304
            {
                (api.close)(handle.as_ptr());
                continue;
            }
            return Some(Self {
                api,
                handle,
                info,
                _input: input,
            });
        }
        None
    }
    pub fn width(&self) -> u32 {
        self.info.width
    }
    pub fn height(&self) -> u32 {
        self.info.height
    }
    pub fn fps_milli(&self) -> u32 {
        self.info.fps_milli
    }
    pub fn duration_ms(&self) -> u64 {
        self.info.duration_ms
    }
    pub fn seek_ms(&mut self, time: u64) -> bool {
        let _guard = ProviderGuard::lock();
        (self.api.seek)(self.handle.as_ptr(), time) != 0
    }
    pub fn next_frame(&mut self, pixels: &mut [u32]) -> Result<Option<u64>, ()> {
        if pixels.len() < self.width() as usize * self.height() as usize {
            return Err(());
        }
        let _guard = ProviderGuard::lock();
        let mut pts = 0;
        match (self.api.next)(
            self.handle.as_ptr(),
            pixels.as_mut_ptr(),
            pixels.len() as u64,
            &mut pts,
        ) {
            1 => Ok(Some(pts)),
            0 => Ok(None),
            _ => Err(()),
        }
    }
}
impl Drop for Decoder {
    fn drop(&mut self) {
        let _guard = ProviderGuard::lock();
        (self.api.close)(self.handle.as_ptr());
    }
}
